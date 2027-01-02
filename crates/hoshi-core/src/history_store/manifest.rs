//! State manifest encoding, validation and decoding for the undo pack.
mod codec;

use crate::{
    BlendMode, Color, Document, Error, Layer, LayerProperties, MAX_LAYERS, PixelStore, State,
    TILE_SIZE,
};
use crate::{floating::Floating, geometry::Affine, pixels::Tile, selection::Selection};
pub(super) use codec::{Bytes, Cursor};
use std::{collections::HashSet, sync::Arc};

const STATE_MAGIC: &[u8; 8] = b"HSTATE04";

/// Encodes a state with references to its tiles.
pub(super) fn manifest(state: &State) -> Result<Bytes, Error> {
    let profile = state
        .profile
        .as_deref()
        .map_or(&[][..], crate::ColorProfile::icc_bytes);
    let mut size = 34 + profile.len();
    for layer in &state.layers {
        size = size
            .checked_add(15)
            .and_then(|n| n.checked_add(layer.name.len()))
            .and_then(|n| n.checked_add(layer.pixels.tile_positions().count().checked_mul(16)?))
            .ok_or(Error::MemoryLimit)?;
    }
    size = selection_size(size, state.selection.as_deref())?;
    if let Some(floating) = &state.floating {
        size = size
            .checked_add(62)
            .and_then(|size| {
                size.checked_add(floating.source.tile_positions().count().checked_mul(16)?)
            })
            .ok_or(Error::MemoryLimit)?;
        size = selection_size(size, Some(&floating.origin))?;
    }
    let mut raw = Bytes::capacity(size)?;
    raw.data.extend_from_slice(STATE_MAGIC);
    for value in [
        state.width,
        state.height,
        state.resolution,
        u32::try_from(state.selected).map_err(|_| Error::MemoryLimit)?,
        u32::try_from(state.layers.len()).map_err(|_| Error::MemoryLimit)?,
    ] {
        raw.number(value)
    }
    raw.number(u32::try_from(profile.len()).map_err(|_| Error::MemoryLimit)?);
    raw.data.extend_from_slice(profile);
    for layer in &state.layers {
        raw.number(u32::try_from(layer.name.len()).map_err(|_| Error::MemoryLimit)?);
        raw.data.extend_from_slice(layer.name.as_bytes());
        raw.data.extend_from_slice(&[
            u8::from(layer.visible),
            layer.opacity,
            layer.blend_mode.code(),
        ]);
        raw.color(layer.pixels.background());
        raw.number(
            u32::try_from(layer.pixels.tile_positions().count()).map_err(|_| Error::MemoryLimit)?,
        );
        for (x, y, tile) in layer.pixels.shared_tiles() {
            raw.number(x);
            raw.number(y);
            raw.id(tile.id());
        }
    }
    write_selection(&mut raw, state.selection.as_deref())?;
    raw.data.push(u8::from(state.floating.is_some()));
    if let Some(floating) = &state.floating {
        raw.number(u32::try_from(floating.layer).map_err(|_| Error::MemoryLimit)?);
        raw.data.push(u8::from(floating.keep_original));
        for coefficient in floating.transform.coefficients() {
            raw.id(coefficient.to_bits());
        }
        write_selection(&mut raw, Some(&floating.origin))?;
        raw.color(floating.source.background());
        raw.number(
            u32::try_from(floating.source.tile_positions().count())
                .map_err(|_| Error::MemoryLimit)?,
        );
        for (x, y, tile) in floating.source.shared_tiles() {
            raw.number(x);
            raw.number(y);
            raw.id(tile.id());
        }
    }
    Ok(raw)
}

/// Adds the contour payload size, excluding the selection tag.
pub(super) fn selection_size(
    mut size: usize,
    selection: Option<&Selection>,
) -> Result<usize, Error> {
    if let Some(selection) = selection {
        size = size.checked_add(4).ok_or(Error::MemoryLimit)?;
        for contour in selection.contours() {
            size = size
                .checked_add(4)
                .and_then(|size| size.checked_add(contour.len().checked_mul(16)?))
                .ok_or(Error::MemoryLimit)?;
        }
    }
    Ok(size)
}

