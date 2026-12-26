//! Committed composites only. Live edits are applied by the preview sampler.
use hoshi_core::{Color, Document, Error, MemoryReservation, TILE_SIZE, TileSignature};
use std::collections::{BTreeSet, HashMap};

const CACHE_BUDGET_DIVISOR: u64 = 4;

type Key = (u32, u32);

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

#[derive(Default)]
pub(super) struct CompositeCache {
    entries: HashMap<Key, Entry>,
    recency: BTreeSet<(u64, Key)>,
    bytes: u64,
    clock: u64,
    size: (u32, u32),
    #[cfg(test)]
    composites: usize,
    #[cfg(test)]
    mip_builds: usize,
}

impl CompositeCache {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn sync_size(&mut self, doc: &Document) {
        let size = (doc.width(), doc.height());
        if self.size != size {
            self.clear();
            self.size = size;
        }
    }

    fn remove(&mut self, key: Key) {
        if let Some(entry) = self.entries.remove(&key) {
            self.bytes -= size_of_val(entry.pixels.as_slice()) as u64;
            if let Some(mips) = entry.mips {
                for level in mips.levels {
                    self.bytes -= size_of_val(level.as_slice()) as u64;
                }
            }
            self.recency.remove(&(entry.last_used, key));
        }
    }

    fn reserve(&mut self, bytes: u64) -> Result<MemoryReservation, Error> {
        let limit = hoshi_core::memory_budget() / CACHE_BUDGET_DIVISOR;
        let available = limit.checked_sub(bytes).ok_or(Error::MemoryLimit)?;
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
        let reservation = self.reserve(bytes);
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
        #[cfg(test)]
        {
            self.mip_builds += 1;
        }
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
                if level > 0 && self.entries.get(&(tx, ty))?.mips.is_none() {
                    self.build_mips(doc, (tx, ty)).ok()?;
                }
            }
        }
        // A tight budget may have evicted an earlier neighbor.
        let get = |x, y| {
            let entry = self.entries.get(&(x, y))?;
            if level == 0 {
                Some(entry.pixels.as_slice())
            } else {
                Some(entry.mips.as_ref()?.levels.get(level - 1)?.as_slice())
            }
        };
        let row = |y| Some([get(xs[0], y)?, get(xs[1], y)?]);
        Some([row(ys[0])?, row(ys[1])?])
    }

    // If even one tile cannot fit, the caller samples directly without scratch space.
    pub(super) fn tile(&mut self, doc: &Document, tx: u32, ty: u32) -> Result<&[Color], Error> {
        let key = (tx, ty);
        let signature = doc.tile_signature(tx, ty)?;
        self.clock += 1;
        if let Some(entry) = self.entries.get(&key) {
            if entry.signature != signature {
                self.remove(key);
            } else {
                self.recency.remove(&(entry.last_used, key));
            }
        }
        if !self.entries.contains_key(&key) {
            let width = TILE_SIZE.min(doc.width() - tx * TILE_SIZE);
            let height = TILE_SIZE.min(doc.height() - ty * TILE_SIZE);
            let len = (width * height) as usize;
            let reservation = self.reserve((len * size_of::<Color>()) as u64)?;
            let mut pixels = Vec::new();
            pixels
                .try_reserve_exact(len)
                .map_err(|_| Error::MemoryLimit)?;
            pixels.resize(len, Color::TRANSPARENT);
            doc.composite_tile(tx, ty, &mut pixels)?;
            #[cfg(test)]
            {
                self.composites += 1;
            }
            self.bytes += size_of_val(pixels.as_slice()) as u64;
            self.entries.insert(
                key,
                Entry {
                    mips: None,
                    signature,
                    pixels,
                    _reservation: reservation,
                    last_used: self.clock,
                },
            );
        }
        let entry = self.entries.get_mut(&key).ok_or(Error::InvalidDimensions)?;
        entry.last_used = self.clock;
        self.recency.insert((self.clock, key));
        Ok(&entry.pixels)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Controller, PreviewImage, Tool};
    use hoshi_core::{configure_memory_budget, memory_usage};

    #[test]
    fn only_the_edited_tile_rebuilds_mips() {
        let mut c = Controller::new(300, 200).unwrap();
        c.zoom_at(0., 0., 0.25).unwrap();
        let before = c.cached_viewport_into::<PreviewImage>(75, 50, 1.);
        assert_eq!(c.composite_cache.get_mut().mip_builds, 6);
        c.set_tool(Tool::Brush).unwrap();
        c.set_brush_width(12.).unwrap();
        c.pointer_down(10., 10.).unwrap();
        c.pointer_move(15., 15.).unwrap();
        c.pointer_up().unwrap();
        let after = c.cached_viewport_into::<PreviewImage>(75, 50, 1.);
        assert!(before.rgba != after.rgba);
        assert_eq!(c.composite_cache.get_mut().mip_builds, 7);
    }

    #[test]
    fn unchanged_tiles_are_reused() {
        let mut c = Controller::new(300, 200).unwrap();
        c.cached_document_into::<PreviewImage>();
        assert_eq!(c.composite_cache.get_mut().composites, 6);
        c.cached_viewport_into::<PreviewImage>(300, 200, 1.);
        assert_eq!(c.composite_cache.get_mut().composites, 6);
        c.set_tool(Tool::Brush).unwrap();
        c.pointer_down(30., 30.).unwrap();
        c.pointer_move(50., 50.).unwrap();
        c.cached_document_into::<PreviewImage>();
        assert_eq!(c.composite_cache.get_mut().composites, 6);
        c.pointer_up().unwrap();
        c.cached_document_into::<PreviewImage>();
        assert_eq!(c.composite_cache.get_mut().composites, 7);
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

    #[test]
    fn tiny_budget() {
        // The core budget is process-wide. Keep other tests out of this measurement.
        if std::env::var_os("HOSHI_CACHE_CHILD").is_none() {
            assert!(
                std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "composite_cache::tests::tiny_budget"])
                    .env("HOSHI_CACHE_CHILD", "1")
                    .status()
                    .unwrap()
                    .success()
            );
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
        assert!(!c.composite_cache.get_mut().entries.contains_key(&(2, 0)));
        c.composite_cache.get_mut().clear();
        assert_eq!(memory_usage(), initial);
        configure_memory_budget(initial + 1).unwrap();
        assert_eq!(c.cached_document_into::<PreviewImage>().rgba, expected.rgba);
        assert!(c.composite_cache.get_mut().entries.is_empty());
    }
}
