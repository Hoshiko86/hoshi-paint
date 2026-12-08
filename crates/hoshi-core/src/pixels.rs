//! Sparse copy-on-write tiles. Uniform canvas regions allocate no pixel buffers.
use crate::{Color, Error, MemoryReservation};
use std::{
    collections::{HashMap, hash_map::Entry},
    ops::Index,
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
                    (index % width as usize) as u32,
                    (index / width as usize) as u32,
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
            (index % self.width as usize) as u32,
            (index / self.width as usize) as u32,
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
}
