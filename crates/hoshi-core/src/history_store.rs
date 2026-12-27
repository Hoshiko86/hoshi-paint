//! Session-only, transactional undo pack. Tiles are compressed once and shared
//! by manifests; only weak references to their optional RAM copies are retained.
mod manifest;

use crate::{Error, State, pixels::Tile};
use manifest::{Bytes, Cursor, manifest, manifest_ids, parse_manifest};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};
const PACK_MAGIC: &[u8; 16] = b"HOSHIUNDO-PACK01";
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
trait ScratchFile: Read + Write + Seek + Send + Sync {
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
pub(crate) struct HistoryStore {
    file: Box<dyn ScratchFile>,
    end: u64,
    blobs: HashMap<u64, Blob>,
    directory: Option<PathBuf>,
}
fn byte_count(len: usize) -> Result<u64, Error> {
    u64::try_from(len).map_err(|_| Error::MemoryLimit)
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
            end: byte_count(PACK_MAGIC.len())?,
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
            bytes: byte_count(HEADER)? + byte_count(count)?,
            raw_bytes: byte_count(raw.len())?,
        };
        self.file
            .seek(SeekFrom::Start(self.end))
            .map_err(|_| Error::HistoryIo)?;
        self.file
            .write_all(&record.raw_bytes.to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        self.file
            .write_all(&byte_count(count)?.to_le_bytes())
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
        if record.offset < byte_count(PACK_MAGIC.len())?
            || record.bytes < byte_count(HEADER)?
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
        if raw != record.raw_bytes || packed.checked_add(byte_count(HEADER)?) != Some(record.bytes)
        {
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
            .write_all(&byte_count(raw_len)?.to_le_bytes())
            .map_err(|_| Error::HistoryIo)?;
        destination
            .file
            .write_all(&byte_count(packed_len)?.to_le_bytes())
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

#[cfg(test)]
mod tests;
