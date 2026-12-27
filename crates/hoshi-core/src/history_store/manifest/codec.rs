use crate::{Color, ColorProfile, Error, MemoryReservation};

/// A byte buffer charged to the memory budget.
pub(in crate::history_store) struct Bytes {
    /// The encoded or decoded bytes.
    pub(in crate::history_store) data: Vec<u8>,
    _memory: MemoryReservation,
}
impl Bytes {
    /// Reserves space for the requested byte count.
    pub(in crate::history_store) fn capacity(bytes: usize) -> Result<Self, Error> {
        let memory = MemoryReservation::new(u64::try_from(bytes).map_err(|_| Error::MemoryLimit)?)?;
        let mut data = Vec::new();
        data.try_reserve_exact(bytes)
            .map_err(|_| Error::MemoryLimit)?;
        Ok(Self {
            data,
            _memory: memory,
        })
    }
    /// Allocates a zero-filled buffer of the requested length.
    pub(in crate::history_store) fn zeroed(bytes: usize) -> Result<Self, Error> {
        let mut result = Self::capacity(bytes)?;
        result.data.resize(bytes, 0);
        Ok(result)
    }
    /// Appends a little-endian 32-bit number.
    pub(in crate::history_store) fn number(&mut self, n: u32) {
        self.data.extend_from_slice(&n.to_le_bytes())
    }
    /// Appends a little-endian 64-bit value.
    pub(in crate::history_store) fn id(&mut self, n: u64) {
        self.data.extend_from_slice(&n.to_le_bytes())
    }
    /// Appends a color in RGBA order.
    pub(in crate::history_store) fn color(&mut self, c: Color) {
        self.data.extend_from_slice(&[c.r, c.g, c.b, c.a])
    }
}
/// Reads a record sequentially with bounds checks.
pub(in crate::history_store) struct Cursor<'a> {
    /// The complete record.
    pub(in crate::history_store) bytes: &'a [u8],
    /// Offset of the next unread byte.
    pub(in crate::history_store) position: usize,
}
impl<'a> Cursor<'a> {
    /// Consumes exactly the requested bytes or reports corruption.
    pub(in crate::history_store) fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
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
    /// Reads a little-endian 32-bit number.
    pub(in crate::history_store) fn number(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| Error::HistoryCorrupt)?,
        ))
    }
    /// Reads a little-endian 64-bit value.
    pub(in crate::history_store) fn id(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| Error::HistoryCorrupt)?,
        ))
    }
    /// Reads a length-prefixed ICC profile, with zero denoting implicit sRGB.
    pub(super) fn profile(&mut self) -> Result<Option<ColorProfile>, Error> {
        let len = self.number()? as usize;
        if len == 0 {
            return Ok(None);
        }
        ColorProfile::from_icc(self.take(len)?)
            .map(Some)
            .map_err(|_| Error::HistoryCorrupt)
    }
    pub(super) fn color(&mut self) -> Result<Color, Error> {
        let c = self.take(4)?;
        Ok(Color::rgba(c[0], c[1], c[2], c[3]))
    }
    pub(super) fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }
    /// Rejects trailing data.
    pub(in crate::history_store) fn end(&self) -> Result<(), Error> {
        if self.position == self.bytes.len() {
            Ok(())
        } else {
            Err(Error::HistoryCorrupt)
        }
    }
}
