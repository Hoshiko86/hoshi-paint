use super::*;

impl Document {
    pub fn decode_project(bytes: &[u8]) -> Result<Self, ProjectError> {
        Self::read_project(std::io::Cursor::new(bytes))
    }
    /// Reads old dense V1 and sparse V2 files. Invalid input never replaces an open document.
    pub fn read_project(input: impl Read) -> Result<Self, ProjectError> {
        let mut r = CheckedReader {
            inner: input,
            crc: crc32fast::Hasher::new(),
        };
        if &r.array::<8>()? != MAGIC {
            return Err(ProjectError::InvalidData);
        }
        let version = r.number()?;
        if !matches!(version, 1 | 2) {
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
        let mut layers = Vec::with_capacity(count);
        for _ in 0..count {
            let length = r.number()? as usize;
            if length == 0 || length > NAME_LIMIT {
                return Err(ProjectError::InvalidData);
            }
            let mut name = vec![0; length];
            r.bytes(&mut name)?;
            let name = String::from_utf8(name).map_err(|_| ProjectError::InvalidData)?;
            if !valid_layer_name(&name) {
                return Err(ProjectError::InvalidData);
            }
            let props = r.array::<2>()?;
            if props[0] > 1 {
                return Err(ProjectError::InvalidData);
            }
            let mut pixels;
            if version == 1 {
                let first = r.color()?;
                pixels = PixelStore::new(width, height, first);
                for y in 0..height {
                    for x in 0..width {
                        if x == 0 && y == 0 {
                            continue;
                        }
                        pixels
                            .set(x, y, r.color()?)
                            .map_err(|_| ProjectError::MemoryLimit)?;
                    }
                }
            } else {
                pixels = PixelStore::new(width, height, r.color()?);
                let tile_count = r.number()?;
                let (columns, rows) = (width.div_ceil(TILE_SIZE), height.div_ceil(TILE_SIZE));
                if u64::from(tile_count) > u64::from(columns) * u64::from(rows) {
                    return Err(ProjectError::InvalidData);
                }
                let _coordinates = MemoryReservation::new(u64::from(tile_count) * 32)
                    .map_err(|_| ProjectError::MemoryLimit)?;
                let mut seen = std::collections::HashSet::new();
                for _ in 0..tile_count {
                    let (tx, ty) = (r.number()?, r.number()?);
                    if tx >= columns || ty >= rows {
                        return Err(ProjectError::InvalidData);
                    }
                    // Do not allocate a huge coordinate table solely because an
                    // untrusted header declared many tiles; grow as data arrives.
                    seen.try_reserve(1).map_err(|_| ProjectError::MemoryLimit)?;
                    if !seen.insert((tx, ty)) {
                        return Err(ProjectError::InvalidData);
                    }
                    let (x0, y0) = (tx * TILE_SIZE, ty * TILE_SIZE);
                    for y in y0..(y0 + TILE_SIZE).min(height) {
                        for x in x0..(x0 + TILE_SIZE).min(width) {
                            pixels
                                .set(x, y, r.color()?)
                                .map_err(|_| ProjectError::MemoryLimit)?;
                        }
                    }
                }
            }
            layers.push(Layer {
                name,
                visible: props[0] == 1,
                opacity: props[1],
                pixels: Arc::new(pixels),
            });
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

struct CheckedReader<R> {
    inner: R,
    crc: crc32fast::Hasher,
}
impl<R: Read> CheckedReader<R> {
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
