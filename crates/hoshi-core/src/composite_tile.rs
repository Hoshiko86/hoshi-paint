use std::ops::Range;

use crate::{Color, Document, Error, Resampling, TILE_SIZE};

/// An opaque key. Equal signatures imply identical committed tile pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileSignature {
    canvas: (u32, u32),
    tile_size: (u32, u32),
    layers: Vec<LayerSignature>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LayerSignature {
    pixels: TilePixels,
    opacity: u8,
    floating: Option<FloatingSignature>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TilePixels {
    Allocated(u64),
    Background(Color),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FloatingSignature {
    // A transformed selection can span several otherwise identical blank tiles.
    tile: (u32, u32),
    id: u64,
    layer: usize,
    transform: [u64; 6],
    keep_original: bool,
    resampling: Resampling,
}

impl crate::floating::Floating {
    /// Uses the same clipped bounds for signature invalidation and sampling.
    pub(crate) fn affects_tile(&self, x: &Range<u32>, y: &Range<u32>) -> bool {
        self.affected_bounds().any(|(left, top, right, bottom)| {
            left < x.end && x.start < right && top < y.end && y.start < bottom
        })
    }
}

impl Document {
    /// Builds a committed tile signature from layer metadata without reading pixels.
    pub fn tile_signature(&self, tx: u32, ty: u32) -> Result<TileSignature, Error> {
        let (x, y) = self.tile_ranges(tx, ty)?;
        let floating = self
            .state
            .floating
            .as_deref()
            .filter(|f| f.affects_tile(&x, &y));
        let mut layers = Vec::new();
        for (index, layer) in self.layers().iter().enumerate() {
            if !layer.visible() {
                continue;
            }
            layers.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
            let pixels = layer.pixels();
            layers.push(LayerSignature {
                pixels: match pixels.tile_id(tx, ty) {
                    Some(id) => TilePixels::Allocated(id),
                    None => TilePixels::Background(pixels.background()),
                },
                opacity: layer.opacity(),
                floating: floating
                    .filter(|floating| floating.layer == index)
                    .map(|floating| FloatingSignature {
                        tile: (tx, ty),
                        id: floating.id,
                        layer: floating.layer,
                        transform: floating.transform.coefficients().map(f64::to_bits),
                        keep_original: floating.keep_original,
                        resampling: self.pixel_resampling(),
                    }),
            });
        }
        Ok(TileSignature {
            canvas: (self.width(), self.height()),
            tile_size: (x.end - x.start, y.end - y.start),
            layers,
        })
    }

    /// Writes committed pixels in row-major order, including committed floating pixels.
    /// The buffer must fit the exact tile dimensions, clipped at the canvas edges.
    pub fn composite_tile(&self, tx: u32, ty: u32, out: &mut [Color]) -> Result<(), Error> {
        self.write_tile(tx, ty, out, false)
    }

    /// Writes the exact clipped row-major tile, including any live preview.
    pub fn composite_live_tile(&self, tx: u32, ty: u32, out: &mut [Color]) -> Result<(), Error> {
        self.write_tile(tx, ty, out, true)
    }

    fn write_tile(&self, tx: u32, ty: u32, out: &mut [Color], live: bool) -> Result<(), Error> {
        let (x, y) = self.tile_ranges(tx, ty)?;
        let size = ((x.end - x.start) * (y.end - y.start)) as usize;
        if out.len() != size {
            return Err(Error::InvalidDimensions);
        }

        let sampler = self.sampler(live);
        out.fill(Color::TRANSPARENT);
        let mut rounded_alpha = false;
        for (index, layer) in sampler.layers().iter().enumerate() {
            if !layer.visible() {
                continue;
            }
            let opacity = layer.opacity();
            let pixels = layer.pixels();
            if sampler.needs_sampling(index, &x, &y) {
                let coordinates = y
                    .clone()
                    .flat_map(|row| x.clone().map(move |col| (col, row)));
                let source = coordinates
                    .map(|(col, row)| sampler.layer_pixel(index, pixels.get(col, row), col, row));
                blend_layer(out, source, opacity);
            } else if let Some(tile) = pixels.tile_at(tx, ty) {
                blend_layer(out, tile.colors().iter().copied(), opacity);
            } else {
                let bg = pixels.background();
                match (bg.a, opacity) {
                    (0, _) if !rounded_alpha => {}
                    (255, 255) => out.fill(bg),
                    _ => blend_layer(out, std::iter::repeat(bg), opacity),
                }
            }
            // A nonzero source can round to zero alpha with nonzero RGB.
            // The next transparent source must still canonicalize those pixels.
            rounded_alpha = (1..128).contains(&opacity);
        }
        Ok(())
    }

    fn tile_ranges(&self, tx: u32, ty: u32) -> Result<(Range<u32>, Range<u32>), Error> {
        if tx >= self.width().div_ceil(TILE_SIZE) || ty >= self.height().div_ceil(TILE_SIZE) {
            return Err(Error::InvalidDimensions);
        }
        let x = tx * TILE_SIZE;
        let y = ty * TILE_SIZE;
        Ok((
            x..(x + TILE_SIZE).min(self.width()),
            y..(y + TILE_SIZE).min(self.height()),
        ))
    }
}

// Source and destination traverse tightly packed rows, including clipped edges.
fn blend_layer(out: &mut [Color], source: impl Iterator<Item = Color>, opacity: u8) {
    // Flat fills often repeat both inputs. Reuse only exact matches, including alpha.
    let mut previous = (Color::TRANSPARENT, Color::TRANSPARENT);
    let mut result = Color::TRANSPARENT;
    for (dst, src) in out.iter_mut().zip(source) {
        if previous != (src, *dst) {
            previous = (src, *dst);
            result = src.over(*dst, opacity);
        }
        *dst = result;
    }
}
