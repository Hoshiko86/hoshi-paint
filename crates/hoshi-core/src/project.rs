//! Versioned, checksummed layered data with bounded streaming I/O.
use super::*;
use std::io::{Read, Write};
const MAGIC: &[u8; 8] = b"HOSHIPNT";
const VERSION: u32 = 2;
const NAME_LIMIT: usize = 1024;

/// Layer names must be nonblank and fit the format's UTF-8 byte limit.
pub(crate) fn valid_layer_name(name: &str) -> bool {
    name.len() <= NAME_LIMIT && !name.trim().is_empty()
}

#[derive(Clone, Debug)]
pub struct DocumentSnapshot(State);
impl DocumentSnapshot {
    pub fn sampler(&self, preview: Option<Shape>) -> CompositeSampler<'_> {
        CompositeSampler::new(&self.0, preview)
    }
    pub fn composite_pixel(&self, x: u32, y: u32, preview: Option<Shape>) -> Color {
        self.sampler(preview).pixel(x, y)
    }
    /// Cheap cache check. Equality compares content when storage differs.
    pub fn same_storage_as(&self, document: &Document) -> bool {
        let s = &document.state;
        (self.0.width, self.0.height, self.0.resolution) == (s.width, s.height, s.resolution)
            && match (&self.0.floating, &s.floating) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && self.0.layers.len() == s.layers.len()
            && self.0.layers.iter().zip(&s.layers).all(|(a, b)| {
                a.name == b.name
                    && a.visible == b.visible
                    && a.opacity == b.opacity
                    && Arc::ptr_eq(&a.pixels, &b.pixels)
            })
    }
}
impl PartialEq for DocumentSnapshot {
    fn eq(&self, other: &Self) -> bool {
        (self.0.width, self.0.height, self.0.resolution)
            == (other.0.width, other.0.height, other.0.resolution)
            && self.0.layers == other.0.layers
            && self.0.floating == other.0.floating
    }
}
impl Eq for DocumentSnapshot {}
/// Developer-facing description for logs. Adapters map each variant to text
/// in their locale catalogs.
#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("truncated or invalid project data")]
    InvalidData,
    #[error("unsupported project version {0}")]
    UnsupportedVersion(u32),
    #[error("document exceeds project limits")]
    InvalidDocument,
    #[error("active shape")]
    ActiveShape,
    #[error("project checksum mismatch")]
    Checksum,
    #[error("memory budget exceeded")]
    MemoryLimit,
    #[error("io: {0}")]
    Io(#[source] std::io::Error),
}
impl From<std::io::Error> for ProjectError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::UnexpectedEof {
            Self::InvalidData
        } else {
            Self::Io(e)
        }
    }
}
impl Document {
    pub fn snapshot(&self) -> DocumentSnapshot {
        DocumentSnapshot(self.state.clone())
    }
    pub fn from_rgba(
        width: u32,
        height: u32,
        resolution: f64,
        pixels: Vec<Color>,
    ) -> Result<Self, Error> {
        Self::validate_image_size(width, height)?;
        let pixels = PixelStore::from_vec(width, height, pixels)?;
        Self::from_pixels(width, height, resolution, pixels)
    }
    pub fn from_pixels(
        width: u32,
        height: u32,
        resolution: f64,
        pixels: PixelStore,
    ) -> Result<Self, Error> {
        Self::validate_image_size(width, height)?;
        Self::validate_resolution(resolution)?;
        if pixels.width() != width || pixels.height() != height {
            return Err(Error::InvalidDimensions);
        }
        let mut d = Self::new_with_background(width, height, resolution, Color::TRANSPARENT)?;
        d.state.layers[0].pixels = Arc::new(pixels);
        Ok(d)
    }
    pub fn has_transparency(&self) -> bool {
        self.has_transparency_fast()
    }
    /// Explicit, undoable preparation for a flat format, after user consent.
    pub fn flatten_for_save(&mut self, matte: Option<Color>) -> Result<(), Error> {
        self.finish_pixels()?;
        let pixels = self.flattened_pixels(matte)?;
        if self.state.layers.len() == 1
            && self.state.layers[0].visible
            && self.state.layers[0].opacity == 255
            && *self.state.layers[0].pixels == pixels
        {
            return Ok(());
        }
        let before = self.state.clone();
        // The result keeps the bottom layer's name.
        let name = std::mem::take(&mut self.state.layers[0].name);
        self.state.layers = vec![Layer {
            name,
            visible: true,
            opacity: 255,
            pixels: Arc::new(pixels),
        }];
        self.state.selected = 0;
        self.checkpoint(before, HistoryLabel::FlattenForSave)?;
        Ok(())
    }
    /// Stream V2 tile records without allocating an encoded copy of the document.
    pub fn write_project(&self, output: impl Write) -> Result<(), ProjectError> {
        let finished = self.project_floating_layer()?;
        self.write_project_layers(output, finished.as_ref())
    }

