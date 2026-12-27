use super::*;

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
        if version == 3 {
            if r.array::<3>()? != [0; 3] {
                return Err(ProjectError::NewerFeature);
            }
            r.chunks()?;
        }
        let mut layers = Vec::with_capacity(count);
        for _ in 0..count {
            layers.push(r.layer(version, width, height)?);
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
        })
    }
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

struct CheckedReader<R> {
    inner: R,
    crc: crc32fast::Hasher,
}
impl<R: Read> CheckedReader<R> {
    fn chunks(&mut self) -> Result<(), ProjectError> {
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
            if tag[0].is_ascii_uppercase() {
                return Err(ProjectError::NewerFeature);
            }
            tags.push(tag);
            let mut buffer = [0; 8192];
            while remaining > 0 {
                let take = remaining.min(buffer.len());
                self.bytes(buffer.split_at_mut(take).0)?;
                remaining -= take;
            }
        }
        Ok(())
    }

    fn layer(&mut self, version: u32, width: u32, height: u32) -> Result<Layer, ProjectError> {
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
            self.chunks()?;
        }
        let pixels = if version == 1 {
            self.dense(width, height)?
        } else {
            self.sparse(version, width, height)?
        };
        Ok(Layer {
            name,
            visible: props[0] == 1,
            opacity: props[1],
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
    ) -> Result<PixelStore, ProjectError> {
        let mut pixels = PixelStore::new(width, height, self.color()?);
        let tile_count = self.number()?;
        let (columns, rows) = (width.div_ceil(TILE_SIZE), height.div_ceil(TILE_SIZE));
        if u64::from(tile_count) > u64::from(columns) * u64::from(rows) {
            return Err(ProjectError::InvalidData);
        }
        // A lone V3 tile needs no duplicate tracking at the save-time budget.
        let track = version != 3 || tile_count > 1;
        let mut decoded = None;
        let _coordinates =
            MemoryReservation::new(if track { u64::from(tile_count) * 32 } else { 0 })
                .map_err(|_| ProjectError::MemoryLimit)?;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..tile_count {
            let (tx, ty) = (self.number()?, self.number()?);
            if tx >= columns || ty >= rows {
                return Err(ProjectError::InvalidData);
            }
            // Do not allocate a huge coordinate table solely because an
            // untrusted header declared many tiles; grow as data arrives.
            if track {
                seen.try_reserve(1).map_err(|_| ProjectError::MemoryLimit)?;
                if !seen.insert((tx, ty)) {
                    return Err(ProjectError::InvalidData);
                }
            }
            let (x0, y0) = (tx * TILE_SIZE, ty * TILE_SIZE);

            if version == 3 {
                self.tile(&mut pixels, x0, y0, &mut decoded)?;
            } else {
                for y in y0..(y0 + TILE_SIZE).min(height) {
                    for x in x0..(x0 + TILE_SIZE).min(width) {
                        pixels
                            .set(x, y, self.color()?)
                            .map_err(|_| ProjectError::MemoryLimit)?;
                    }
                }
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
    ) -> Result<(), ProjectError> {
        let [codec] = self.array()?;
        let length = self.number()? as usize;
        let width = (pixels.width() - x0).min(TILE_SIZE);
        let height = (pixels.height() - y0).min(TILE_SIZE);
        let size = (width * height * 4) as usize;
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
            1 if length <= lz4_flex::block::get_maximum_output_size(size) => {
                let buffer = match decoded {
                    Some(buffer) if buffer.bytes.len() >= size => buffer,
                    _ => {
                        *decoded = None;
                        decoded.insert(TileBuffer::new(size)?)
                    }
                };
                let (raw, _) = buffer.bytes.split_at_mut(size);
                let mut block = TileBuffer::new(length)?;
                self.bytes(&mut block.bytes)?;
                let filled = lz4_flex::block::decompress_into(&block.bytes, raw)
                    .map_err(|_| ProjectError::InvalidData)?;
                if filled != size {
                    return Err(ProjectError::InvalidData);
                }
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
