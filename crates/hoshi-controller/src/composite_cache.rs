//! Committed and live tiles share one memory budget and eviction order.
use hoshi_core::{Color, Document, Error, MemoryReservation, TILE_SIZE, TileSignature};
use std::collections::{BTreeSet, HashMap, HashSet};

const CACHE_BUDGET_DIVISOR: u64 = 4;

#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct Key(u32, u32, Option<u64>);

impl Key {
    fn new(doc: &Document, tx: u32, ty: u32) -> Self {
        Self(tx, ty, doc.live_tile_revision(tx, ty))
    }
}

struct Mips {
    levels: [Vec<Color>; 3],
    _reservation: MemoryReservation,
}

struct Entry {
    mips: Option<Mips>,
    signature: TileSignature,
    pixels: Vec<Color>,
    _reservation: MemoryReservation,
    last_used: u64,
}

struct Miss {
    key: Key,
    signature: TileSignature,
    reservation: MemoryReservation,
    len: usize,
    pixels: Option<Vec<Color>>,
}

impl Miss {
    fn render(&self, doc: &Document) -> Result<Vec<Color>, Error> {
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(self.len)
            .map_err(|_| Error::MemoryLimit)?;
        pixels.resize(self.len, Color::TRANSPARENT);
        let Key(tx, ty, live) = self.key;
        if live.is_some() {
            doc.composite_live_tile(tx, ty, &mut pixels)?;
        } else {
            doc.composite_tile(tx, ty, &mut pixels)?;
        }
        Ok(pixels)
    }
}

/// Cumulative tile work since controller creation or the last explicit reset.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    /// Committed document tiles composited on cache misses.
    pub committed_tiles: u64,
    /// Live preview tiles composited on cache misses.
    pub live_tiles: u64,
    /// Tile mip chains built for minified views.
    pub mip_builds: u64,
}

#[derive(Default)]
pub(super) struct CompositeCache {
    entries: HashMap<Key, Entry>,
    live: HashSet<Key>,
    recency: BTreeSet<(u64, Key)>,
    bytes: u64,
    clock: u64,
    size: (u32, u32),
    pub(super) stats: RenderStats,
    #[cfg(test)]
    threads: Option<usize>,
}

impl CompositeCache {
    pub(super) fn clear(&mut self) {
        *self = Self {
            stats: self.stats,
            ..Self::default()
        };
    }

    pub(super) fn sync_size(&mut self, doc: &Document) {
        let size = (doc.width(), doc.height());
        if self.size != size {
            self.clear();
            self.size = size;
        }
        // Retire stale previews even when the edit shrinks or moves offscreen.
        let stale: Vec<_> = self
            .live
            .iter()
            .copied()
            .filter(|key| doc.live_tile_revision(key.0, key.1) != key.2)
            .collect();
        for key in stale {
            self.remove(key);
        }
    }

    fn remove(&mut self, key: Key) {
        if let Some(entry) = self.entries.remove(&key) {
            self.live.remove(&key);
            self.bytes -= size_of_val(entry.pixels.as_slice()) as u64;
            if let Some(mips) = entry.mips {
                for level in mips.levels {
                    self.bytes -= size_of_val(level.as_slice()) as u64;
                }
            }
            self.recency.remove(&(entry.last_used, key));
        }
    }

    fn reserve(&mut self, bytes: u64, pending: u64) -> Result<MemoryReservation, Error> {
        let limit = hoshi_core::memory_budget() / CACHE_BUDGET_DIVISOR;
        let available = limit
            .checked_sub(bytes + pending)
            .ok_or(Error::MemoryLimit)?;
        loop {
            let error = if self.bytes > available {
                Error::MemoryLimit
            } else {
                match MemoryReservation::new(bytes) {
                    Ok(reservation) => return Ok(reservation),
                    Err(error) => error,
                }
            };
            let Some(&(_, key)) = self.recency.first() else {
                return Err(error);
            };
            self.remove(key);
        }
    }