fn write_selection(raw: &mut Bytes, selection: Option<&Selection>) -> Result<(), Error> {
    raw.data.push(u8::from(selection.is_some()));
    if let Some(selection) = selection {
        raw.number(u32::try_from(selection.contours().count()).map_err(|_| Error::MemoryLimit)?);
        for contour in selection.contours() {
            raw.number(u32::try_from(contour.len()).map_err(|_| Error::MemoryLimit)?);
            for &(x, y) in contour {
                raw.id(x.to_bits());
                raw.id(y.to_bits());
            }
        }
    }
    Ok(())
}
fn preamble<'a>(raw: &'a [u8]) -> Result<(Cursor<'a>, u32, u32, u32, usize, usize), Error> {
    let mut c = Cursor {
        bytes: raw,
        position: 0,
    };
    if c.take(8)? != STATE_MAGIC {
        return Err(Error::HistoryCorrupt);
    }
    let (width, height, resolution, selected, count) = (
        c.number()?,
        c.number()?,
        c.number()?,
        usize::try_from(c.number()?).map_err(|_| Error::HistoryCorrupt)?,
        usize::try_from(c.number()?).map_err(|_| Error::HistoryCorrupt)?,
    );
    Document::validate_image_size(width, height).map_err(|_| Error::HistoryCorrupt)?;
    Document::validate_resolution(f64::from(resolution) / 1000.)
        .map_err(|_| Error::HistoryCorrupt)?;
    if count == 0 || count > MAX_LAYERS || selected >= count {
        return Err(Error::HistoryCorrupt);
    }
    Ok((c, width, height, resolution, selected, count))
}
fn layer_header(
    c: &mut Cursor<'_>,
    width: u32,
    height: u32,
) -> Result<(String, LayerProperties, Color, u32), Error> {
    let length = usize::try_from(c.number()?).map_err(|_| Error::HistoryCorrupt)?;
    let name = std::str::from_utf8(c.take(length)?).map_err(|_| Error::HistoryCorrupt)?;
    if !crate::project::valid_layer_name(name) {
        return Err(Error::HistoryCorrupt);
    }
    let &[visible @ 0..=1, opacity, code] = c.take(3)? else {
        return Err(Error::HistoryCorrupt);
    };
    let properties = LayerProperties {
        visible: visible == 1,
        opacity,
        blend_mode: BlendMode::from_code(code).ok_or(Error::HistoryCorrupt)?,
    };
    let background = c.color()?;
    let count = c.number()?;
    if u64::from(count)
        > u64::from(width.div_ceil(TILE_SIZE)) * u64::from(height.div_ceil(TILE_SIZE))
    {
        return Err(Error::HistoryCorrupt);
    }
    Ok((name.to_owned(), properties, background, count))
}
fn selection_count(c: &mut Cursor<'_>) -> Result<usize, Error> {
    match c.take(1)? {
        [0] => Ok(0),
        [1] => {
            let count = usize::try_from(c.number()?).map_err(|_| Error::HistoryCorrupt)?;
            if count == 0 || count > c.remaining() / (4 + 3 * 16) {
                return Err(Error::HistoryCorrupt);
            }
            Ok(count)
        }
        _ => Err(Error::HistoryCorrupt),
    }
}

fn scan_contour(
    c: &mut Cursor<'_>,
    mut visit: impl FnMut(usize, (f64, f64)) -> Result<(), Error>,
) -> Result<usize, Error> {
    let points = usize::try_from(c.number()?).map_err(|_| Error::HistoryCorrupt)?;
    if points < 3 || points > c.remaining() / 16 {
        return Err(Error::HistoryCorrupt);
    }
    for _ in 0..points {
        let x = f64::from_bits(c.id()?);
        let y = f64::from_bits(c.id()?);
        if !x.is_finite() || !y.is_finite() {
            return Err(Error::HistoryCorrupt);
        }
        visit(points, (x, y))?;
    }
    Ok(points)
}

