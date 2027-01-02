use super::*;
use crate::pixels::Tile;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// The writer never emits default-only tiles, but older files may contain a few.
const MAX_DEFAULT_TILE_RECORDS: u32 = 1_024;

impl Document {
    pub fn decode_project(bytes: &[u8]) -> Result<Self, ProjectError> {
        Self::read_project(std::io::Cursor::new(bytes))
    }
    /// Reads dense V1 and sparse V2/V3 files. Invalid input never replaces an open document.
    pub fn read_project(input: impl Read) -> Result<Self, ProjectError> {
        let mut r = CheckedReader {
            inner: input,
            crc: crc32fast::Hasher::new(),
        };
        if &r.array::<8>()? != MAGIC {
            return Err(ProjectError::InvalidData);
        }
        let version = r.number()?;
        if !(1..=VERSION).contains(&version) {
            return Err(ProjectError::UnsupportedVersion(version));
        }
        let (width, height, resolution, selected, count) = (
            r.number()?,
            r.number()?,
            r.number()?,
            r.number()? as usize,
            r.number()? as usize,
        );
        Self::validate_image_size(width, height).map_err(|_| ProjectError::InvalidDocument)?;
        Self::validate_resolution(f64::from(resolution) / 1000.)
            .map_err(|_| ProjectError::InvalidDocument)?;
        if count == 0 || count > MAX_LAYERS || selected >= count {
            return Err(ProjectError::InvalidDocument);
        }
        let profile = if version == 3 {
            if r.array::<3>()? != [0; 3] {
                return Err(ProjectError::NewerFeature);
            }
            r.chunks(ChunkList::Document)?
        } else {
            None
        };
        let mut layers = Vec::with_capacity(count);
        let mut tiles = (version == 3).then(TileIndex::default);
        let mut default_records = 0;
        for _ in 0..count {
            layers.push(r.layer(version, width, height, &mut tiles, &mut default_records)?);
        }
        let calculated = r.crc.finalize();
        let mut stored = [0; 4];
        r.inner.read_exact(&mut stored)?;
        if calculated != u32::from_le_bytes(stored) {
            return Err(ProjectError::Checksum);
        }
        let mut trailing = [0; 1];
        if r.inner.read(&mut trailing)? != 0 {
            return Err(ProjectError::InvalidData);
        }
        Ok(Self {
            state: State {
                profile: None,
                width,
                height,
                resolution,
                selected,
                layers,
                selection: None,
                floating: None,
            },
            active: None,
            history: History::default(),
            pixel_resampling: Resampling::Bicubic,
        }
        .with_profile(profile))
    }
}

// Cache the digest so growing the map never rehashes the pixel buffers.
struct TileKey {
    digest: u64,
    tile: Arc<Tile>,
}

impl Hash for TileKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.digest.hash(state);
    }
}

impl PartialEq for TileKey {
    fn eq(&self, other: &Self) -> bool {
        self.digest == other.digest
            && self.tile.width() == other.tile.width()
            && self.tile.height() == other.tile.height()
            && self.tile.colors() == other.tile.colors()
    }
}
impl Eq for TileKey {}

type TileIndex = HashMap<TileKey, MemoryReservation>;

fn deduplicate(
    tiles: &mut Option<TileIndex>,
    pixels: &mut PixelStore,
    tx: u32,
    ty: u32,
) -> Result<(), ProjectError> {
    let (Some(index), Some(tile)) = (tiles.as_mut(), pixels.tile_at(tx, ty)) else {
        return Ok(());
    };
    let mut hash = DefaultHasher::new();
    for c in tile.colors() {
        hash.write(&[c.r, c.g, c.b, c.a]);
    }
    let key = TileKey {
        digest: hash.finish(),
        tile: Arc::clone(tile),
    };
    if let Some((stored, _)) = index.get_key_value(&key) {
        return pixels
            .share_tile(tx, ty, Arc::clone(&stored.tile))
            .map_err(|_| ProjectError::InvalidData);
    }
    if let Ok(memory) = MemoryReservation::new(64)
        && index.try_reserve(1).is_ok()
    {
        index.insert(key, memory);
    } else {
        *tiles = None;
    }
    Ok(())
}

struct TileBuffer {
    bytes: Vec<u8>,
    _memory: MemoryReservation,
}