    fn build_mips(&mut self, doc: &Document, key: Key) -> Result<(), Error> {
        let mut w = TILE_SIZE.min(doc.width() - key.0 * TILE_SIZE);
        let mut h = TILE_SIZE.min(doc.height() - key.1 * TILE_SIZE);
        let count: u32 = [2, 4, 8]
            .into_iter()
            .map(|d| w.div_ceil(d) * h.div_ceil(d))
            .sum();
        let bytes = u64::from(count) * size_of::<Color>() as u64;
        // Protect the just-touched base tile from eviction while reserving its levels.
        self.recency.remove(&(self.clock, key));
        let reservation = self.reserve(bytes, 0);
        self.recency.insert((self.clock, key));
        let mut mips = Mips {
            levels: Default::default(),
            _reservation: reservation?,
        };
        let entry = self.entries.get_mut(&key).ok_or(Error::InvalidDimensions)?;
        let mut source = &entry.pixels;
        for level in &mut mips.levels {
            *level = crate::preview::downsample(source, w, h)?;
            source = level;
            w = w.div_ceil(2);
            h = h.div_ceil(2);
        }
        entry.mips = Some(mips);
        self.bytes += bytes;
        self.stats.mip_builds += 1;
        Ok(())
    }

    /// Borrows the one to four tiles needed by a run of bilinear samples.
    pub(super) fn neighborhood(
        &mut self,
        doc: &Document,
        xs: [u32; 2],
        ys: [u32; 2],
        level: usize,
    ) -> Option<[[&[Color]; 2]; 2]> {
        for ty in ys[0]..=ys[1] {
            for tx in xs[0]..=xs[1] {
                self.tile(doc, tx, ty).ok()?;
                let key = Key::new(doc, tx, ty);
                if level > 0 && self.entries.get(&key)?.mips.is_none() {
                    self.build_mips(doc, key).ok()?;
                }
            }
        }
        // A tight budget may have evicted an earlier neighbor.
        let get = |x, y| {
            let entry = self.entries.get(&Key::new(doc, x, y))?;
            if level == 0 {
                Some(entry.pixels.as_slice())
            } else {
                Some(entry.mips.as_ref()?.levels.get(level - 1)?.as_slice())
            }
        };
        let row = |y| Some([get(xs[0], y)?, get(xs[1], y)?]);
        Some([row(ys[0])?, row(ys[1])?])
    }

    fn prepare(
        &mut self,
        doc: &Document,
        key: Key,
        pending: u64,
        limit: u64,
    ) -> Result<Option<Miss>, Error> {
        let Key(tx, ty, _) = key;
        let signature = doc.tile_signature(tx, ty)?;
        if let Some(entry) = self.entries.get(&key) {
            if entry.signature == signature {
                return Ok(None);
            }
            self.remove(key);
        }
        let width = TILE_SIZE.min(doc.width() - tx * TILE_SIZE);
        let height = TILE_SIZE.min(doc.height() - ty * TILE_SIZE);
        let len = (width * height) as usize;
        let bytes = (len * size_of::<Color>()) as u64;
        if pending + bytes > limit {
            return Err(Error::MemoryLimit);
        }
        let reservation = self.reserve(bytes, pending)?;
        Ok(Some(Miss {
            key,
            signature,
            reservation,
            len,
            pixels: None,
        }))
    }

    fn insert(&mut self, miss: Miss, pixels: Vec<Color>) {
        let key = miss.key;
        self.clock += 1;
        if key.2.is_some() {
            self.live.insert(key);
            self.stats.live_tiles += 1;
        } else {
            self.stats.committed_tiles += 1;
        }
        self.bytes += size_of_val(pixels.as_slice()) as u64;
        self.recency.insert((self.clock, key));
        self.entries.insert(
            key,
            Entry {
                mips: None,
                signature: miss.signature,
                pixels,
                _reservation: miss.reservation,
                last_used: self.clock,
            },
        );
    }

    fn prefetch_limit(doc: &Document) -> u64 {
        let budget = hoshi_core::memory_budget();
        let free = budget.saturating_sub(hoshi_core::memory_usage());
        // Floating sampling caches allocation failures through Finish Pixels.
        // Estimate all eight levels at five bytes per sample for a canvas-sized lift.
        let mut floating = 0;
        if doc.floating_frame().is_some() {
            let (mut w, mut h) = (doc.width(), doc.height());
            for _ in 0..8 {
                w = w.div_ceil(2);
                h = h.div_ceil(2);
                floating += u64::from(w) * u64::from(h) * 5;
            }
        }
        // Leave half the cache for tile mips and lazy neighbors at any zoom.
        (budget / CACHE_BUDGET_DIVISOR / 2).min(free.saturating_sub(floating) / 2)
    }

