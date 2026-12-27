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
    id: u64,
    layer: usize,
    transform: [u64; 6],
    keep_original: bool,
    resampling: Resampling,
}

impl Document {
    /// Builds a committed tile signature from layer metadata without reading pixels.
    pub fn tile_signature(&self, tx: u32, ty: u32) -> Result<TileSignature, Error> {
        let (x, y) = self.tile_ranges(tx, ty)?;
        let floating = self.state.floating.as_deref().filter(|floating| {
            floating
                .affected_bounds()
                .any(|(left, top, right, bottom)| {
                    left < x.end && x.start < right && top < y.end && y.start < bottom
                })
        });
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
        let coordinates = y.flat_map(|row| x.clone().map(move |col| (col, row)));
        for (pixel, (col, row)) in out.iter_mut().zip(coordinates) {
            *pixel = sampler.pixel(col, row);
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