fn read_selection(c: &mut Cursor<'_>, canvas: (u32, u32)) -> Result<Option<Arc<Selection>>, Error> {
    let count = selection_count(c)?;
    if count == 0 {
        return Ok(None);
    }
    // Validate every byte before reserving or reconstructing the geometry.
    let mut scan = Cursor {
        bytes: c.bytes,
        position: c.position,
    };
    let mut total = 0_usize;
    for _ in 0..count {
        let points = scan_contour(&mut scan, |_, _| Ok(()))?;
        total = total.checked_add(points).ok_or(Error::MemoryLimit)?;
    }
    let reservation = Selection::reserve_points(total)?;
    let mut contours = Vec::new();
    contours
        .try_reserve_exact(count)
        .map_err(|_| Error::MemoryLimit)?;
    for _ in 0..count {
        let mut contour = Vec::new();
        scan_contour(c, |points, point| {
            if contour.is_empty() {
                contour
                    .try_reserve_exact(points)
                    .map_err(|_| Error::MemoryLimit)?;
            }
            contour.push(point);
            Ok(())
        })?;
        contours.push(contour);
    }
    Ok(Some(Arc::new(Selection::from_history_contours(
        contours,
        canvas,
        reservation,
    )?)))
}

fn floating_header(
    c: &mut Cursor<'_>,
    layers: usize,
) -> Result<Option<(usize, bool, Affine)>, Error> {
    match c.take(1)? {
        [0] => return Ok(None),
        [1] => {}
        _ => return Err(Error::HistoryCorrupt),
    }
    let layer = usize::try_from(c.number()?).map_err(|_| Error::HistoryCorrupt)?;
    let copy = match c.take(1)? {
        [0] => false,
        [1] => true,
        _ => return Err(Error::HistoryCorrupt),
    };
    let mut coefficients = [0.; 6];
    for coefficient in &mut coefficients {
        *coefficient = f64::from_bits(c.id()?);
    }
    let transform = Affine::from_coefficients(coefficients);
    if layer >= layers || Floating::placement_inverse(&transform).is_err() {
        return Err(Error::HistoryCorrupt);
    }
    Ok(Some((layer, copy, transform)))
}

fn read_floating(
    c: &mut Cursor<'_>,
    canvas: (u32, u32),
    layers: usize,
    mut tile: impl FnMut(u64) -> Result<Arc<Tile>, Error>,
) -> Result<Option<Arc<Floating>>, Error> {
    let Some((layer, copy, transform)) = floating_header(c, layers)? else {
        return Ok(None);
    };
    let origin = read_selection(c, canvas)?.ok_or(Error::HistoryCorrupt)?;
    let mut source = PixelStore::new(canvas.0, canvas.1, c.color()?);
    let count = c.number()?;
    for _ in 0..count {
        let (x, y, id) = (c.number()?, c.number()?, c.id()?);
        source.insert_shared_tile(x, y, tile(id)?)?;
    }
    let floating = Floating::restore(layer, source, origin, transform, copy).map_err(|error| {
        if error == Error::MemoryLimit {
            error
        } else {
            Error::HistoryCorrupt
        }
    })?;
    Ok(Some(Arc::new(floating)))
}