impl TileBuffer {
    fn new(size: usize) -> Result<Self, ProjectError> {
        let memory = MemoryReservation::new(size as u64).map_err(|_| ProjectError::MemoryLimit)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| ProjectError::MemoryLimit)?;
        bytes.resize(size, 0);
        Ok(Self {
            bytes,
            _memory: memory,
        })
    }
}

const fn payload_bound(decoded_size: usize) -> usize {
    decoded_size + decoded_size / 255 + 16
}

fn channel(color: &mut Color, index: u32) -> &mut u8 {
    match index % 4 {
        0 => &mut color.r,
        1 => &mut color.g,
        2 => &mut color.b,
        _ => &mut color.a,
    }
}

// lz4_flex accepts some nonconforming block endings. Check sequence
// boundaries without copying literals or expanding matches.
fn decode_block(block: &[u8], raw: &mut [u8]) -> Result<(), ProjectError> {
    let mut check = CheckedReader {
        inner: block,
        crc: crc32fast::Hasher::new(),
    };
    let size = u32::try_from(raw.len()).map_err(|_| ProjectError::InvalidData)?;
    check.walk_block(block.len(), size, |reader, range, offset| {
        if offset.is_none() {
            reader.inner = reader
                .inner
                .get(range.len()..)
                .ok_or(ProjectError::InvalidData)?;
        }
        Ok(())
    })?;
    let filled =
        lz4_flex::block::decompress_into(block, raw).map_err(|_| ProjectError::InvalidData)?;
    if filled != raw.len() {
        return Err(ProjectError::InvalidData);
    }
    Ok(())
}

enum ChunkList {
    Document,
    Layer,
}