    /// Warms unique visible tiles in sampling order. Unreserved tiles stay lazy.
    pub(super) fn prefetch(&mut self, doc: &Document, tiles: &[(u32, u32)]) {
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(16);
        #[cfg(test)]
        let threads = self.threads.unwrap_or(threads);
        let limit = Self::prefetch_limit(doc);
        // TileSignature is opaque. Allow 128 bytes per layer for the tile ID,
        // opacity and optional floating transform, including Vec growth slack.
        let capacity = doc.layers().len().max(4).next_power_of_two();
        let signature = size_of::<TileSignature>() as u64 + capacity as u64 * 128;
        let mut misses = Vec::new();
        let mut pending = 0;
        for &(tx, ty) in tiles {
            if misses.len() >= threads * 4 || pending + signature >= limit {
                break;
            }
            match self.prepare(doc, Key::new(doc, tx, ty), pending + signature, limit) {
                Ok(Some(miss)) => {
                    pending += signature + (miss.len * size_of::<Color>()) as u64;
                    misses.push(miss);
                }
                Ok(None) => {}
                Err(_) => break,
            }
        }
        self.render_batch(doc, misses, threads);
    }

    fn render_batch(&mut self, doc: &Document, mut misses: Vec<Miss>, threads: usize) {
        let render = |chunk: &mut [Miss]| {
            for miss in chunk {
                miss.pixels = miss.render(doc).ok();
            }
        };
        if misses.len() < 2 {
            render(&mut misses);
        } else {
            std::thread::scope(|scope| {
                let mut remaining = misses.as_mut_slice();
                for workers in (2..=threads.min(remaining.len())).rev() {
                    let size = remaining.len().div_ceil(workers);
                    let Some((chunk, rest)) = remaining.split_at_mut_checked(size) else {
                        return;
                    };
                    remaining = rest;
                    // If a worker cannot start, sampling builds its tiles lazily.
                    let _ = std::thread::Builder::new().spawn_scoped(scope, move || render(chunk));
                }
                render(remaining);
            });
        }
        for mut miss in misses {
            if let Some(pixels) = miss.pixels.take() {
                self.insert(miss, pixels);
            }
        }
    }

    // If even one tile cannot fit, the caller samples directly without scratch space.
    pub(super) fn tile(&mut self, doc: &Document, tx: u32, ty: u32) -> Result<&[Color], Error> {
        let key = Key::new(doc, tx, ty);
        if let Some(miss) = self.prepare(doc, key, 0, u64::MAX)? {
            let pixels = miss.render(doc)?;
            self.insert(miss, pixels);
        } else if let Some(entry) = self.entries.get_mut(&key) {
            self.recency.remove(&(entry.last_used, key));
            self.clock += 1;
            entry.last_used = self.clock;
            self.recency.insert((self.clock, key));
        }
        self.entries
            .get(&key)
            .map(|entry| entry.pixels.as_slice())
            .ok_or(Error::InvalidDimensions)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Controller, PreviewImage, Tool};
    use hoshi_core::{configure_memory_budget, memory_usage};

    #[test]
    fn prefetch_matches_direct_rendering_across_worker_counts() {
        let mut c = Controller::new(513, 257).unwrap();
        c.set_tool(Tool::Brush).unwrap();
        c.set_brush_width(16.).unwrap();
        c.pointer_down(1., 1.).unwrap();
        c.pointer_move(510., 255.).unwrap();
        c.pointer_up().unwrap();
        c.add_layer("live").unwrap();
        c.pointer_down(3., 120.).unwrap();
        c.pointer_move(509., 132.).unwrap();
        for zoom in [1., 0.5, 4.] {
            c.reset_view();
            c.zoom_at(0., 0., zoom).unwrap();
            let direct = c.render_viewport_into::<PreviewImage>(540, 280, 1.);
            for threads in [1, 2, 3, 8] {
                let cache = c.composite_cache.get_mut();
                cache.clear();
                cache.sync_size(&c.document);
                cache.threads = Some(threads);
                let cached = c.cached_viewport_into::<PreviewImage>(540, 280, 1.);
                assert!(cached.rgba == direct.rgba, "zoom={zoom}, threads={threads}");
            }
        }
    }