/// Decodes a state using the supplied tile lookup.
pub(super) fn parse_manifest(
    raw: &[u8],
    mut tile: impl FnMut(u64) -> Result<Arc<Tile>, Error>,
) -> Result<State, Error> {
    let (mut c, width, height, resolution, selected, count) = preamble(raw)?;
    let profile = c.profile()?.map(Arc::new);
    let mut layers = Vec::new();
    layers
        .try_reserve_exact(count)
        .map_err(|_| Error::MemoryLimit)?;
    for _ in 0..count {
        let (name, properties, background, count) = layer_header(&mut c, width, height)?;
        let mut pixels = PixelStore::new(width, height, background);
        for _ in 0..count {
            let (x, y, id) = (c.number()?, c.number()?, c.id()?);
            pixels.insert_shared_tile(x, y, tile(id)?)?;
        }
        layers.push(Layer {
            name,
            visible: properties.visible,
            opacity: properties.opacity,
            blend_mode: properties.blend_mode,
            pixels: Arc::new(pixels),
        });
    }
    let selection = read_selection(&mut c, (width, height))?;
    let floating = read_floating(&mut c, (width, height), count, tile)?;
    c.end()?;
    Ok(State {
        profile,
        width,
        height,
        resolution,
        layers,
        selected,
        selection,
        floating,
    })
}
/// Collects tile references while validating the manifest structure.
pub(super) fn manifest_ids(raw: &[u8]) -> Result<Vec<u64>, Error> {
    let (mut c, width, height, _, _, count) = preamble(raw)?;
    c.profile()?;
    let mut ids = Vec::new();
    for _ in 0..count {
        let (_, _, _, count) = layer_header(&mut c, width, height)?;
        scan_tile_ids(&mut c, (width, height), count, &mut ids)?;
    }
    for _ in 0..selection_count(&mut c)? {
        scan_contour(&mut c, |_, _| Ok(()))?;
    }
    if floating_header(&mut c, count)?.is_some() {
        let contours = selection_count(&mut c)?;
        if contours == 0 {
            return Err(Error::HistoryCorrupt);
        }
        for _ in 0..contours {
            scan_contour(&mut c, |_, _| Ok(()))?;
        }
        c.color()?;
        let count = c.number()?;
        scan_tile_ids(&mut c, (width, height), count, &mut ids)?;
    }
    c.end()?;
    Ok(ids)
}