    fn project_floating_layer(&self) -> Result<Option<(usize, PixelStore)>, ProjectError> {
        if self.reject_live_edit().is_err() {
            return Err(ProjectError::ActiveShape);
        }
        self.state
            .floating
            .as_deref()
            .map(|floating| {
                let layer = self
                    .state
                    .layers
                    .get(floating.layer)
                    .ok_or(ProjectError::InvalidDocument)?;
                let pixels = floating
                    .finished_layer(&layer.pixels, self.pixel_resampling)
                    .map_err(|_| ProjectError::MemoryLimit)?;
                Ok((floating.layer, pixels))
            })
            .transpose()
    }

    fn write_project_layers(
        &self,
        output: impl Write,
        finished: Option<&(usize, PixelStore)>,
    ) -> Result<(), ProjectError> {
        let mut w = CheckedWriter {
            inner: output,
            crc: crc32fast::Hasher::new(),
        };
        w.bytes(MAGIC)?;
        for value in [
            VERSION,
            self.width(),
            self.height(),
            self.state.resolution,
            u32::try_from(self.state.selected).map_err(|_| ProjectError::InvalidDocument)?,
            u32::try_from(self.state.layers.len()).map_err(|_| ProjectError::InvalidDocument)?,
        ] {
            w.number(value)?;
        }
        for (index, layer) in self.state.layers.iter().enumerate() {
            let pixels = project_pixels(index, layer, finished);
            let name = layer.name.as_bytes();
            if !valid_layer_name(&layer.name) {
                return Err(ProjectError::InvalidDocument);
            }
            w.number(u32::try_from(name.len()).map_err(|_| ProjectError::InvalidDocument)?)?;
            w.bytes(name)?;
            w.bytes(&[u8::from(layer.visible), layer.opacity])?;
            let c = pixels.background();
            w.bytes(&[c.r, c.g, c.b, c.a])?;
            let count = pixels.tile_positions().count();
            w.number(u32::try_from(count).map_err(|_| ProjectError::InvalidDocument)?)?;
            for (tx, ty) in pixels.tile_positions() {
                w.number(tx)?;
                w.number(ty)?;
                let (x0, y0) = (tx * TILE_SIZE, ty * TILE_SIZE);
                for y in y0..(y0 + TILE_SIZE).min(self.height()) {
                    for x in x0..(x0 + TILE_SIZE).min(self.width()) {
                        let c = pixels.get(x, y);
                        w.bytes(&[c.r, c.g, c.b, c.a])?;
                    }
                }
            }
        }
        let crc = w.crc.finalize();
        w.inner.write_all(&crc.to_le_bytes())?;
        Ok(())
    }
    /// Convenience for small in-memory callers. Desktop saving uses streaming I/O.
    pub fn encode_project(&self) -> Result<Vec<u8>, ProjectError> {
        let finished = self.project_floating_layer()?;
        let estimate = self
            .state
            .layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                16u64
                    + layer.name.len() as u64
                    + project_pixels(index, layer, finished.as_ref())
                        .tile_positions()
                        .count() as u64
                        * (8 + u64::from(TILE_SIZE) * u64::from(TILE_SIZE) * 4)
            })
            .sum::<u64>()
            + 36;
        let _memory = MemoryReservation::new(estimate).map_err(|_| ProjectError::MemoryLimit)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(usize::try_from(estimate).map_err(|_| ProjectError::MemoryLimit)?)
            .map_err(|_| ProjectError::MemoryLimit)?;
        self.write_project_layers(&mut output, finished.as_ref())?;
        Ok(output)
    }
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
fn project_pixels<'a>(
    index: usize,
    layer: &'a Layer,
    finished: Option<&'a (usize, PixelStore)>,
) -> &'a PixelStore {
    match finished {
        Some((layer_index, pixels)) if *layer_index == index => pixels,
        _ => &layer.pixels,
    }
}