    #[test]
    fn idle_frames_reuse_live_tiles_and_moves_only_rebuild_changed_coverage() {
        for zoom in [1., 0.25] {
            let mut c = Controller::new(384, 128).unwrap();
            c.set_tool(Tool::Brush).unwrap();
            c.set_brush_width(8.).unwrap();
            c.pointer_down(10., 20.).unwrap();
            c.pointer_move(165., 20.).unwrap();
            let render = |c: &mut Controller| {
                c.zoom_at(0., 0., zoom).unwrap();
                c.cached_viewport_into::<PreviewImage>(384, 128, 1.);
                c.reset_view();
                c.composite_cache.get_mut().stats.live_tiles
            };
            assert_eq!(render(&mut c), 2);
            assert_eq!(render(&mut c), 2);
            c.pointer_move(184., 20.).unwrap();
            assert_eq!(render(&mut c), 3);
            c.pointer_up().unwrap();
            assert_eq!(render(&mut c), 3);
            assert!(c.composite_cache.get_mut().live.is_empty());
        }
    }

    #[test]
    fn only_the_edited_tile_rebuilds_mips() {
        let mut c = Controller::new(300, 200).unwrap();
        c.zoom_at(0., 0., 0.25).unwrap();
        let before = c.cached_viewport_into::<PreviewImage>(75, 50, 1.);
        assert_eq!(c.composite_cache.get_mut().stats.mip_builds, 6);
        c.set_tool(Tool::Brush).unwrap();
        c.set_brush_width(12.).unwrap();
        c.pointer_down(10., 10.).unwrap();
        c.pointer_move(15., 15.).unwrap();
        c.pointer_up().unwrap();
        let after = c.cached_viewport_into::<PreviewImage>(75, 50, 1.);
        assert!(before.rgba != after.rgba);
        assert_eq!(c.composite_cache.get_mut().stats.mip_builds, 7);
    }

    #[test]
    fn unchanged_tiles_are_reused() {
        let mut c = Controller::new(300, 200).unwrap();
        c.cached_document_into::<PreviewImage>();
        assert_eq!(c.composite_cache.get_mut().stats.committed_tiles, 6);
        c.cached_viewport_into::<PreviewImage>(300, 200, 1.);
        assert_eq!(c.composite_cache.get_mut().stats.committed_tiles, 6);
        c.set_tool(Tool::Brush).unwrap();
        c.pointer_down(30., 30.).unwrap();
        c.pointer_move(50., 50.).unwrap();
        c.cached_document_into::<PreviewImage>();
        assert_eq!(c.composite_cache.get_mut().stats.committed_tiles, 6);
        c.pointer_up().unwrap();
        c.cached_document_into::<PreviewImage>();
        assert_eq!(c.composite_cache.get_mut().stats.committed_tiles, 7);
    }

    #[test]
    fn busy_cache_uses_direct_sampling() {
        let c = Controller::new(300, 200).unwrap();
        let _busy = c.composite_cache.borrow_mut();
        assert_eq!(
            c.cached_document_into::<PreviewImage>().rgba,
            c.thumbnail(300, 200).rgba
        );
        assert_eq!(
            c.cached_viewport_into::<PreviewImage>(321, 198, 1.5).rgba,
            c.render_viewport(321, 198, 1.5).rgba
        );
    }

    fn isolated_budget() -> bool {
        // The core budget is process-wide. Keep other tests out of this measurement.
        if std::env::var_os("HOSHI_CACHE_CHILD").is_none() {
            assert!(
                std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", std::thread::current().name().unwrap()])
                    .env("HOSHI_CACHE_CHILD", "1")
                    .status()
                    .unwrap()
                    .success()
            );
            return false;
        }
        true
    }

    #[test]
    fn constrained_prefetch_preserves_finished_pixels() {
        use hoshi_core::{Color, Document, MemoryReservation, PixelStore, geometry::Affine};

        if !isolated_budget() {
            return;
        }
        let finish = |constrained| {
            let mut pixels = PixelStore::new(512, 512, Color::rgba(255, 255, 255, 255));
            for y in 0..512 {
                for x in (0..512).step_by(2) {
                    pixels.set(x, y, Color::rgba(0, 0, 0, 255)).unwrap();
                }
            }
            let doc = Document::from_pixels(512, 512, 96., pixels).unwrap();
            let mut c = Controller::from_document(doc);
            c.document
                .transform_pixels(Affine::scale(0.25, 0.25), false)
                .unwrap();
            // Leave room for the 400 KiB floating pyramid and one base tile.
            let pressure = MemoryReservation::new(4 * 1024 * 1024).unwrap();
            if constrained {
                configure_memory_budget(memory_usage() + 512 * 1024).unwrap();
            }
            c.cached_document_into::<PreviewImage>();
            drop(pressure);
            assert!(c.finish_moving_pixels().unwrap());
            c.thumbnail(512, 512).rgba
        };
        let expected = finish(false);
        assert!(finish(true) == expected);
    }