fn scan_tile_ids(
    c: &mut Cursor<'_>,
    (width, height): (u32, u32),
    count: u32,
    ids: &mut Vec<u64>,
) -> Result<(), Error> {
    let mut seen = HashSet::new();
    for _ in 0..count {
        let (x, y, id) = (c.number()?, c.number()?, c.id()?);
        if x >= width.div_ceil(TILE_SIZE) || y >= height.div_ceil(TILE_SIZE) || id == 0 {
            return Err(Error::HistoryCorrupt);
        }
        seen.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
        if !seen.insert((x, y)) {
            return Err(Error::HistoryCorrupt);
        }
        ids.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
        ids.push(id);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    impl crate::history_store::ScratchFile for std::io::Cursor<Box<[u8]>> {
        fn truncate(&mut self, _len: u64) -> std::io::Result<()> {
            Ok(())
        }

        fn sync(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn failed_layer_properties_checkpoint_preserves_floating_pixels_and_redo() {
        use std::io::{Read, Seek};

        let mut doc = Document::new(2, 1).unwrap();
        doc.move_pixels(0., 0., true).unwrap();
        let start = doc.history_storage_bytes();
        assert!(doc.finish_pixels().unwrap());
        let finish_bytes = doc.history_storage_bytes() - start;
        let finished = doc.snapshot();
        assert!(doc.undo().unwrap());
        assert!(doc.has_floating());
        let before = doc.snapshot();
        let steps = doc.history_steps();

        // Leave room for exactly the same finish record, then fail the property write.
        let store = doc.history.store_mut().unwrap();
        let mut pack = Vec::new();
        store.file.rewind().unwrap();
        store.file.read_to_end(&mut pack).unwrap();
        pack.resize((store.bytes() + finish_bytes) as usize, 0);
        store.file = Box::new(std::io::Cursor::new(pack.into_boxed_slice()));
        // Prevent branch compaction from replacing the fixed-size pack.
        store.directory = Some(tempfile::tempdir().unwrap().path().join("missing"));

        let properties = LayerProperties {
            blend_mode: BlendMode::Multiply,
            ..doc.layers()[0].properties()
        };
        assert_eq!(
            doc.apply_layer_properties(0, properties),
            Err(Error::HistoryIo)
        );
        assert!(doc.has_floating());
        assert!(before.same_storage_as(&doc));
        assert_eq!(doc.history_steps(), steps);
        assert!(doc.redo().unwrap());
        assert_eq!(doc.snapshot(), finished);
    }

    #[test]
    fn unknown_layer_blend_codes_corrupt_the_manifest() {
        let doc = Document::new(1, 1).unwrap();
        let mut raw = manifest(&doc.state).unwrap();
        let (mut cursor, ..) = preamble(&raw.data).unwrap();
        cursor.profile().unwrap();
        let name_len = usize::try_from(cursor.number().unwrap()).unwrap();
        let blend_offset = cursor.position + name_len + 2;
        assert_eq!(raw.data[blend_offset], BlendMode::Normal.code());
        for code in [14, 255] {
            raw.data[blend_offset] = code;
            assert_eq!(manifest_ids(&raw.data), Err(Error::HistoryCorrupt));
            assert_eq!(
                parse_manifest(&raw.data, |_| panic!()),
                Err(Error::HistoryCorrupt)
            );
        }
    }

    #[test]
    fn undo_reserves_selection_before_rebuilding_contours() {
        use crate::{
            SelectionArea, SelectionMode, configure_memory_budget, geometry::Point, memory_usage,
        };

        // The budget is process-wide, so isolate it from concurrent tests.
        const CHILD: &str = "HOSHI_UNDO_SELECTION_BUDGET_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "history_store::manifest::tests::undo_reserves_selection_before_rebuilding_contours",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "{stdout}\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        let mut doc = Document::new(4096, 16).unwrap();
        let mut points: Vec<_> = (1..4095)
            .map(|x| Point::new(f64::from(x), f64::from(1 + x % 2)))
            .collect();
        points.extend([Point::new(4094., 8.), Point::new(1., 8.)]);
        doc.select(SelectionArea::Lasso(&points), SelectionMode::Replace)
            .unwrap();
        doc.invert_selection().unwrap();
        let expected = doc.selection_contours();
        assert_eq!(expected.len(), 2);
        let point_bytes = expected.iter().map(Vec::len).sum::<usize>() * 16;
        let raw = manifest(&doc.state).unwrap();
        doc.deselect_all().unwrap();
        let before = doc.state.clone();
        let steps = doc.history_steps();

        // Leave room for decompression but one byte too little for the points.
        assert!(lz4_flex::block::compress(&raw.data).len() < point_bytes);
        let limit = memory_usage() + u64::try_from(point_bytes - 1).unwrap();
        configure_memory_budget(limit).unwrap();
        let (mut cursor, w, h, ..) = preamble(&raw.data).unwrap();
        assert!(cursor.profile().unwrap().is_none());
        layer_header(&mut cursor, w, h).unwrap();
        let start = cursor.position;
        assert_eq!(read_selection(&mut cursor, (w, h)), Err(Error::MemoryLimit));
        // Only the tag and contour count were consumed outside the validation pass.
        assert_eq!(cursor.position, start + 5);
        drop(raw);

        let baseline = memory_usage();
        assert_eq!(doc.undo(), Err(Error::MemoryLimit));
        assert_eq!(memory_usage(), baseline);
        assert_eq!(doc.state, before);
        assert_eq!(doc.history_steps(), steps);
        configure_memory_budget(limit + 1).unwrap();
        assert_eq!(doc.undo(), Ok(true));
        assert_eq!(doc.selection_contours(), expected);
        assert_eq!(
            memory_usage(),
            baseline + u64::try_from(point_bytes).unwrap()
        );
    }

    #[test]
    fn selection_counts_require_space_for_every_triangle_before_visiting_points() {
        // Two minimum contours need 104 bytes after the five-byte prefix.
        let mut bytes = vec![1, 2, 0, 0, 0];
        bytes.resize(109, 0);
        let mut c = Cursor {
            bytes: &bytes,
            position: 0,
        };
        assert_eq!(selection_count(&mut c), Ok(2));
        assert_eq!(c.remaining(), 104);
        bytes.pop();
        let mut c = Cursor {
            bytes: &bytes,
            position: 0,
        };
        assert_eq!(selection_count(&mut c), Err(Error::HistoryCorrupt));
        bytes[..4].copy_from_slice(&7u32.to_le_bytes());
        let mut c = Cursor {
            bytes: &bytes,
            position: 0,
        };
        let mut visits = 0;
        assert_eq!(
            scan_contour(&mut c, |_, _| {
                visits += 1;
                Ok(())
            }),
            Err(Error::HistoryCorrupt)
        );
        assert_eq!(visits, 0);
    }
}
