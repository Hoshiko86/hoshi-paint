//! Sparse copy-on-write tiles. Uniform canvas regions allocate no pixel buffers.
use crate::convert::coordinate_u32;
use crate::{Color, Error, MemoryReservation};
use std::{
    collections::{HashMap, hash_map::Entry},
    ops::{Index, Range},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
static NEXT_TILE_ID: AtomicU64 = AtomicU64::new(1);
/// Allocates an identity shared by raster tiles and floating pixel sources.
pub(crate) fn next_tile_id() -> Result<u64, Error> {
    NEXT_TILE_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| Error::MemoryLimit)
}
pub const TILE_SIZE: u32 = 128;
#[derive(Debug)]
pub(crate) struct Tile {
    id: u64,
    pixels: Vec<Color>,
    width: u32,
    height: u32,
    _reservation: MemoryReservation,
}
impl Tile {
    fn filled(color: Color, width: u32, height: u32) -> Result<Self, Error> {
        let count = width as usize * height as usize;
        let reservation = MemoryReservation::new(count as u64 * 4)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(count)
            .map_err(|_| Error::MemoryLimit)?;
        pixels.resize(count, color);
        Ok(Self {
            id: next_tile_id()?,
            pixels,
            width,
            height,
            _reservation: reservation,
        })
    }
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
    pub(crate) fn width(&self) -> u32 {
        self.width
    }
    pub(crate) fn height(&self) -> u32 {
        self.height
    }
    pub(crate) fn colors(&self) -> &[Color] {
        &self.pixels
    }
    pub(crate) fn from_archived(
        id: u64,
        width: u32,
        height: u32,
        colors: &[u8],
    ) -> Result<Self, Error> {
        if id == 0
            || width == 0
            || height == 0
            || width > TILE_SIZE
            || height > TILE_SIZE
            || colors.len() != width as usize * height as usize * 4
        {
            return Err(Error::HistoryCorrupt);
        }
        let mut result = Self::filled(Color::TRANSPARENT, width, height)?;
        result.id = id;
        for (pixel, rgba) in result.pixels.iter_mut().zip(colors.as_chunks::<4>().0) {
            *pixel = Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3]);
        }
        Ok(result)
    }
    fn copied(&self) -> Result<Self, Error> {
        let mut tile = Self::filled(Color::TRANSPARENT, self.width, self.height)?;
        tile.pixels.copy_from_slice(&self.pixels);
        Ok(tile)
    }
}
#[derive(Clone, Debug)]
pub struct PixelStore {
    width: u32,
    height: u32,
    background: Color,
    tiles: HashMap<(u32, u32), Arc<Tile>>,
}
impl PixelStore {
    pub fn new(width: u32, height: u32, background: Color) -> Self {
        Self {
            width,
            height,
            background,
            tiles: HashMap::new(),
        }
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn len(&self) -> usize {
        self.width as usize * self.height as usize
    }
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
    pub fn background(&self) -> Color {
        self.background
    }
    pub fn is_uniform(&self) -> bool {
        self.tiles.is_empty()
    }
    /// Returns the identity of an allocated tile, if present.
    pub(crate) fn tile_id(&self, tx: u32, ty: u32) -> Option<u64> {
        self.tiles.get(&(tx, ty)).map(|tile| tile.id())
    }
    /// Borrows the stored tile at grid coordinates, if allocated.
    pub(crate) fn tile_at(&self, tx: u32, ty: u32) -> Option<&Arc<Tile>> {
        self.tiles.get(&(tx, ty))
    }
    /// Replaces an allocated tile with a shared tile of the same dimensions.
    pub(crate) fn share_tile(&mut self, tx: u32, ty: u32, tile: Arc<Tile>) -> Result<(), Error> {
        let current = self
            .tiles
            .get_mut(&(tx, ty))
            .ok_or(Error::InvalidDimensions)?;
        if current.width != tile.width || current.height != tile.height {
            return Err(Error::InvalidDimensions);
        }
        *current = tile;
        Ok(())
    }
    /// Moves disjoint tiles from a store of equal size and background.
    /// Any failure leaves this store unchanged.
    pub fn absorb(&mut self, other: PixelStore) -> Result<(), Error> {
        if self.width != other.width
            || self.height != other.height
            || self.background != other.background
            || other.tiles.keys().any(|key| self.tiles.contains_key(key))
        {
            return Err(Error::InvalidDimensions);
        }
        self.tiles
            .try_reserve(other.tiles.len())
            .map_err(|_| Error::MemoryLimit)?;
        self.tiles.extend(other.tiles);
        Ok(())
    }

    pub fn tile_positions(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.tiles.keys().copied()
    }
    pub(crate) fn shared_tiles(&self) -> impl Iterator<Item = (u32, u32, &Arc<Tile>)> + '_ {
        self.tiles.iter().map(|(&(x, y), tile)| (x, y, tile))
    }
    pub(crate) fn insert_shared_tile(
        &mut self,
        x: u32,
        y: u32,
        tile: Arc<Tile>,
    ) -> Result<(), Error> {
        if x >= self.width.div_ceil(TILE_SIZE)
            || y >= self.height.div_ceil(TILE_SIZE)
            || tile.width() != (self.width - x * TILE_SIZE).min(TILE_SIZE)
            || tile.height() != (self.height - y * TILE_SIZE).min(TILE_SIZE)
            || self.tiles.contains_key(&(x, y))
        {
            return Err(Error::HistoryCorrupt);
        }
        self.tiles.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
        self.tiles.insert((x, y), tile);
        Ok(())
    }
    pub fn allocated_rects(&self) -> impl Iterator<Item = (u32, u32, u32, u32)> + '_ {
        self.tile_positions().map(|(tx, ty)| {
            let x = tx * TILE_SIZE;
            let y = ty * TILE_SIZE;
            (
                x,
                y,
                (x + TILE_SIZE).min(self.width),
                (y + TILE_SIZE).min(self.height),
            )
        })
    }
    pub fn allocated_bytes(&self) -> u64 {
        self.tiles
            .values()
            .map(|tile| tile.pixels.len() as u64 * 4)
            .sum()
    }
    pub fn get(&self, x: u32, y: u32) -> Color {
        *self.pixel_ref(x, y)
    }
    /// Copies an in-canvas row range into an equally sized buffer.
    pub(crate) fn read_row(&self, y: u32, x: Range<u32>, out: &mut [Color]) {
        let mut col = x.start;
        while col < x.end {
            let count = (x.end - col).min(TILE_SIZE - col % TILE_SIZE);
            let len = count as usize;
            let offset = (col - x.start) as usize;
            let Some(dst) = out.get_mut(offset..offset + len) else {
                return;
            };
            if let Some(tile) = self.tiles.get(&(col / TILE_SIZE, y / TILE_SIZE)) {
                let start = ((y % TILE_SIZE) * tile.width + col % TILE_SIZE) as usize;
                if let Some(src) = tile.pixels.get(start..start + len) {
                    dst.copy_from_slice(src);
                }
            } else {
                dst.fill(self.background);
            }
            col += count;
        }
    }

    fn pixel_ref(&self, x: u32, y: u32) -> &Color {
        assert!(x < self.width && y < self.height);
        self.tiles
            .get(&(x / TILE_SIZE, y / TILE_SIZE))
            .map(|t| &t.pixels[((y % TILE_SIZE) * t.width + x % TILE_SIZE) as usize])
            .unwrap_or(&self.background)
    }
    pub fn set(&mut self, x: u32, y: u32, color: Color) -> Result<(), Error> {
        if x >= self.width || y >= self.height {
            return Err(Error::InvalidDimensions);
        }
        let key = (x / TILE_SIZE, y / TILE_SIZE);
        let local = (x % TILE_SIZE, y % TILE_SIZE);
        // Entry insertion can grow the map. Keep that allocation fallible
        // without reserving space for writes to an existing tile.
        if self.tiles.len() == self.tiles.capacity() {
            if let Some(tile) = self.tiles.get_mut(&key) {
                return Self::set_in_tile(tile, local, color);
            }
            if color == self.background {
                return Ok(());
            }
            self.tiles.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
        }
        match self.tiles.entry(key) {
            Entry::Occupied(mut entry) => Self::set_in_tile(entry.get_mut(), local, color),
            Entry::Vacant(entry) => {
                if color == self.background {
                    return Ok(());
                }
                let mut tile = Tile::filled(
                    self.background,
                    (self.width - key.0 * TILE_SIZE).min(TILE_SIZE),
                    (self.height - key.1 * TILE_SIZE).min(TILE_SIZE),
                )?;
                tile.pixels[(local.1 * tile.width + local.0) as usize] = color;
                entry.insert(Arc::new(tile));
                Ok(())
            }
        }
    }

    fn set_in_tile(tile: &mut Arc<Tile>, (x, y): (u32, u32), color: Color) -> Result<(), Error> {
        let index = (y * tile.width + x) as usize;
        if tile.pixels[index] != color {
            if let Some(unique) = Arc::get_mut(tile) {
                unique.pixels[index] = color;
            } else {
                let mut copy = tile.copied()?;
                copy.pixels[index] = color;
                *tile = Arc::new(copy);
            }
        }
        Ok(())
    }

    pub fn from_vec(width: u32, height: u32, pixels: Vec<Color>) -> Result<Self, Error> {
        if pixels.len() != width as usize * height as usize || pixels.is_empty() {
            return Err(Error::InvalidDimensions);
        }
        // An isolated corner pixel must not turn a nearly uniform import into
        // a dense canvas. A majority color, when present, wins in constant space.
        let mut background = pixels[0];
        let mut votes = 0usize;
        for &color in &pixels {
            if votes == 0 {
                background = color;
                votes = 1
            } else if color == background {
                votes += 1
            } else {
                votes -= 1
            }
        }
        let mut result = Self::new(width, height, background);
        for (index, color) in pixels.into_iter().enumerate() {
            if color != result.background {
                result.set(
                    coordinate_u32(index % width as usize),
                    coordinate_u32(index / width as usize),
                    color,
                )?;
            }
        }
        Ok(result)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Color> {
        (0..self.len()).map(|i| &self[i])
    }
    /// Compatibility for callers needing a small dense buffer. Large application
    /// paths stream rows or sample the viewport instead.
    pub fn try_to_vec(&self) -> Result<Vec<Color>, Error> {
        let _memory = MemoryReservation::new(self.len() as u64 * 4)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(self.len())
            .map_err(|_| Error::MemoryLimit)?;
        output.extend(self.iter().copied());
        Ok(output)
    }
    #[cfg(any(test, feature = "test-support"))]
    #[cfg_attr(not(test), expect(clippy::expect_used, reason = "test helper"))]
    pub fn to_vec(&self) -> Vec<Color> {
        self.try_to_vec()
            .expect("dense pixels exceed memory budget; stream rows instead")
    }
}
impl Index<usize> for PixelStore {
    type Output = Color;
    fn index(&self, index: usize) -> &Color {
        assert!(index < self.len());
        self.pixel_ref(
            coordinate_u32(index % self.width as usize),
            coordinate_u32(index / self.width as usize),
        )
    }
}
impl PartialEq for PixelStore {
    fn eq(&self, other: &Self) -> bool {
        if (self.width, self.height) != (other.width, other.height) {
            return false;
        }
        if self.background != other.background {
            let total_tiles = u64::from(self.width.div_ceil(TILE_SIZE))
                * u64::from(self.height.div_ceil(TILE_SIZE));
            if ((self.tiles.len() + other.tiles.len()) as u64) < total_tiles {
                return false;
            }
            let covered: std::collections::HashSet<_> = self
                .tile_positions()
                .chain(other.tile_positions())
                .collect();
            if (covered.len() as u64) < total_tiles {
                return false;
            }
        }
        for (tx, ty) in self.tile_positions().chain(other.tile_positions()) {
            let a = self.tiles.get(&(tx, ty));
            let b = other.tiles.get(&(tx, ty));
            if let (Some(a), Some(b)) = (a, b)
                && Arc::ptr_eq(a, b)
            {
                continue;
            }
            for y in ty * TILE_SIZE..((ty + 1) * TILE_SIZE).min(self.height) {
                for x in tx * TILE_SIZE..((tx + 1) * TILE_SIZE).min(self.width) {
                    if self.get(x, y) != other.get(x, y) {
                        return false;
                    }
                }
            }
        }
        true
    }
}
impl Eq for PixelStore {}
impl PartialEq<Vec<Color>> for PixelStore {
    fn eq(&self, other: &Vec<Color>) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(a, b)| a == b)
    }
}
impl PartialEq<Vec<Color>> for &PixelStore {
    fn eq(&self, other: &Vec<Color>) -> bool {
        *self == other
    }
}
impl<'a> IntoIterator for &'a PixelStore {
    type Item = &'a Color;
    type IntoIter = std::iter::Map<std::ops::Range<usize>, Box<dyn FnMut(usize) -> &'a Color + 'a>>;
    fn into_iter(self) -> Self::IntoIter {
        (0..self.len()).map(Box::new(move |i| &self[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn row_matches_individual_reads_across_sparse_and_partial_tiles() {
        let mut pixels = PixelStore::new(263, 131, Color::rgba(2, 3, 4, 5));
        for x in [12, 127, 256, 262] {
            pixels.set(x, 130, Color::rgba(1, 0, 0, 0)).unwrap();
        }
        for x in [0..263, 12..261, 128..128, 257..263] {
            let mut row = vec![Color::TRANSPARENT; x.len()];
            pixels.read_row(130, x.clone(), &mut row);
            assert!(row.into_iter().eq(x.map(|col| pixels.get(col, 130))));
        }
    }

    #[test]
    fn writing_a_shared_tile_keeps_the_other_owner_unchanged() {
        let red = Color::rgba(255, 0, 0, 255);
        let mut original = PixelStore::new(2, 2, Color::TRANSPARENT);
        original.set(1, 1, red).unwrap();
        let mut edited = original.clone();
        edited.set(0, 1, red).unwrap();
        assert_eq!(original.get(0, 1), Color::TRANSPARENT);
        assert_eq!(edited.get(0, 1), red);
        assert_eq!(edited.get(1, 1), red);
    }

    #[test]
    fn edge_tiles_copy_on_write_and_background_equality_preserve_pixels() {
        let black = Color::rgba(0, 0, 0, 255);
        let white = Color::rgba(255, 255, 255, 255);
        let red = Color::rgba(255, 0, 0, 255);
        let mut a = PixelStore::new(384, 128, black);
        let mut b = PixelStore::new(384, 128, white);
        for y in 0..128 {
            for x in 0..256 {
                a.set(x, y, red).unwrap();
                b.set(x, y, red).unwrap();
            }
        }
        assert_ne!(
            a, b,
            "overlapping stored tiles do not cover differing implicit backgrounds"
        );
        let mut thin = PixelStore::new(1, crate::MAX_DIMENSION, white);
        thin.set(0, crate::MAX_DIMENSION - 1, red).unwrap();
        assert_eq!(thin.allocated_bytes(), 128 * 4);
        let before = thin.clone();
        thin.set(0, crate::MAX_DIMENSION - 1, black).unwrap();
        assert_eq!(before.get(0, crate::MAX_DIMENSION - 1), red);
        assert_eq!(thin.get(0, crate::MAX_DIMENSION - 1), black);
        let mut colors = vec![white; 1024];
        colors[0] = black;
        let imported = PixelStore::from_vec(1024, 1, colors).unwrap();
        assert_eq!(imported.background(), white);
        assert_eq!(imported.allocated_bytes(), 128 * 4);
    }

    #[test]
    fn empty_requires_at_least_one_zero_dimension() {
        // A rectangle has zero area exactly when either side is zero.
        for (w, h) in [(0, 0), (0, 1), (1, 0)] {
            assert!(PixelStore::new(w, h, Color::TRANSPARENT).is_empty());
        }
        assert!(!PixelStore::new(1, 1, Color::TRANSPARENT).is_empty());
    }

    #[test]
    fn equality_compares_visible_pixels_in_partial_tiles() {
        let clear = Color::TRANSPARENT;
        let ink = Color::rgba(1, 2, 3, 255);
        let sparse = PixelStore::new(130, 131, clear);
        assert_ne!(sparse, PixelStore::new(131, 130, clear));
        assert_ne!(sparse, PixelStore::new(130, 131, ink));

        // Only the bottom-right pixel differs. Restoring it leaves a 2x3 tile.
        let mut painted = sparse.clone();
        painted.set(129, 130, ink).unwrap();
        assert_ne!(painted, sparse);
        assert_ne!(sparse, painted);
        painted.set(129, 130, clear).unwrap();
        assert_eq!(painted.allocated_bytes(), 2 * 3 * 4);
        assert!(sparse.is_uniform());
        assert_eq!(painted, sparse);
        assert_eq!(sparse, painted);

        // A fully covered background contributes no visible pixels.
        let mut covered = PixelStore::new(1, 1, ink);
        covered.set(0, 0, clear).unwrap();
        assert_eq!(covered, PixelStore::new(1, 1, clear));
    }

    #[test]
    fn dense_equality_requires_matching_length_and_every_pixel() {
        let clear = Color::TRANSPARENT;
        let ink = Color::rgba(1, 2, 3, 255);
        let mut store = PixelStore::new(2, 1, clear);
        store.set(1, 0, ink).unwrap();
        // Hand-written row, followed by a changed pixel and matching prefixes.
        let row = vec![clear, ink];
        assert_eq!(store, row);
        assert_eq!(&store, row);
        for wrong in [vec![clear, clear], vec![clear], vec![clear, ink, clear]] {
            assert_ne!(store, wrong);
            assert_ne!(&store, wrong);
        }
    }

    #[test]
    fn dense_round_trip_and_edge_writes_match_row_major_offsets() {
        let clear = Color::TRANSPARENT;
        let ink = Color::rgba(1, 2, 3, 255);
        // Dense reference uses y * width + x independently of tile boundaries.
        let mut pixels = vec![clear; 130 * 131];
        pixels[0] = ink;
        pixels[130 * 130 + 129] = ink;
        let mut store = PixelStore::from_vec(130, 131, pixels.clone()).unwrap();
        assert_eq!(store.background(), clear);
        assert_eq!(store.try_to_vec().unwrap(), pixels);
        store.set(129, 2, ink).unwrap();
        store.set(3, 130, ink).unwrap();
        pixels[2 * 130 + 129] = ink;
        pixels[130 * 130 + 3] = ink;
        for (x, y) in [(130, 130), (129, 131)] {
            assert!(matches!(
                store.set(x, y, ink),
                Err(Error::InvalidDimensions)
            ));
        }
        assert_eq!(store.try_to_vec().unwrap(), pixels);
        for (w, data) in [(0, vec![]), (1, vec![]), (1, vec![clear, ink])] {
            assert!(matches!(
                PixelStore::from_vec(w, 1, data),
                Err(Error::InvalidDimensions)
            ));
        }
    }

    #[test]
    fn archived_tiles_validate_shape_and_preserve_identity_and_rgba() {
        // Two RGBA pixels occupy exactly eight bytes in channel order.
        let bytes = [1, 2, 3, 4, 5, 6, 7, 8];
        let tile = Tile::from_archived(42, 2, 1, &bytes).unwrap();
        assert_eq!(tile.id(), 42);
        assert_eq!(
            tile.colors(),
            &[Color::rgba(1, 2, 3, 4), Color::rgba(5, 6, 7, 8)]
        );
        for (id, w, h, len) in [
            (42, 2, 1, 7),
            (42, 2, 1, 9),
            (0, 2, 1, 8),
            (42, 0, 1, 0),
            (42, 1, 0, 0),
            (42, 129, 1, 516),
            (42, 1, 129, 516),
        ] {
            assert!(matches!(
                Tile::from_archived(id, w, h, &vec![0; len]),
                Err(Error::HistoryCorrupt)
            ));
        }
        assert!(Tile::from_archived(42, 128, 128, &vec![0; 128 * 128 * 4]).is_ok());
    }

    #[test]
    fn shared_tile_insertion_checks_bounds_shape_and_ownership() {
        // After one full tile along each axis the remaining corner is 2x3.
        let mut store = PixelStore::new(130, 131, Color::TRANSPARENT);
        let ink = Color::rgba(1, 2, 3, 255);
        let tile = Arc::new(Tile::filled(ink, 2, 3).unwrap());
        for (x, y) in [(2, 1), (1, 2), (0, 1), (1, 0)] {
            assert!(matches!(
                store.insert_shared_tile(x, y, Arc::clone(&tile)),
                Err(Error::HistoryCorrupt)
            ));
        }
        assert!(store.is_uniform());
        store.insert_shared_tile(1, 1, Arc::clone(&tile)).unwrap();
        assert!(matches!(
            store.insert_shared_tile(1, 1, Arc::clone(&tile)),
            Err(Error::HistoryCorrupt)
        ));
        let (x, y, stored) = store.shared_tiles().next().unwrap();
        assert_eq!((x, y), (1, 1));
        assert!(Arc::ptr_eq(stored, &tile));
        assert_eq!(store.get(129, 130), ink);
    }
}