struct CheckedWriter<W> {
    inner: W,
    crc: crc32fast::Hasher,
}
impl<W: Write> CheckedWriter<W> {
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), ProjectError> {
        self.inner.write_all(bytes)?;
        self.crc.update(bytes);
        Ok(())
    }
    fn number(&mut self, value: u32) -> Result<(), ProjectError> {
        self.bytes(&value.to_le_bytes())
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_skips_only_an_unchanged_visible_opaque_single_layer() {
        let clear = Color::TRANSPARENT;
        let matte = Color::rgba(10, 20, 30, 255);
        // Transparent pixels isolate each metadata condition. Only a matte changes RGBA.
        for (extra, visible, opacity, background, changes) in [
            (false, true, 255, None, false),
            (true, true, 255, None, true),
            (false, false, 255, None, true),
            (false, true, 254, None, true),
            (false, true, 255, Some(matte), true),
        ] {
            let mut d = Document::new_with_background(1, 1, 96., clear).unwrap();
            d.rename_layer(0, "Base").unwrap();
            d.set_layer_properties(0, visible, opacity).unwrap();
            if extra {
                d.add_layer("Top").unwrap();
            }
            let before = d.snapshot();
            let steps = d.undo_len();
            d.flatten_for_save(background).unwrap();
            assert_eq!(d.undo_len(), steps + usize::from(changes));
            assert_eq!(d.layers().len(), 1);
            assert_eq!(d.selected_layer(), 0);
            let layer = &d.layers()[0];
            assert_eq!(layer.name, "Base");
            assert!(layer.visible);
            assert_eq!(layer.opacity, 255);
            assert_eq!(layer.pixels.get(0, 0), background.unwrap_or(clear));
            if changes {
                d.undo().unwrap();
                assert_eq!(before, d.snapshot());
            } else {
                assert!(before.same_storage_as(&d));
            }
        }
    }

    #[test]
    fn layered_stream_preserves_every_sample_and_composites_visible_colors() {
        let red = Color::rgba(255, 0, 0, 255);
        let blue = Color::rgba(0, 0, 255, 255);
        let white = Color::rgba(255, 255, 255, 255);
        let inputs = [
            ("Base", true, 255, [red, blue]),
            ("Hidden", false, 93, [white, Color::rgba(9, 8, 7, 0)]),
            ("星", true, 128, [blue, red]),
        ];
        let mut d = Document::new_with_background(2, 1, 144.125, Color::TRANSPARENT).unwrap();
        for (i, (name, visible, opacity, colors)) in inputs.into_iter().enumerate() {
            if i == 0 {
                d.rename_layer(0, name).unwrap();
            } else {
                d.add_layer(name).unwrap();
            }
            d.set_layer_properties(i, visible, opacity).unwrap();
            d.state.layers[i].pixels =
                Arc::new(PixelStore::from_vec(2, 1, colors.to_vec()).unwrap());
        }
        d.select_layer(1).unwrap();
        let bytes = d.encode_project().unwrap();
        let loaded = Document::read_project(bytes.as_slice()).unwrap();
        assert_eq!(
            (loaded.width(), loaded.height(), loaded.state.resolution),
            (2, 1, 144125)
        );
        assert_eq!(loaded.selected_layer(), 1);
        assert_eq!(loaded.layers().len(), inputs.len());
        for (layer, (name, visible, opacity, colors)) in loaded.layers().iter().zip(inputs) {
            assert_eq!(
                (layer.name.as_str(), layer.visible, layer.opacity),
                (name, visible, opacity)
            );
            assert_eq!([layer.pixels.get(0, 0), layer.pixels.get(1, 0)], colors);
        }
        // Over opaque pixels, the top contributes 128/255 and the base 127/255.
        let snapshot = loaded.snapshot();
        assert_eq!(
            snapshot.composite_pixel(0, 0, None),
            Color::rgba(127, 0, 128, 255)
        );
        assert_eq!(
            snapshot.composite_pixel(1, 0, None),
            Color::rgba(128, 0, 127, 255)
        );
    }

    #[test]
    fn snapshot_comparisons_detect_each_independent_change() {
        // Start each comparison with shared storage and vary just one field.
        fn check(change: fn(&mut State)) {
            let mut d = Document::new(2, 3).unwrap();
            let saved = d.snapshot();
            change(&mut d.state);
            assert!(!saved.same_storage_as(&d));
            assert_ne!(saved, d.snapshot());
        }
        check(|s| s.width += 1);
        check(|s| s.height += 1);
        check(|s| s.resolution += 1);
        check(|s| s.layers.push(s.layers[0].clone()));
        check(|s| s.layers[0].name.push('x'));
        check(|s| s.layers[0].visible = false);
        check(|s| s.layers[0].opacity = 254);
        check(|s| {
            Arc::make_mut(&mut s.layers[0].pixels)
                .set(1, 2, Color::rgba(1, 2, 3, 4))
                .unwrap()
        });
        let mut d = Document::new(2, 3).unwrap();
        d.transform_pixels(crate::geometry::Affine::translate(1., 0.), true)
            .unwrap();
        let floating = d.snapshot();
        assert!(floating.same_storage_as(&d));
        d.state.floating = None;
        assert!(!floating.same_storage_as(&d));
        assert_ne!(floating, d.snapshot());
        // Separate allocations with identical pixels compare equal by content only.
        let saved = d.snapshot();
        Arc::make_mut(&mut d.state.layers[0].pixels);
        assert_eq!(saved, d.snapshot());
        assert!(!saved.same_storage_as(&d));
    }

    #[test]
    fn v2_reader_reports_the_specific_invalid_field() {
        let mut d = Document::new(1, 1).unwrap();
        d.rename_layer(0, "A").unwrap();
        Arc::make_mut(&mut d.state.layers[0].pixels)
            .set(0, 0, Color::rgba(1, 2, 3, 4))
            .unwrap();
        let original = d.encode_project().unwrap();
        for end in 0..original.len() {
            assert!(
                matches!(
                    Document::read_project(&original[..end]),
                    Err(ProjectError::InvalidData)
                ),
                "end {end}"
            );
        }
        // V2 header: magic, version, dimensions, resolution, selected index and count.
        for (offset, value) in [
            (12, 0u32),
            (16, 0),
            (20, 0),
            (24, 1),
            (28, 0),
            (28, MAX_LAYERS as u32 + 1),
        ] {
            let mut bytes = original.clone();
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            checksum(&mut bytes);
            assert!(
                matches!(
                    Document::read_project(bytes.as_slice()),
                    Err(ProjectError::InvalidDocument)
                ),
                "offset {offset}"
            );
        }
        // One-byte name puts visibility at 37, tile count at 43 and x/y at 47/51.
        for (offset, value) in [
            (0, 0),
            (32, 0),
            (36, b' '),
            (36, 255),
            (37, 2),
            (43, 2),
            (47, 1),
            (51, 1),
        ] {
            let mut bytes = original.clone();
            bytes[offset] = value;
            checksum(&mut bytes);
            assert!(
                matches!(
                    Document::read_project(bytes.as_slice()),
                    Err(ProjectError::InvalidData)
                ),
                "offset {offset}"
            );
        }
        let mut trailing = original;
        trailing.push(0);
        assert!(matches!(
            Document::read_project(trailing.as_slice()),
            Err(ProjectError::InvalidData)
        ));
        for name in [" ".to_owned(), "x".repeat(NAME_LIMIT + 1)] {
            d.state.layers[0].name = name;
            assert!(matches!(
                d.encode_project(),
                Err(ProjectError::InvalidDocument)
            ));
        }
        d.state.layers[0].name = "x".repeat(NAME_LIMIT);
        let bytes = d.encode_project().unwrap();
        assert_eq!(
            Document::read_project(bytes.as_slice()).unwrap().snapshot(),
            d.snapshot()
        );
    }
    struct FailingReader(std::io::ErrorKind);
    impl Read for FailingReader {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(self.0, "reader failure"))
        }
    }
    #[test]
    fn reader_io_error_preserves_kind_and_source() {
        let error = Document::read_project(FailingReader(std::io::ErrorKind::PermissionDenied))
            .err()
            .unwrap();
        assert!(matches!(
            &error,
            ProjectError::Io(source) if source.kind() == std::io::ErrorKind::PermissionDenied
        ));
        let source = std::error::Error::source(&error).unwrap();
        assert_eq!(
            source.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(error.to_string(), "io: reader failure");
    }
    #[test]
    fn reader_unexpected_eof_still_maps_to_invalid_data() {
        assert!(matches!(
            Document::read_project(FailingReader(std::io::ErrorKind::UnexpectedEof)),
            Err(ProjectError::InvalidData)
        ));
    }
    fn checksum(bytes: &mut [u8]) {
        let end = bytes.len() - 4;
        let crc = crc32fast::hash(&bytes[..end]);
        bytes[end..].copy_from_slice(&crc.to_le_bytes());
    }
    #[test]
    fn layered_round_trip_preserves_data_and_excludes_history() {
        let mut d = Document::from_rgba(
            2,
            1,
            300.125,
            vec![Color::rgba(1, 2, 3, 0), Color::rgba(4, 5, 6, 127)],
        )
        .unwrap();
        d.rename_layer(0, "星 background").unwrap();
        d.add_layer("Overlay").unwrap();
        d.set_layer_properties(1, false, 83).unwrap();
        d.select_layer(1).unwrap();
        let decoded = Document::decode_project(&d.encode_project().unwrap()).unwrap();
        assert_eq!(decoded.snapshot(), d.snapshot());
        assert_eq!(decoded.selected_layer(), 1);
        assert_eq!(decoded.undo_len(), 0);
        assert_eq!(decoded.layers()[0].pixels()[0], Color::rgba(1, 2, 3, 0));
        let saved = d.snapshot();
        d.select_layer(0).unwrap();
        assert_eq!(saved, d.snapshot());
        assert!(saved.same_storage_as(&d));
        d.flatten_for_save(Some(Color::rgba(255, 255, 255, 255)))
            .unwrap();
        assert_eq!(d.layers().len(), 1);
        assert!(!d.has_transparency());
        d.undo().unwrap();
        assert_eq!(d.snapshot(), saved);
    }
    #[test]
    fn corrupt_or_hostile_projects_are_rejected_before_allocation() {
        let original = Document::new(2, 2).unwrap().encode_project().unwrap();
        let mut bytes = original.clone();
        bytes[38] ^= 1;
        assert!(matches!(
            Document::decode_project(&bytes).err().unwrap(),
            ProjectError::Checksum
        ));
        for length in [0, 8, 32, original.len() - 1] {
            assert!(Document::decode_project(&original[..length]).is_err());
        }
        let mut bytes = original.clone();
        bytes[8..12].copy_from_slice(&99u32.to_le_bytes());
        checksum(&mut bytes);
        assert!(matches!(
            Document::decode_project(&bytes).err().unwrap(),
            ProjectError::UnsupportedVersion(99)
        ));
        for (offset, value) in [(12, u32::MAX), (24, 32), (28, 33), (32, u32::MAX)] {
            let mut bytes = original.clone();
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            checksum(&mut bytes);
            assert!(Document::decode_project(&bytes).is_err(), "offset {offset}");
        }
        let mut bytes = original.clone();
        let end = bytes.len() - 4;
        bytes.insert(end, 0);
        checksum(&mut bytes);
        assert!(Document::decode_project(&bytes).is_err());
    }
}