struct CheckedReader<R> {
    inner: R,
    crc: crc32fast::Hasher,
}
impl<R: Read> CheckedReader<R> {
    fn chunks(&mut self, list: ChunkList) -> Result<Option<ColorProfile>, ProjectError> {
        let mut profile = None;
        let count = self.number()?;
        if count > 64 {
            return Err(ProjectError::InvalidData);
        }
        let mut tags = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let tag = self.array::<4>()?;
            let mut remaining = self.number()? as usize;
            if remaining > 16 * 1024 * 1024 || tags.contains(&tag) || !tag[0].is_ascii_alphabetic()
            {
                return Err(ProjectError::InvalidData);
            }
            tags.push(tag);
            if &tag == b"ICCP" && matches!(list, ChunkList::Document) {
                if remaining > color_profile::MAX_ICC_BYTES {
                    return Err(ProjectError::InvalidData);
                }
                let mut payload = TileBuffer::new(remaining)?;
                self.bytes(&mut payload.bytes)?;
                profile = Some(
                    ColorProfile::from_icc(&payload.bytes)
                        .map_err(|_| ProjectError::InvalidData)?,
                );
                continue;
            }
            if tag[0].is_ascii_uppercase() {
                return Err(ProjectError::NewerFeature);
            }
            let mut buffer = [0; 8192];
            while remaining > 0 {
                let take = remaining.min(buffer.len());
                self.bytes(buffer.split_at_mut(take).0)?;
                remaining -= take;
            }
        }
        Ok(profile)
    }

    fn layer(
        &mut self,
        version: u32,
        width: u32,
        height: u32,
        tiles: &mut Option<TileIndex>,
        default_records: &mut u32,
    ) -> Result<Layer, ProjectError> {
        let length = self.number()? as usize;
        if length == 0 || length > NAME_LIMIT {
            return Err(ProjectError::InvalidData);
        }
        let mut name = vec![0; length];
        self.bytes(&mut name)?;
        let name = String::from_utf8(name).map_err(|_| ProjectError::InvalidData)?;
        if !valid_layer_name(&name) {
            return Err(ProjectError::InvalidData);
        }
        let props = self.array::<2>()?;
        if props[0] > 1 {
            return Err(ProjectError::InvalidData);
        }

        if version == 3 {
            self.chunks(ChunkList::Layer)?;
        }
        let pixels = if version == 1 {
            self.dense(width, height)?
        } else {
            self.sparse(version, width, height, tiles, default_records)?
        };
        Ok(Layer {
            name,
            visible: props[0] == 1,
            opacity: props[1],
            blend_mode: crate::BlendMode::Normal,
            pixels: Arc::new(pixels),
        })
    }

    fn dense(&mut self, width: u32, height: u32) -> Result<PixelStore, ProjectError> {
        let first = self.color()?;
        let mut pixels = PixelStore::new(width, height, first);
        for y in 0..height {
            for x in 0..width {
                if x == 0 && y == 0 {
                    continue;
                }
                pixels
                    .set(x, y, self.color()?)
                    .map_err(|_| ProjectError::MemoryLimit)?;
            }
        }

        Ok(pixels)
    }

    fn sparse(
        &mut self,
        version: u32,
        width: u32,
        height: u32,
        tiles: &mut Option<TileIndex>,
        default_records: &mut u32,
    ) -> Result<PixelStore, ProjectError> {
        let mut pixels = PixelStore::new(width, height, self.color()?);
        let tile_count = self.number()?;
        let (columns, rows) = (width.div_ceil(TILE_SIZE), height.div_ceil(TILE_SIZE));
        if u64::from(tile_count) > u64::from(columns) * u64::from(rows) {
            return Err(ProjectError::InvalidData);
        }
        let mut decoded = None;
        let mut defaults = std::collections::HashMap::new();
        for index in 0..tile_count {
            let (tx, ty) = (self.number()?, self.number()?);
            if tx >= columns
                || ty >= rows
                || pixels.tile_id(tx, ty).is_some()
                || defaults.contains_key(&(tx, ty))
            {
                return Err(ProjectError::InvalidData);
            }
            let (x0, y0) = (tx * TILE_SIZE, ty * TILE_SIZE);

            if version == 3 {
                self.tile(&mut pixels, x0, y0, &mut decoded, tiles)?;
                deduplicate(tiles, &mut pixels, tx, ty)?;
            } else {
                for y in y0..(y0 + TILE_SIZE).min(height) {
                    for x in x0..(x0 + TILE_SIZE).min(width) {
                        pixels
                            .set(x, y, self.color()?)
                            .map_err(|_| ProjectError::MemoryLimit)?;
                    }
                }
            }
            // Only all-background records leave no coordinate in the store.
            if pixels.tile_id(tx, ty).is_none() {
                if version == 3 {
                    *default_records += 1;
                    if *default_records > MAX_DEFAULT_TILE_RECORDS {
                        return Err(ProjectError::InvalidData);
                    }
                }
                if index + 1 == tile_count {
                    break;
                }
                decoded = None;
                if memory_budget().saturating_sub(memory_usage()) < 32 {
                    *tiles = None;
                }
                let memory = MemoryReservation::new(32).map_err(|_| ProjectError::MemoryLimit)?;
                defaults
                    .try_reserve(1)
                    .map_err(|_| ProjectError::MemoryLimit)?;
                defaults.insert((tx, ty), memory);
            }
        }
        Ok(pixels)
    }

    fn tile(
        &mut self,
        pixels: &mut PixelStore,
        x0: u32,
        y0: u32,
        decoded: &mut Option<TileBuffer>,
        tiles: &mut Option<TileIndex>,
    ) -> Result<(), ProjectError> {
        let [codec] = self.array()?;
        let length = self.number()? as usize;
        let width = (pixels.width() - x0).min(TILE_SIZE);
        let height = (pixels.height() - y0).min(TILE_SIZE);
        let size = (width * height * 4) as usize;
        // The optional index must yield to required resident storage.
        // The decoder can discard its scratch buffer under pressure.
        let scratch = decoded.as_ref().map_or(0, |b| b.bytes.len());
        if memory_budget().saturating_sub(memory_usage()) < size.saturating_sub(scratch) as u64 {
            *tiles = None;
        }
        let stride = width as usize * 4;
        match codec {
            0 if length == size => {
                *decoded = None;
                let mut row = [0; TILE_SIZE as usize * 4];
                let (row, _) = row.split_at_mut(stride);
                for y in y0..y0 + height {
                    self.bytes(row)?;
                    Self::store_row(pixels, x0, y, row)?;
                }
            }
            1 if length <= payload_bound(size) => {
                // The compressed block and resident tile never overlap, but
                // the decoded buffer would coexist with each in turn.
                let reusable = decoded.as_ref().is_some_and(|b| b.bytes.len() >= size);
                if !reusable {
                    *decoded = None;
                }
                let needed = length.max(size) + if reusable { 0 } else { size };
                if memory_budget().saturating_sub(memory_usage()) < needed as u64 {
                    *decoded = None;
                    return self.direct_tile(pixels, x0, y0, length);
                }
                let buffer = match decoded {
                    Some(buffer) => buffer,
                    None => decoded.insert(TileBuffer::new(size)?),
                };
                let (raw, _) = buffer.bytes.split_at_mut(size);
                let mut block = TileBuffer::new(length)?;
                self.bytes(&mut block.bytes)?;
                decode_block(&block.bytes, raw)?;
                drop(block);
                for (y, row) in (y0..).zip(raw.chunks_exact(stride)) {
                    Self::store_row(pixels, x0, y, row)?;
                }
            }
            0 | 1 => return Err(ProjectError::InvalidData),
            _ => return Err(ProjectError::NewerFeature),
        }
        Ok(())
    }

    // Under memory pressure use the resident tile itself as the LZ4 history.
    // Each match can overlap its source, even within a single RGBA pixel.
    fn direct_tile(
        &mut self,
        pixels: &mut PixelStore,
        x0: u32,
        y0: u32,
        length: usize,
    ) -> Result<(), ProjectError> {
        let width = (pixels.width() - x0).min(TILE_SIZE);
        let size = width * (pixels.height() - y0).min(TILE_SIZE) * 4;
        let position = |i: u32| (x0 + i / 4 % width, y0 + i / 4 / width);
        self.walk_block(length, size, |reader, range, offset| {
            for i in range {
                let byte = if let Some(distance) = offset {
                    let source = i - distance;
                    let (sx, sy) = position(source);
                    *channel(&mut pixels.get(sx, sy), source)
                } else {
                    reader.array::<1>()?[0]
                };
                let (x, y) = position(i);
                let mut color = pixels.get(x, y);
                *channel(&mut color, i) = byte;
                pixels
                    .set(x, y, color)
                    .map_err(|_| ProjectError::MemoryLimit)?;
            }
            Ok(())
        })
    }

    // The visitor consumes literal bytes from the reader. Matches provide
    // a backward distance and consume no additional input.
    fn walk_block(
        &mut self,
        mut remaining: usize,
        size: u32,
        mut visit: impl FnMut(&mut Self, std::ops::Range<u32>, Option<u32>) -> Result<(), ProjectError>,
    ) -> Result<(), ProjectError> {
        let mut written = 0;
        loop {
            let token = self.block_byte(&mut remaining)?;
            let literals = self.run_length(&mut remaining, token >> 4)?;
            if literals > size - written || literals as usize > remaining {
                return Err(ProjectError::InvalidData);
            }
            remaining -= literals as usize;
            visit(self, written..written + literals, None)?;
            written += literals;
            if remaining == 0 {
                return if written == size {
                    Ok(())
                } else {
                    Err(ProjectError::InvalidData)
                };
            }
            // LZ4 matches must start at least 12 bytes before the output
            // ends and leave the final five bytes for literals.
            if size - written < 12 {
                return Err(ProjectError::InvalidData);
            }
            let offset = u32::from(u16::from_le_bytes([
                self.block_byte(&mut remaining)?,
                self.block_byte(&mut remaining)?,
            ]));
            let count = 4 + self.run_length(&mut remaining, token & 15)?;
            if offset == 0 || offset > written || count > size - written - 5 || remaining == 0 {
                return Err(ProjectError::InvalidData);
            }
            visit(self, written..written + count, Some(offset))?;
            written += count;
        }
    }

    fn block_byte(&mut self, remaining: &mut usize) -> Result<u8, ProjectError> {
        *remaining = remaining.checked_sub(1).ok_or(ProjectError::InvalidData)?;
        let [byte] = self.array()?;
        Ok(byte)
    }

    fn run_length(&mut self, remaining: &mut usize, nibble: u8) -> Result<u32, ProjectError> {
        let mut length = u32::from(nibble);
        if nibble == 15 {
            // The tile payload bound keeps the sum below 66,000 * 255.
            loop {
                let byte = self.block_byte(remaining)?;
                length += u32::from(byte);
                if byte != 255 {
                    break;
                }
            }
        }
        Ok(length)
    }

    fn store_row(pixels: &mut PixelStore, x0: u32, y: u32, row: &[u8]) -> Result<(), ProjectError> {
        let c = pixels.background();
        for (x, &[r, g, b, a]) in (x0..).zip(row.as_chunks::<4>().0) {
            let color = Color::rgba(r, g, b, a);
            if color != c {
                pixels
                    .set(x, y, color)
                    .map_err(|_| ProjectError::MemoryLimit)?;
            }
        }
        Ok(())
    }

    fn bytes(&mut self, bytes: &mut [u8]) -> Result<(), ProjectError> {
        self.inner.read_exact(bytes)?;
        self.crc.update(bytes);
        Ok(())
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], ProjectError> {
        let mut bytes = [0; N];
        self.bytes(&mut bytes)?;
        Ok(bytes)
    }
    fn number(&mut self) -> Result<u32, ProjectError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn color(&mut self) -> Result<Color, ProjectError> {
        let c = self.array::<4>()?;
        Ok(Color::rgba(c[0], c[1], c[2], c[3]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_digests_require_equal_colors_and_dimensions() {
        let key = |width, height, red| {
            let mut pixels = PixelStore::new(width, height, Color::TRANSPARENT);
            pixels.set(0, 0, Color::rgba(red, 0, 0, 255)).unwrap();
            TileKey {
                digest: 42,
                tile: Arc::clone(pixels.tile_at(0, 0).unwrap()),
            }
        };
        let mut index = TileIndex::new();
        index.insert(key(1, 2, 1), MemoryReservation::new(64).unwrap());
        assert!(index.contains_key(&key(1, 2, 1)));
        assert!(!index.contains_key(&key(1, 2, 2)));
        assert!(!index.contains_key(&key(2, 1, 1)));
    }

    #[test]
    fn compressed_payload_limit_is_inclusive() {
        // A full tile permits 65536 + 257 + 16 bytes. Only an in-range
        // length should reach the payload, which is deliberately invalid.
        for (length, consumed) in [(65_809u32, true), (65_810, false)] {
            let mut bytes = vec![1];
            bytes.extend(length.to_le_bytes());
            bytes.resize(5 + length as usize, 0xff);
            let mut reader = CheckedReader {
                inner: bytes.as_slice(),
                crc: crc32fast::Hasher::new(),
            };
            let mut pixels = PixelStore::new(128, 128, Color::TRANSPARENT);
            assert!(matches!(
                reader.tile(&mut pixels, 0, 0, &mut None, &mut None),
                Err(ProjectError::InvalidData)
            ));
            assert_eq!(reader.inner.is_empty(), consumed);
        }
    }

    #[test]
    fn both_decoders_check_matches_and_output_size() {
        fn direct(block: &[u8]) -> Result<PixelStore, ProjectError> {
            let mut reader = CheckedReader {
                inner: block,
                crc: crc32fast::Hasher::new(),
            };
            let mut pixels = PixelStore::new(2, 2, Color::TRANSPARENT);
            reader.direct_tile(&mut pixels, 0, 0, block.len())?;
            Ok(pixels)
        }

        // One literal, ten overlapping copies at distance one, five literals.
        let valid = &[0x16, 7, 1, 0, 0x50, 8, 9, 10, 11, 12];
        let pixels = direct(valid).unwrap();
        assert_eq!(pixels.get(0, 1), Color::rgba(7, 7, 7, 8));
        assert_eq!(pixels.get(1, 1), Color::rgba(9, 10, 11, 12));
        let mut raw = [0; 16];
        decode_block(valid, &mut raw).unwrap();
        assert_eq!(raw, [7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 8, 9, 10, 11, 12]);
        for block in [
            &[][..],                                           // missing token
            &[0x10, 7, 0, 0],                                  // zero offset
            &[0x10, 7, 2, 0],                                  // before the tile
            &[0x1f, 7, 1, 0, 0],                               // match exceeds the tile
            &[0xf0, 2],                                        // literals exceed the tile
            &[0xf0, 255],                                      // truncated length
            &[0x10, 7],                                        // incomplete tile
            &[0x16, 7, 1, 0],                                  // missing final sequence
            &[0x1b, 7, 1, 0],                                  // ends on a match
            &[0x1b, 7, 1, 0, 0],                               // empty final sequence
            &[0x17, 7, 1, 0, 0x40, 1, 2, 3, 4],                // only four final literals
            &[0x52, 1, 2, 3, 4, 5, 1, 0, 0x50, 1, 2, 3, 4, 5], // late match
        ] {
            for result in [direct(block).map(drop), decode_block(block, &mut raw)] {
                assert!(
                    matches!(result, Err(ProjectError::InvalidData)),
                    "{block:?}"
                );
            }
        }
    }

    #[test]
    fn duplicate_after_default_only_record_is_rejected() {
        let mut bytes = vec![0; 4];
        bytes.extend(2u32.to_le_bytes());
        for color in [[0; 4], [255; 4]] {
            bytes.extend(1u32.to_le_bytes());
            bytes.extend(0u32.to_le_bytes());
            bytes.extend(color);
        }
        let mut reader = CheckedReader {
            inner: bytes.as_slice(),
            crc: crc32fast::Hasher::new(),
        };
        assert!(matches!(
            reader.sparse(2, TILE_SIZE + 1, 1, &mut None, &mut 0),
            Err(ProjectError::InvalidData)
        ));
    }

    fn isolated_budget() -> bool {
        // Isolate the shared budget from concurrent tests.
        const CHILD: &str = "HOSHI_V3_REOPEN_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("running 1 test"),
                "{stdout}"
            );
            return false;
        }
        true
    }

    #[test]
    fn reopen_v1_as_v3_at_exact_memory_limit() {
        if !isolated_budget() {
            return;
        }
        const SIZE: u32 = 4096;
        const BUDGET: u64 = 64 * 1024 * 1024;
        configure_memory_budget(BUDGET).unwrap();
        let mut v1 = MAGIC.to_vec();
        for value in [1, SIZE, SIZE, 96_000, 0, 1, 1] {
            v1.extend(value.to_le_bytes());
        }
        // The first pixel sets the background. Every tile also contains white.
        v1.extend([b'L', 1, 255, 0, 0, 0, 255]);
        v1.resize(v1.len() + BUDGET as usize - 4, 255);
        // Keep all tiles distinct so sharing cannot mask an exact-budget failure.
        for y in (0..SIZE).step_by(TILE_SIZE as usize) {
            for x in (0..SIZE).step_by(TILE_SIZE as usize) {
                let offset = (y * SIZE + x + 1) * 4;
                let start = v1.len() - BUDGET as usize + offset as usize;
                v1[start..start + 4].copy_from_slice(&offset.to_le_bytes());
            }
        }
        v1.extend(crc32fast::hash(&v1).to_le_bytes());
        let document = Document::decode_project(&v1).unwrap();
        drop(v1);
        assert_eq!(memory_usage(), BUDGET);
        let mut v3 = Vec::new();
        document.write_project(&mut v3).unwrap();
        drop(document);
        let reopened = Document::decode_project(&v3).unwrap();
        assert_eq!(memory_usage(), BUDGET);
        let pixel = |i| reopened.composite_pixel(i, i, false);
        assert_eq!(pixel(0), Color::rgba(0, 0, 0, 255));
        assert_eq!(pixel(SIZE - 1), Color::rgba(255, 255, 255, 255));
    }

    #[test]
    fn reopen_v2_as_v3_at_memory_limit() {
        if !isolated_budget() {
            return;
        }
        // Leave enough scratch for the writer to compress each 128x1 tile.
        const COUNT: u32 = 36;
        let mut v2 = MAGIC.to_vec();
        for value in [2, COUNT * TILE_SIZE, 1, 96_000, 0, 1, 1] {
            v2.extend(value.to_le_bytes());
        }
        v2.extend([b'L', 1, 255, 0, 0, 0, 0]);
        v2.extend(COUNT.to_le_bytes());
        for tx in 0..COUNT {
            v2.extend(tx.to_le_bytes());
            v2.extend(0u32.to_le_bytes());
            v2.extend([1, 2, 3, 255].repeat(TILE_SIZE as usize));
        }
        v2.extend(crc32fast::hash(&v2).to_le_bytes());
        configure_memory_budget(u64::from(COUNT * (TILE_SIZE * 4 + 32))).unwrap();
        let document = Document::decode_project(&v2).unwrap();
        let mut v3 = Vec::new();
        document.write_project(&mut v3).unwrap();
        drop(document);
        assert!(v3.len() < v2.len());
        configure_memory_budget(u64::from(COUNT * TILE_SIZE * 4)).unwrap();
        let reopened = Document::decode_project(&v3).unwrap();
        for x in 0..COUNT * TILE_SIZE {
            assert_eq!(
                reopened.composite_pixel(x, 0, false),
                Color::rgba(1, 2, 3, 255)
            );
        }
    }
}
