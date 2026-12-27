//! Validated brush styles and sparse, maximum-combined stroke coverage.

mod segment;
mod stamp;
mod tip;

pub use tip::{BrushTip, Hardness, Pressure, Spacing, TipShape};

use crate::convert::saturating_u8;
use crate::{Color, Error, FillPattern, TILE_SIZE, geometry::Point, mask::MaskStore};

/// Paint uses straight-alpha source-over; erase preserves RGB until alpha is zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeBlend {
    /// Paint this straight-alpha color with the supplied coverage.
    Paint(Color),
    /// Reduce destination alpha by the supplied coverage.
    Erase,
}

impl StrokeBlend {
    /// Zero coverage preserves the destination, including invisible RGB.
    pub(crate) fn apply(self, destination: Color, coverage: u8) -> Color {
        if coverage == 0 {
            return destination;
        }
        let scale_alpha = |alpha: u8, factor: u8| {
            let scaled = (u32::from(alpha) * u32::from(factor) + 127) / 255;
            saturating_u8(f64::from(scaled))
        };
        match self {
            Self::Paint(mut source) => {
                source.a = scale_alpha(source.a, coverage);
                if source.a == 0 {
                    return destination;
                }
                source.over(destination, 255)
            }
            Self::Erase => {
                let alpha = scale_alpha(destination.a, 255 - coverage);
                if alpha == 0 {
                    Color::TRANSPARENT
                } else {
                    Color {
                        a: alpha,
                        ..destination
                    }
                }
            }
        }
    }
}

/// Validated circular tip and blend operation for one stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    /// Diameter and sampling mode shared by every segment in the stroke.
    pub tip: BrushTip,
    /// Paint or erase operation applied to accumulated coverage.
    pub blend: StrokeBlend,
}

/// Sparse coverage clipped to `width` by `height` document pixels. Tile buffers
/// own budget reservations; revisiting a pixel combines coverage with maximum.
pub(crate) struct CoverageMask {
    width: u32,
    height: u32,
    tiles: MaskStore,
    revisions: std::collections::HashMap<(u32, u32), u64>,
}

type RecordPixel<'a> = dyn FnMut(u32, u32, u8) -> Result<(), Error> + 'a;

impl CoverageMask {
    /// Zero denotes untouched tiles inside a sparse stroke's bounding box.
    pub(crate) fn tile_revision(&self, tx: u32, ty: u32) -> u64 {
        self.revisions.get(&(tx, ty)).copied().unwrap_or(0)
    }

    /// Nonzero stroke coverage bounds with exclusive right and bottom edges.
    pub(crate) fn covered_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        self.tiles.covered_bounds()
    }

    /// Starts empty without allocating any pixel buffers, including for zero sizes.
    pub(crate) fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            revisions: Default::default(),
            tiles: MaskStore::new(width, height, 0),
        }
    }

    /// Returns zero outside the document and in untouched tiles.
    pub(crate) fn coverage(&self, x: u32, y: u32) -> u8 {
        self.tiles.get(x, y)
    }

    /// Yields occupied tile rectangles as `(left, top, right, bottom)`, with
    /// exclusive right/bottom bounds clipped to the document; order is unspecified.
    pub(crate) fn covered_rects(&self) -> impl Iterator<Item = (u32, u32, u32, u32)> + '_ {
        self.tiles.stored_tiles().map(|((tx, ty), _)| {
            let x = tx * TILE_SIZE;
            let y = ty * TILE_SIZE;
            (
                x,
                y,
                x.saturating_add(TILE_SIZE).min(self.width),
                y.saturating_add(TILE_SIZE).min(self.height),
            )
        })
    }

    /// Whether every document pixel still has zero coverage.
    pub(crate) fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
}

#[cfg(test)]
mod tests;