#[cfg(test)]
mod streaming_tests {
    use super::*;
    #[test]
    fn full_dimension_sparse_project_streams_one_changed_tile_and_preserves_far_corner() {
        let mut d = Document::new_with_background(
            MAX_DIMENSION,
            MAX_DIMENSION,
            144.125,
            Color::rgba(255, 255, 255, 255),
        )
        .unwrap();
        let corner = Color::rgba(17, 92, 203, 63);
        Arc::make_mut(&mut d.state.layers[0].pixels)
            .set(MAX_DIMENSION - 1, MAX_DIMENSION - 1, corner)
            .unwrap();
        let mut bytes = Vec::new();
        d.write_project(&mut bytes).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 2);
        assert!(bytes.len() < 70_000);
        let loaded = Document::read_project(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(loaded.snapshot(), d.snapshot());
        assert_eq!(
            loaded.layers()[0]
                .pixels
                .get(MAX_DIMENSION - 1, MAX_DIMENSION - 1),
            corner
        );
        assert_eq!(loaded.layers()[0].pixels.tile_positions().count(), 1);
        assert_eq!(
            loaded.layers()[0].pixels.get(131_072, 131_072),
            Color::rgba(255, 255, 255, 255)
        );
    }
    #[test]
    fn legacy_dense_v1_import_preserves_hidden_rgb_and_upgrades_to_v2() {
        let mut bytes = MAGIC.to_vec();
        for n in [1, 2, 1, 96_000, 0, 1, 1] {
            bytes.extend_from_slice(&u32::to_le_bytes(n));
        }
        bytes.extend_from_slice(b"A");
        bytes.extend_from_slice(&[1, 255]);
        bytes.extend_from_slice(&[12, 34, 56, 0, 78, 90, 123, 127]);
        bytes.extend_from_slice(&crc32fast::hash(&bytes).to_le_bytes());
        let loaded = Document::read_project(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(loaded.layers()[0].pixels()[0], Color::rgba(12, 34, 56, 0));
        assert_eq!(
            loaded.layers()[0].pixels()[1],
            Color::rgba(78, 90, 123, 127)
        );
        assert_eq!(
            u32::from_le_bytes(loaded.encode_project().unwrap()[8..12].try_into().unwrap()),
            2
        );
    }
    #[test]
    fn streaming_reader_rejects_duplicate_tiles_even_when_checksum_is_valid() {
        let mut d = Document::new(256, 128).unwrap();
        let pixels = Arc::make_mut(&mut d.state.layers[0].pixels);
        pixels.set(0, 0, Color::rgba(255, 0, 0, 255)).unwrap();
        pixels.set(128, 0, Color::rgba(0, 0, 255, 255)).unwrap();
        let mut bytes = d.encode_project().unwrap();
        let first = 32 + 4 + "Background".len() + 2 + 4 + 4;
        let second = first + 8 + 128 * 128 * 4;
        let coordinates = bytes[first..first + 8].to_vec();
        bytes[second..second + 8].copy_from_slice(&coordinates);
        let end = bytes.len() - 4;
        let crc = crc32fast::hash(&bytes[..end]);
        bytes[end..].copy_from_slice(&crc.to_le_bytes());
        assert!(matches!(
            Document::read_project(std::io::Cursor::new(bytes)).err(),
            Some(ProjectError::InvalidData)
        ));
    }
}