    #[test]
    fn prefetch_bounds_sparse_batches_by_workers_and_layer_storage() {
        if !isolated_budget() {
            return;
        }
        let mut c = Controller::new(1, 128 * 16).unwrap();
        for _ in 1..16 {
            c.add_layer("sparse").unwrap();
        }
        let tiles: Vec<_> = (0..16).map(|ty| (0, ty)).collect();
        let cache = c.composite_cache.get_mut();
        cache.threads = Some(1);
        cache.prefetch(&c.document, &tiles);
        assert_eq!(cache.stats.committed_tiles, 4);

        cache.clear();
        cache.stats = Default::default();
        cache.threads = Some(4);
        // All 16 narrow pixel buffers fit in 8 KiB, their signatures do not.
        configure_memory_budget(64 * 1024).unwrap();
        cache.prefetch(&c.document, &tiles);
        assert!((1..4).contains(&cache.stats.committed_tiles));
        assert_eq!(
            c.cached_document_into::<PreviewImage>().rgba,
            c.thumbnail(1, 128 * 16).rgba
        );
    }

    #[test]
    fn constrained_half_zoom_composites_each_tile_once() {
        if !isolated_budget() {
            return;
        }
        configure_memory_budget(64 * 1024 * 1024).unwrap();
        let mut c = Controller::new(2048, 2048).unwrap();
        c.zoom_at(0., 0., 0.5).unwrap();
        c.cached_viewport_into::<PreviewImage>(1024, 1024, 1.);
        assert_eq!(c.composite_cache.get_mut().stats.committed_tiles, 16 * 16);
    }

    #[test]
    fn tiny_budget() {
        if !isolated_budget() {
            return;
        }
        let mut c = Controller::new(384, 128).unwrap();
        let expected = c.thumbnail(384, 128);
        let _pressure = hoshi_core::MemoryReservation::new(6 * 128 * 128 * 4).unwrap();
        let initial = memory_usage();
        configure_memory_budget(initial + 2 * 128 * 128 * 4).unwrap();
        assert_eq!(c.cached_document_into::<PreviewImage>().rgba, expected.rgba);
        assert_eq!(c.composite_cache.get_mut().entries.len(), 2);
        c.composite_cache.get_mut().tile(&c.document, 1, 0).unwrap();
        c.composite_cache.get_mut().tile(&c.document, 0, 0).unwrap();
        assert!(
            !c.composite_cache
                .get_mut()
                .entries
                .contains_key(&super::Key(2, 0, None))
        );
        c.composite_cache.get_mut().clear();
        assert_eq!(memory_usage(), initial);
        configure_memory_budget(initial + 1).unwrap();
        assert_eq!(c.cached_document_into::<PreviewImage>().rgba, expected.rgba);
        assert!(c.composite_cache.get_mut().entries.is_empty());
        assert_eq!(
            c.cached_viewport_into::<PreviewImage>(384, 128, 1.).rgba,
            c.render_viewport(384, 128, 1.).rgba
        );

        c.set_tool(Tool::Rectangle).unwrap();
        c.pointer_down(10., 10.).unwrap();
        c.pointer_move(300., 70.).unwrap();
        assert_eq!(
            c.cached_document_into::<PreviewImage>().rgba,
            c.render_viewport(384, 128, 1.).rgba
        );
        assert!(c.composite_cache.get_mut().live.is_empty());
        configure_memory_budget(initial + 2 * 128 * 128 * 4).unwrap();
        c.cached_document_into::<PreviewImage>();
        assert_eq!(c.composite_cache.get_mut().live.len(), 2);
        c.cancel();
        c.cached_document_into::<PreviewImage>();
        assert!(c.composite_cache.get_mut().live.is_empty());
    }
}
