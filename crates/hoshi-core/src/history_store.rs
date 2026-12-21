//! Session-only, transactional undo pack. Tiles are compressed once and shared
//! by manifests; only weak references to their optional RAM copies are retained.
use crate::{
    Color, Document, Error, Layer, MAX_LAYERS, MemoryReservation, PixelStore, State, TILE_SIZE,
};
use crate::{floating::Floating, geometry::Affine, pixels::Tile, selection::Selection};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};
const PACK_MAGIC: &[u8; 16] = b"HOSHIUNDO-PACK01";
const STATE_MAGIC: &[u8; 8] = b"HSTATE04";
const TILE_MAGIC: &[u8; 8] = b"HTILE001";
const HEADER: usize = 20;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct StateRecord {
    offset: u64,
    bytes: u64,
    raw_bytes: u64,
}
struct Blob {
    record: StateRecord,
    cached: Weak<Tile>,
}
trait ScratchFile: Read + Write + Seek + Send {
    fn truncate(&mut self, len: u64) -> std::io::Result<()>;
    fn sync(&mut self) -> std::io::Result<()>;
}
impl ScratchFile for File {
    fn truncate(&mut self, len: u64) -> std::io::Result<()> {
        self.set_len(len)
    }
    fn sync(&mut self) -> std::io::Result<()> {
        self.sync_data()
    }
}
struct Bytes {
    data: Vec<u8>,
    _memory: MemoryReservation,
}
impl Bytes {
    fn capacity(bytes: usize) -> Result<Self, Error> {
        let memory = MemoryReservation::new(bytes as u64)?;
        let mut data = Vec::new();
        data.try_reserve_exact(bytes)
            .map_err(|_| Error::MemoryLimit)?;
        Ok(Self {
            data,
            _memory: memory,
        })
    }
    fn zeroed(bytes: usize) -> Result<Self, Error> {
        let mut result = Self::capacity(bytes)?;
        result.data.resize(bytes, 0);
        Ok(result)
    }
    fn number(&mut self, n: u32) {
        self.data.extend_from_slice(&n.to_le_bytes())
    }
    fn id(&mut self, n: u64) {
        self.data.extend_from_slice(&n.to_le_bytes())
    }
    fn color(&mut self, c: Color) {
        self.data.extend_from_slice(&[c.r, c.g, c.b, c.a])
    }
}
struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
}
impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let end = self
            .position
            .checked_add(len)
            .ok_or(Error::HistoryCorrupt)?;
        let result = self
            .bytes
            .get(self.position..end)
            .ok_or(Error::HistoryCorrupt)?;
        self.position = end;
        Ok(result)
    }
    fn number(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| Error::HistoryCorrupt)?,
        ))
    }
    fn id(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| Error::HistoryCorrupt)?,
        ))
    }
    fn color(&mut self) -> Result<Color, Error> {
        let c = self.take(4)?;
        Ok(Color::rgba(c[0], c[1], c[2], c[3]))
    }
    fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }
    fn end(&self) -> Result<(), Error> {
        if self.position == self.bytes.len() {
            Ok(())
        } else {
            Err(Error::HistoryCorrupt)
        }
    }
}
pub(crate) struct HistoryStore {
    file: Box<dyn ScratchFile>,
    end: u64,
    blobs: HashMap<u64, Blob>,
    directory: Option<PathBuf>,
}
impl HistoryStore {
    pub(crate) fn new(directory: Option<&Path>) -> Result<Self, Error> {
        let file = match directory {
            Some(path) => tempfile::tempfile_in(path),
            None => tempfile::tempfile(),
        }
        .map_err(|_| Error::HistoryIo)?;
        Self::with_file(Box::new(file), directory.map(Path::to_path_buf))
    }
    fn with_file(
        mut file: Box<dyn ScratchFile>,
        directory: Option<PathBuf>,
    ) -> Result<Self, Error> {
        file.write_all(PACK_MAGIC).map_err(|_| Error::HistoryIo)?;
        file.sync().map_err(|_| Error::HistoryIo)?;
        Ok(Self {
            file,
            end: PACK_MAGIC.len() as u64,
            blobs: HashMap::new(),
            directory,
        })
    }
    pub(crate) fn bytes(&self) -> u64 {
        self.end
    }
    pub(crate) fn archive_many(&mut self, states: &[&State]) -> Result<Vec<StateRecord>, Error> {
        let start = self.end;
        let mut staged = HashMap::<u64, Blob>::new();
        let mut refreshed = Vec::new();
        let mut records = Vec::new();
        records
            .try_reserve_exact(states.len())
            .map_err(|_| Error::MemoryLimit)?;
        let result = (|| {
            for state in states {
                let stores = state
                    .layers
                    .iter()
                    .map(|layer| &layer.pixels)
                    .chain(state.floating.iter().map(|floating| &floating.source));
                for pixels in stores {
                    for (_, _, tile) in pixels.shared_tiles() {
                        let id = tile.id();
                        if self.blobs.contains_key(&id) {
                            refreshed.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
                            refreshed.push((id, Arc::downgrade(tile)));
                            continue;
                        }
                        if staged.contains_key(&id) {
                            continue;
                        }
                        staged.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
                        let mut raw = Bytes::capacity(24 + tile.colors().len() * 4)?;
                        raw.data.extend_from_slice(TILE_MAGIC);
                        raw.id(id);
                        raw.number(tile.width());
                        raw.number(tile.height());
                        for &color in tile.colors() {
                            raw.color(color)
                        }
                        let record = self.append(&raw.data)?;
                        staged.insert(
                            id,
                            Blob {
                                record,
                                cached: Arc::downgrade(tile),
                            },
                        );
                    }
                }
                let raw = manifest(state)?;
                records.push(self.append(&raw.data)?);
            }
            self.blobs
                .try_reserve(staged.len())
                .map_err(|_| Error::MemoryLimit)?;
            // A previous rollback may have been unable to trim its failed tail.
            // A successful transaction must reclaim it before publishing the end.
            self.file.truncate(self.end).map_err(|_| Error::HistoryIo)?;
            self.file.sync().map_err(|_| Error::HistoryIo)?;
            Ok(())
        })();
        if let Err(error) = result {
            // Only bytes beyond the last committed pack end were touched. If the
            // filesystem also refuses truncation, that unreferenced tail is never read.
            self.end = start;
            let _ = self.file.truncate(start);
            let _ = self.file.seek(SeekFrom::Start(start));
            return Err(error);
        }
        self.blobs.extend(staged);
        for (id, cached) in refreshed {
            if let Some(blob) = self.blobs.get_mut(&id) {
                blob.cached = cached
            }
        }
        Ok(records)
    }
    fn append(&mut self, raw: &[u8]) -> Result<StateRecord, Error> {
        let maximum = lz4_flex::block::get_maximum_output_size(raw.len());
        let mut packed = Bytes::zeroed(maximum)?;
        let count = lz4_flex::block::compress_into(raw, &mut packed.data)
            .map_err(|_| Error::HistoryCorrupt)?;
        let record = StateRecord {
            offset: self.end,
            bytes: HEADER as u64 + count as u64,
            raw_bytes: raw.len() as u64,
        };
        self.file
            .seek(SeekFrom::Start(self.end))
            .map_err(|_| Error::HistoryIo)?;
        self.file
            .write_all(&(raw.len() as u64).to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        self.file
            .write_all(&(count as u64).to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        self.file
            .write_all(&crc32fast::hash(&packed.data[..count]).to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        self.file
            .write_all(&packed.data[..count])
            .map_err(|_| Error::HistoryIo)?;
        self.end = self
            .end
            .checked_add(record.bytes)
            .ok_or(Error::MemoryLimit)?;
        Ok(record)
    }
    fn header(&mut self, record: StateRecord) -> Result<(usize, usize, u32), Error> {
        if record.offset < PACK_MAGIC.len() as u64
            || record.bytes < HEADER as u64
            || record
                .offset
                .checked_add(record.bytes)
                .is_none_or(|end| end > self.end)
        {
            return Err(Error::HistoryCorrupt);
        }
        self.file
            .seek(SeekFrom::Start(record.offset))
            .map_err(|_| Error::HistoryIo)?;
        let mut header = [0; HEADER];
        self.file
            .read_exact(&mut header)
            .map_err(|_| Error::HistoryIo)?;
        let raw = u64::from_le_bytes(header[..8].try_into().map_err(|_| Error::HistoryCorrupt)?);
        let packed = u64::from_le_bytes(
            header[8..16]
                .try_into()
                .map_err(|_| Error::HistoryCorrupt)?,
        );
        if raw != record.raw_bytes || packed.checked_add(HEADER as u64) != Some(record.bytes) {
            return Err(Error::HistoryCorrupt);
        }
        Ok((
            usize::try_from(raw).map_err(|_| Error::MemoryLimit)?,
            usize::try_from(packed).map_err(|_| Error::MemoryLimit)?,
            u32::from_le_bytes(header[16..].try_into().map_err(|_| Error::HistoryCorrupt)?),
        ))
    }
    fn read(&mut self, record: StateRecord) -> Result<Bytes, Error> {
        let (raw_len, packed_len, crc) = self.header(record)?;
        let mut packed = Bytes::zeroed(packed_len)?;
        self.file
            .read_exact(&mut packed.data)
            .map_err(|_| Error::HistoryIo)?;
        if crc32fast::hash(&packed.data) != crc {
            return Err(Error::HistoryCorrupt);
        }
        let mut raw = Bytes::zeroed(raw_len)?;
        let count = lz4_flex::block::decompress_into(&packed.data, &mut raw.data)
            .map_err(|_| Error::HistoryCorrupt)?;
        if count != raw_len {
            return Err(Error::HistoryCorrupt);
        }
        Ok(raw)
    }
    fn tile(&mut self, id: u64) -> Result<Arc<Tile>, Error> {
        let blob = self.blobs.get(&id).ok_or(Error::HistoryCorrupt)?;
        if let Some(tile) = blob.cached.upgrade() {
            return Ok(tile);
        }
        let raw = self.read(blob.record)?;
        let mut cursor = Cursor {
            bytes: &raw.data,
            position: 0,
        };
        if cursor.take(8)? != TILE_MAGIC || cursor.id()? != id {
            return Err(Error::HistoryCorrupt);
        }
        let (width, height) = (cursor.number()?, cursor.number()?);
        let remaining = cursor.bytes.len() - cursor.position;
        let tile = Arc::new(Tile::from_archived(
            id,
            width,
            height,
            cursor.take(remaining)?,
        )?);
        cursor.end()?;
        self.blobs.get_mut(&id).ok_or(Error::HistoryCorrupt)?.cached = Arc::downgrade(&tile);
        Ok(tile)
    }
    pub(crate) fn restore(&mut self, record: StateRecord) -> Result<State, Error> {
        let raw = self.read(record)?;
        parse_manifest(&raw.data, |id| self.tile(id))
    }
    /// Reclaim discarded redo states without mutating the live pack until a
    /// replacement file and every remapped reference have been written and synced.
    pub(crate) fn compact(&mut self, records: &mut [StateRecord]) -> Result<(), Error> {
        let mut replacement = Self::new(self.directory.as_deref())?;
        let mut remapped = Vec::new();
        remapped
            .try_reserve_exact(records.len())
            .map_err(|_| Error::MemoryLimit)?;
        let mut manifests = HashMap::new();
        for &record in records.iter() {
            if let Some(&mapped) = manifests.get(&record) {
                remapped.push(mapped);
                continue;
            }
            let raw = self.read(record)?;
            let ids = manifest_ids(&raw.data)?;
            for id in ids {
                if replacement.blobs.contains_key(&id) {
                    continue;
                }
                replacement
                    .blobs
                    .try_reserve(1)
                    .map_err(|_| Error::MemoryLimit)?;
                let old = self.blobs.get(&id).ok_or(Error::HistoryCorrupt)?;
                let old_record = old.record;
                let cached = old.cached.clone();
                let copied = self.copy_record(old_record, &mut replacement)?;
                replacement.blobs.insert(
                    id,
                    Blob {
                        record: copied,
                        cached,
                    },
                );
            }
            let mapped = self.copy_record(record, &mut replacement)?;
            manifests.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
            manifests.insert(record, mapped);
            remapped.push(mapped);
        }
        replacement.file.sync().map_err(|_| Error::HistoryIo)?;
        records.copy_from_slice(&remapped);
        std::mem::swap(self, &mut replacement);
        Ok(())
    }
    fn copy_record(
        &mut self,
        record: StateRecord,
        destination: &mut Self,
    ) -> Result<StateRecord, Error> {
        let (raw_len, packed_len, expected_crc) = self.header(record)?;
        let mut buffer = Bytes::zeroed(packed_len.min(64 * 1024))?;
        let copied = StateRecord {
            offset: destination.end,
            bytes: record.bytes,
            raw_bytes: record.raw_bytes,
        };
        destination
            .file
            .seek(SeekFrom::Start(destination.end))
            .map_err(|_| Error::HistoryIo)?;
        destination
            .file
            .write_all(&(raw_len as u64).to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        destination
            .file
            .write_all(&(packed_len as u64).to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        destination
            .file
            .write_all(&expected_crc.to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        let mut crc = crc32fast::Hasher::new();
        let mut remaining = packed_len;
        while remaining > 0 {
            let count = remaining.min(buffer.data.len());
            self.file
                .read_exact(&mut buffer.data[..count])
                .map_err(|_| Error::HistoryIo)?;
            crc.update(&buffer.data[..count]);
            destination
                .file
                .write_all(&buffer.data[..count])
                .map_err(|_| Error::HistoryIo)?;
            remaining -= count
        }
        if crc.finalize() != expected_crc {
            return Err(Error::HistoryCorrupt);
        }
        destination.end = destination
            .end
            .checked_add(record.bytes)
            .ok_or(Error::MemoryLimit)?;
        Ok(copied)
    }
}
fn manifest(state: &State) -> Result<Bytes, Error> {
    let mut size = 30usize;
    for layer in &state.layers {
        size = size
            .checked_add(14)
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
    for layer in &state.layers {
        raw.number(u32::try_from(layer.name.len()).map_err(|_| Error::MemoryLimit)?);
        raw.data.extend_from_slice(layer.name.as_bytes());
        raw.data
            .extend_from_slice(&[u8::from(layer.visible), layer.opacity]);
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

fn selection_size(mut size: usize, selection: Option<&Selection>) -> Result<usize, Error> {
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
        c.number()? as usize,
        c.number()? as usize,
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
) -> Result<(String, bool, u8, Color, u32), Error> {
    let length = c.number()? as usize;
    let name = std::str::from_utf8(c.take(length)?).map_err(|_| Error::HistoryCorrupt)?;
    if !crate::project::valid_layer_name(name) {
        return Err(Error::HistoryCorrupt);
    }
    let props = c.take(2)?;
    if props[0] > 1 {
        return Err(Error::HistoryCorrupt);
    }
    let (visible, opacity) = (props[0] == 1, props[1]);
    let background = c.color()?;
    let count = c.number()?;
    if u64::from(count)
        > u64::from(width.div_ceil(TILE_SIZE)) * u64::from(height.div_ceil(TILE_SIZE))
    {
        return Err(Error::HistoryCorrupt);
    }
    Ok((name.to_owned(), visible, opacity, background, count))
}
fn selection_count(c: &mut Cursor<'_>) -> Result<usize, Error> {
    match c.take(1)? {
        [0] => Ok(0),
        [1] => {
            let count = c.number()? as usize;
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
) -> Result<(), Error> {
    let points = c.number()? as usize;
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
    Ok(())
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
    for _ in 0..count {
        scan_contour(&mut scan, |_, _| Ok(()))?;
    }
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
        contours, canvas,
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
    let layer = c.number()? as usize;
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

fn parse_manifest(
    raw: &[u8],
    mut tile: impl FnMut(u64) -> Result<Arc<Tile>, Error>,
) -> Result<State, Error> {
    let (mut c, width, height, resolution, selected, count) = preamble(raw)?;
    let mut layers = Vec::new();
    layers
        .try_reserve_exact(count)
        .map_err(|_| Error::MemoryLimit)?;
    for _ in 0..count {
        let (name, visible, opacity, background, count) = layer_header(&mut c, width, height)?;
        let mut pixels = PixelStore::new(width, height, background);
        for _ in 0..count {
            let (x, y, id) = (c.number()?, c.number()?, c.id()?);
            pixels.insert_shared_tile(x, y, tile(id)?)?;
        }
        layers.push(Layer {
            name,
            visible,
            opacity,
            pixels: Arc::new(pixels),
        });
    }
    let selection = read_selection(&mut c, (width, height))?;
    let floating = read_floating(&mut c, (width, height), count, tile)?;
    c.end()?;
    Ok(State {
        width,
        height,
        resolution,
        layers,
        selected,
        selection,
        floating,
    })
}
fn manifest_ids(raw: &[u8]) -> Result<Vec<u64>, Error> {
    let (mut c, width, height, _, _, count) = preamble(raw)?;
    let mut ids = Vec::new();
    for _ in 0..count {
        let (_, _, _, _, count) = layer_header(&mut c, width, height)?;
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
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
    #[test]
    fn record_bounds_and_both_encoded_lengths_are_checked() {
        let state = fixture();
        let mut store = HistoryStore::new(None).unwrap();
        let good = store.archive_many(&[&state]).unwrap()[0];
        for bad in [
            StateRecord {
                offset: PACK_MAGIC.len() as u64 - 1,
                ..good
            },
            StateRecord {
                bytes: HEADER as u64 - 1,
                ..good
            },
            StateRecord {
                bytes: good.bytes + 1,
                ..good
            },
            StateRecord {
                offset: u64::MAX,
                ..good
            },
        ] {
            assert_eq!(store.header(bad), Err(Error::HistoryCorrupt));
            assert_eq!(store.restore(good).unwrap(), state);
        }
        // The first two little-endian words hold raw and compressed lengths.
        for offset in [0, 8] {
            let bad = store.archive_many(&[&state]).unwrap()[0];
            store
                .file
                .seek(SeekFrom::Start(bad.offset + offset))
                .unwrap();
            store.file.write_all(&0u64.to_le_bytes()).unwrap();
            assert_eq!(store.header(bad), Err(Error::HistoryCorrupt));
            assert_eq!(store.restore(bad).err(), Some(Error::HistoryCorrupt));
            assert_eq!(store.restore(good).unwrap(), state);
        }
    }

    #[test]
    fn floating_selection_round_trip_and_corrupt_manifests() {
        use crate::{SelectionArea, SelectionMode, geometry::Affine};
        let mut d = Document::new(8, 8).unwrap();
        d.add_layer("Ink").unwrap();
        d.select_layer(1).unwrap();
        Arc::make_mut(&mut d.state.layers[1].pixels)
            .set(1, 1, Color::rgba(12, 34, 56, 78))
            .unwrap();
        d.select(
            SelectionArea::Rectangle {
                x: 1.,
                y: 1.,
                width: 3.,
                height: 4.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        d.transform_pixels(Affine::translate(2., 1.), true).unwrap();
        let state = &d.state;
        let mut store = HistoryStore::new(None).unwrap();
        let good = store.archive_many(&[state]).unwrap()[0];
        // Round trip must preserve the input geometry, placement and both pixel stores.
        assert_eq!(&store.restore(good).unwrap(), state);
        let raw = store.read(good).unwrap().data;
        // Rectangle: contour count, point count, four pairs of f64.
        let size = 4 + 4 + 4 * 16;
        assert_eq!(selection_size(7, state.selection.as_deref()), Ok(7 + size));
        // Floating tail: flag, layer, copy, six coefficients, tagged origin,
        // background, tile count and one (x,y,id) record.
        let floating = raw.len() - (1 + 4 + 1 + 48 + 1 + size + 4 + 4 + 16);
        let selection = floating - 1 - size;
        assert_eq!(raw[selection], 1);
        assert_eq!(raw[floating], 1);
        let mut trailing = raw.clone();
        trailing.push(0);
        reject_manifest(&mut store, good, state, &trailing);
        for (offset, bytes) in [
            (0, &[0][..]),
            (7, b"5"),
            (selection + 1, &0u32.to_le_bytes()),
            (selection + 1, &u32::MAX.to_le_bytes()),
            (selection + 5, &2u32.to_le_bytes()),
            (selection + 9, &f64::NAN.to_le_bytes()),
            (selection + 17, &f64::INFINITY.to_le_bytes()),
            (floating, &[2]),
            (floating + 1, &2u32.to_le_bytes()),
            (floating + 5, &[2]),
            (floating + 6, &[0; 48]),
            (floating + 54, &[0]),
            (raw.len() - 16, &1u32.to_le_bytes()),
            (raw.len() - 12, &1u32.to_le_bytes()),
            (raw.len() - 8, &0u64.to_le_bytes()),
        ] {
            let mut bad = raw.clone();
            bad[offset..offset + bytes.len()].copy_from_slice(bytes);
            reject_manifest(&mut store, good, state, &bad);
        }
    }

    fn reject_manifest(store: &mut HistoryStore, good: StateRecord, state: &State, raw: &[u8]) {
        // Repack with a valid checksum so both decoders reach structural validation.
        let bad = store.append(raw).unwrap();
        assert_eq!(store.restore(bad).err(), Some(Error::HistoryCorrupt));
        assert_eq!(manifest_ids(raw), Err(Error::HistoryCorrupt));
        assert_eq!(&store.restore(good).unwrap(), state);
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
    #[derive(Default)]
    struct Faults {
        write_remaining: AtomicI64,
        sync: AtomicBool,
        read: AtomicBool,
        truncate: AtomicBool,
    }
    struct FaultFile {
        inner: Box<dyn ScratchFile>,
        faults: Arc<Faults>,
    }
    impl Read for FaultFile {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.faults.read.load(Ordering::Relaxed) {
                Err(std::io::Error::other("injected read failure"))
            } else {
                self.inner.read(buf)
            }
        }
    }
    impl Write for FaultFile {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let remaining = self.faults.write_remaining.load(Ordering::Relaxed);
            if remaining == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::StorageFull,
                    "injected disk full",
                ));
            }
            let count = if remaining < 0 {
                buf.len()
            } else {
                buf.len().min(remaining as usize)
            };
            let written = self.inner.write(&buf[..count])?;
            if remaining >= 0 {
                self.faults
                    .write_remaining
                    .fetch_sub(written as i64, Ordering::Relaxed);
            }
            Ok(written)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.inner.flush()
        }
    }
    impl Seek for FaultFile {
        fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(p)
        }
    }
    impl ScratchFile for FaultFile {
        fn truncate(&mut self, len: u64) -> std::io::Result<()> {
            if self.faults.truncate.load(Ordering::Relaxed) {
                Err(std::io::Error::other("injected truncate failure"))
            } else {
                self.inner.truncate(len)
            }
        }
        fn sync(&mut self) -> std::io::Result<()> {
            if self.faults.sync.load(Ordering::Relaxed) {
                Err(std::io::Error::other("injected sync failure"))
            } else {
                self.inner.sync()
            }
        }
    }
    fn fixture() -> State {
        let mut state = Document::new(129, 131).unwrap().state;
        let mut pixels = PixelStore::new(129, 131, Color::rgba(5, 7, 11, 0));
        pixels.set(0, 0, Color::rgba(127, 64, 239, 128)).unwrap();
        pixels
            .set(128, 130, Color::rgba(90, 120, 150, 255))
            .unwrap();
        state.layers[0].pixels = Arc::new(pixels);
        state
    }
    fn change(state: &State, color: Color) -> State {
        let mut next = state.clone();
        let mut pixels = (*next.layers[0].pixels).clone();
        pixels.set(0, 0, color).unwrap();
        next.layers[0].pixels = Arc::new(pixels);
        next
    }
    fn faulty() -> (HistoryStore, Arc<Faults>) {
        let faults = Arc::new(Faults::default());
        faults.write_remaining.store(-1, Ordering::Relaxed);
        let file = FaultFile {
            inner: Box::new(tempfile::tempfile().unwrap()),
            faults: faults.clone(),
        };
        (
            HistoryStore::with_file(Box::new(file), None).unwrap(),
            faults,
        )
    }
    fn inject(store: &mut HistoryStore) -> Arc<Faults> {
        let faults = Arc::new(Faults::default());
        faults.write_remaining.store(-1, Ordering::Relaxed);
        let inner = std::mem::replace(&mut store.file, Box::new(tempfile::tempfile().unwrap()));
        store.file = Box::new(FaultFile {
            inner,
            faults: faults.clone(),
        });
        faults
    }
    #[test]
    fn document_checkpoint_and_navigation_failures_preserve_pixels_preview_and_redo() {
        let mut document = Document::new(4, 4).unwrap();
        document.rename_layer(0, "One").unwrap();
        document.rename_layer(0, "Two").unwrap();
        document.undo().unwrap();
        let faults = inject(document.history.store_mut().unwrap());
        let before = document.snapshot();
        let count = document.history_steps().len();
        let position = document.history_position();
        faults.write_remaining.store(0, Ordering::Relaxed);
        assert_eq!(
            document.rename_layer(0, "Must not commit"),
            Err(Error::HistoryIo)
        );
        assert_eq!(document.snapshot(), before);
        assert_eq!(document.history_steps().len(), count);
        assert_eq!(document.history_position(), position);
        assert_eq!(document.redo_len(), 1);
        let shape = crate::Shape {
            kind: crate::ShapeKind::Rectangle,
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            corner_radius: 0.0,
            rotation_degrees: 0,
            flip_horizontal: false,
            flip_vertical: false,
            rendering: crate::RenderOptions {
                antialias: false,
                ..Default::default()
            },
            style: crate::ShapeStyle::Fill(Color::rgba(255, 0, 0, 255)),
        };
        document.begin_shape(shape).unwrap();
        assert_eq!(document.commit_shape(), Err(Error::HistoryIo));
        assert_eq!(document.snapshot(), before);
        assert_eq!(document.active_shape(), Some(shape));
        assert_eq!(document.redo_len(), 1);
        document.cancel_shape();
        faults.write_remaining.store(-1, Ordering::Relaxed);
        document.redo().unwrap();
        assert_eq!(document.layers()[0].name(), "Two");
        let before = document.snapshot();
        let position = document.history_position();
        faults.read.store(true, Ordering::Relaxed);
        assert_eq!(document.go_to_history_step(0), Err(Error::HistoryIo));
        assert_eq!(document.snapshot(), before);
        assert_eq!(document.history_position(), position);
        faults.read.store(false, Ordering::Relaxed);
        document.go_to_history_step(0).unwrap();
        assert_eq!(document.layers()[0].name(), "Background");
    }
    #[test]
    fn selection_changes_do_not_make_undo_or_redo_write_to_a_full_disk() {
        let mut document = Document::new(4, 4).unwrap();
        document.add_layer("Top").unwrap();
        document.rename_layer(1, "Renamed").unwrap();
        document.select_layer(0).unwrap();
        let faults = inject(document.history.store_mut().unwrap());
        faults.write_remaining.store(0, Ordering::Relaxed);
        document.undo().unwrap();
        assert_eq!(document.layers()[1].name(), "Top");
        document.redo().unwrap();
        assert_eq!(document.layers()[1].name(), "Renamed");
        assert_eq!(document.selected_layer(), 0);
    }
    #[test]
    fn archived_tiles_are_deduplicated_compressed_and_released_from_ram() {
        let mut store = HistoryStore::new(None).unwrap();
        let first = fixture();
        let next = change(&first, Color::rgba(9, 8, 7, 255));
        let records = store.archive_many(&[&first, &next, &first]).unwrap();
        assert_eq!(
            store.blobs.len(),
            3,
            "the unchanged edge tile is stored once"
        );
        assert!(
            store.bytes() < 4096,
            "mostly uniform tiles should compress, not occupy three64KiBframes"
        );
        let restored = store.restore(records[0]).unwrap();
        assert_eq!(restored, first);
        assert!(Arc::ptr_eq(
            first.layers[0]
                .pixels
                .shared_tiles()
                .find(|(x, _, _)| *x == 0)
                .unwrap()
                .2,
            restored.layers[0]
                .pixels
                .shared_tiles()
                .find(|(x, _, _)| *x == 0)
                .unwrap()
                .2
        ));
        drop(restored);
        drop(first);
        drop(next);
        assert!(
            store
                .blobs
                .values()
                .all(|blob| blob.cached.strong_count() == 0),
            "history must not pin old tiles in RAM"
        );
        let restored = store.restore(records[1]).unwrap();
        assert_eq!(
            restored.layers[0].pixels.get(0, 0),
            Color::rgba(9, 8, 7, 255)
        );
        assert_eq!(
            restored.layers[0].pixels.get(128, 130),
            Color::rgba(90, 120, 150, 255)
        );
        assert_eq!(
            restored.layers[0].pixels.get(12, 12),
            Color::rgba(5, 7, 11, 0)
        );
    }
    #[test]
    fn failed_partial_writes_and_sync_leave_previous_records_readable() {
        let (mut store, faults) = faulty();
        let first = fixture();
        let record = store.archive_many(&[&first]).unwrap()[0];
        let before = store.bytes();
        let blobs = store.blobs.len();
        let next = change(&first, Color::rgba(1, 2, 3, 255));
        faults.write_remaining.store(27, Ordering::Relaxed);
        assert_eq!(store.archive_many(&[&next]).err(), Some(Error::HistoryIo));
        assert_eq!(store.bytes(), before);
        assert_eq!(store.blobs.len(), blobs);
        assert_eq!(store.restore(record).unwrap(), first);
        faults.write_remaining.store(-1, Ordering::Relaxed);
        faults.sync.store(true, Ordering::Relaxed);
        assert_eq!(store.archive_many(&[&next]).err(), Some(Error::HistoryIo));
        assert_eq!(store.bytes(), before);
        assert_eq!(store.blobs.len(), blobs);
        faults.sync.store(false, Ordering::Relaxed);
        let record = store.archive_many(&[&next]).unwrap()[0];
        assert_eq!(store.restore(record).unwrap(), next);
        faults.read.store(true, Ordering::Relaxed);
        assert_eq!(store.restore(record).err(), Some(Error::HistoryIo));
        faults.read.store(false, Ordering::Relaxed);
        assert_eq!(store.restore(record).unwrap(), next);
    }
    #[test]
    fn recovery_reclaims_a_tail_when_the_original_rollback_could_not_truncate() {
        let (mut store, faults) = faulty();
        let first = fixture();
        let record = store.archive_many(&[&first]).unwrap()[0];
        let before = store.bytes();
        let mut noisy = first.clone();
        let mut pixels = (*noisy.layers[0].pixels).clone();
        for y in 0..128 {
            for x in 0..128 {
                let i = y * 128 + x;
                pixels
                    .set(
                        x,
                        y,
                        Color::rgba(
                            (i.wrapping_mul(1973) >> 5) as u8,
                            (i.wrapping_mul(9277) >> 3) as u8,
                            (i.wrapping_mul(26699) >> 1) as u8,
                            (i >> 4) as u8,
                        ),
                    )
                    .unwrap();
            }
        }
        noisy.layers[0].pixels = Arc::new(pixels);
        faults.write_remaining.store(2048, Ordering::Relaxed);
        faults.truncate.store(true, Ordering::Relaxed);
        assert_eq!(store.archive_many(&[&noisy]).err(), Some(Error::HistoryIo));
        assert_eq!(store.bytes(), before);
        assert!(store.file.seek(SeekFrom::End(0)).unwrap() > before);
        assert_eq!(store.restore(record).unwrap(), first);
        faults.write_remaining.store(-1, Ordering::Relaxed);
        faults.truncate.store(false, Ordering::Relaxed);
        let mut recovered = first.clone();
        recovered.layers[0].name = "Recovered".into();
        let record = store.archive_many(&[&recovered]).unwrap()[0];
        assert_eq!(store.file.seek(SeekFrom::End(0)).unwrap(), store.bytes());
        assert_eq!(store.restore(record).unwrap(), recovered);
    }
    #[test]
    fn floating_history_preserves_all_affine_coefficient_bits() {
        use crate::geometry::Point;

        let mut document = Document::new(32, 32).unwrap();
        let pivot = Point::new(15.5, 14.25);
        let transform =
            Affine::scale_about(pivot, 1.5, 0.75).then(&Affine::rotate_about(pivot, 30.));
        document.transform_pixels(transform, true).unwrap();
        let mut store = HistoryStore::new(None).unwrap();
        let record = store.archive_many(&[&document.state]).unwrap()[0];
        assert_eq!(&store.read(record).unwrap().data[..8], b"HSTATE04");
        let restored = store.restore(record).unwrap().floating.unwrap();
        assert_eq!(
            restored.transform.coefficients().map(f64::to_bits),
            transform.coefficients().map(f64::to_bits)
        );
    }

    #[test]
    fn checksum_failures_do_not_rewrite_or_truncate_the_pack() {
        let mut store = HistoryStore::new(None).unwrap();
        let state = fixture();
        let record = store.archive_many(&[&state]).unwrap()[0];
        let bytes = store.bytes();
        store
            .file
            .seek(SeekFrom::Start(record.offset + HEADER as u64))
            .unwrap();
        let mut byte = [0];
        store.file.read_exact(&mut byte).unwrap();
        byte[0] ^= 0x80;
        store
            .file
            .seek(SeekFrom::Start(record.offset + HEADER as u64))
            .unwrap();
        store.file.write_all(&byte).unwrap();
        assert_eq!(store.restore(record).err(), Some(Error::HistoryCorrupt));
        assert_eq!(store.bytes(), bytes);
    }
    #[test]
    fn corrupted_selection_records_leave_the_pack_and_references_unchanged() {
        let mut store = HistoryStore::new(None).unwrap();
        let state = fixture();
        let first = store.archive_many(&[&state]).unwrap()[0];
        let raw = manifest(&state).unwrap();
        let prefix = &raw.data[..raw.data.len() - 1];
        let selection_record = |contours: u32, points: u32, coordinate: f64| {
            let mut bytes = vec![1];
            bytes.extend_from_slice(&contours.to_le_bytes());
            bytes.extend_from_slice(&points.to_le_bytes());
            for value in [coordinate, 1., 4., 1., 1., 4.] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes
        };
        let mut truncated = selection_record(1, 3, 1.);
        truncated.pop();
        for selection in [
            vec![2],
            selection_record(u32::MAX, 3, 1.),
            selection_record(1, u32::MAX, 1.),
            selection_record(1, 2, 1.),
            selection_record(1, 3, f64::NAN),
            selection_record(1, 3, f64::INFINITY),
            truncated,
        ] {
            let record = store.append(&[prefix, &selection].concat()).unwrap();
            let bytes = store.bytes();
            assert_eq!(store.restore(record).err(), Some(Error::HistoryCorrupt));
            let mut records = [first, record];
            assert_eq!(store.compact(&mut records), Err(Error::HistoryCorrupt));
            assert_eq!(records, [first, record]);
            assert_eq!(store.bytes(), bytes);
            assert_eq!(store.restore(first).unwrap(), state);
        }
    }

    #[test]
    fn compaction_reclaims_discarded_branches_and_commits_offsets_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = HistoryStore::new(Some(dir.path())).unwrap();
        let first = fixture();
        let second = change(&first, Color::rgba(1, 2, 3, 255));
        let third = change(&second, Color::rgba(100, 200, 50, 255));
        let refs = store.archive_many(&[&first, &second, &third]).unwrap();
        let old = store.bytes();
        let mut retained = vec![refs[0], refs[0]];
        store.compact(&mut retained).unwrap();
        assert_eq!(retained[0], retained[1]);
        assert!(store.bytes() < old);
        assert_eq!(store.blobs.len(), 2);
        assert_eq!(store.restore(retained[0]).unwrap(), first);
        let before = store.bytes();
        let old_refs = retained.clone();
        store.directory = Some(dir.path().join("does-not-exist"));
        assert_eq!(store.compact(&mut retained), Err(Error::HistoryIo));
        assert_eq!(retained, old_refs);
        assert_eq!(store.bytes(), before);
        assert_eq!(store.restore(retained[0]).unwrap(), first);
        drop(store);
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            0,
            "private session scratch is removed when its file closes"
        );
    }
}
