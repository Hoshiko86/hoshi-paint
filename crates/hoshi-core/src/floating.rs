mod document_api;
mod sampling;

use std::sync::Arc;

use crate::convert::saturating_u32;
use crate::geometry::{Affine, Point};
use crate::mask::MaskStore;
use crate::pixels::next_tile_id;
use crate::selection::{ClipQuality, CombineMode, Selection, SelectionShape};
use crate::{Color, Document, Error, PixelStore, Resampling, TILE_SIZE};

type Bounds = (u32, u32, u32, u32);

/// Lifted layer tiles and the geometry needed to render and finish their placement.
pub(crate) struct Floating {
    /// Identifies the lifted source and mask across placement changes.
    pub(crate) id: u64,
    pub(crate) layer: usize,
    pub(crate) source: Arc<PixelStore>,
    mask: Arc<MaskStore>,
    mips: Arc<sampling::Mips>,
    footprint: sampling::Footprint,
    pub(crate) origin: Arc<Selection>,
    pub(crate) transform: Affine,
    inverse: Affine,
    integer_translation: bool,
    pub(crate) keep_original: bool,
    /// External pixels must composite even at their original position.
    pub(crate) pasted: bool,
    moved_mask: Option<MaskStore>,
    moved: Option<Arc<Selection>>,
    whole_canvas: bool,
}

impl std::fmt::Debug for Floating {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Floating")
            .field("layer", &self.layer)
            .field("transform", &self.transform)
            .field("keep_original", &self.keep_original)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Floating {
    fn eq(&self, other: &Self) -> bool {
        self.layer == other.layer
            && self.source == other.source
            && self.origin == other.origin
            && self.transform == other.transform
            && self.keep_original == other.keep_original
            && self.pasted == other.pasted
    }
}

// Affine coefficients are validated as finite before construction.
impl Eq for Floating {}

impl Floating {
    fn lift(document: &Document, keep_original: bool) -> Result<Self, Error> {
        let layer = document.selected_layer();
        let pixels = &document
            .state
            .layers
            .get(layer)
            .ok_or(Error::InvalidLayer)?
            .pixels;
        let canvas = (document.width(), document.height());
        let origin = match &document.state.selection {
            Some(selection) => Arc::clone(selection),
            None => Arc::new(
                Selection::combine(
                    None,
                    SelectionShape::Rect {
                        x: 0.,
                        y: 0.,
                        width: f64::from(canvas.0),
                        height: f64::from(canvas.1),
                    },
                    CombineMode::Replace,
                    canvas,
                )?
                .ok_or(Error::InvalidShape)?,
            ),
        };
        let (left, top, right, bottom) = origin.bounds();
        let mut source = PixelStore::new(canvas.0, canvas.1, pixels.background());
        for (tx, ty, tile) in pixels.shared_tiles() {
            if (left / TILE_SIZE..right.div_ceil(TILE_SIZE)).contains(&tx)
                && (top / TILE_SIZE..bottom.div_ceil(TILE_SIZE)).contains(&ty)
            {
                source.insert_shared_tile(tx, ty, Arc::clone(tile))?;
            }
        }
        Self::restore(layer, source, origin, Affine::IDENTITY, keep_original)
    }

    /// Rebuilds derived masks from the archived selection and transform.
    pub(crate) fn restore(
        layer: usize,
        source: PixelStore,
        origin: Arc<Selection>,
        transform: Affine,
        keep_original: bool,
    ) -> Result<Self, Error> {
        let (width, height) = origin.canvas();
        let (w, h) = (f64::from(width), f64::from(height));
        let corners = [(0., 0.), (w, 0.), (w, h), (0., h)];
        let whole_canvas = {
            let mut contours = origin.contours();
            contours.next().is_some_and(|points| {
                points.len() == 4
                    && corners.iter().all(|p| points.contains(p))
                    && contours.next().is_none()
            })
        };
        let mask = if whole_canvas {
            MaskStore::new(width, height, 255)
        } else {
            origin.mask(ClipQuality::Antialiased)?
        };
        let mut floating = Self {
            id: next_tile_id()?,
            layer,
            source: Arc::new(source),
            origin,
            transform,
            inverse: Affine::IDENTITY,
            integer_translation: false,
            keep_original,
            pasted: false,
            mask: Arc::new(mask),
            mips: Arc::default(),
            footprint: sampling::Footprint::default(),
            whole_canvas,
            moved: None,
            moved_mask: None,
        };
        floating.update_placement(transform)?;
        Ok(floating)
    }

    fn update_placement(&mut self, transform: Affine) -> Result<(), Error> {
        let inverse = Self::placement_inverse(&transform)?;
        let moved = self.origin.transformed(&transform)?;
        let moved_mask = if transform == Affine::IDENTITY {
            None
        } else {
            moved
                .as_ref()
                .map(|selection| selection.mask(ClipQuality::Antialiased))
                .transpose()?
        };
        let [a, b, c, d, dx, dy] = transform.coefficients();
        self.integer_translation =
            [a, b, c, d] == [1., 0., 0., 1.] && dx.fract() == 0. && dy.fract() == 0.;
        self.inverse = inverse;
        self.footprint = sampling::Footprint::new(inverse);
        self.transform = transform;
        self.moved = moved.map(Arc::new);
        self.moved_mask = moved_mask;
        Ok(())
    }

    /// Validates a transform for use as a floating pixel placement.
    pub(crate) fn placement_inverse(transform: &Affine) -> Result<Affine, Error> {
        if transform.determinant().abs() <= f64::EPSILON {
            return Err(Error::InvalidShape);
        }
        transform.inverse()
    }

    fn transformed(&self, transform: Affine) -> Result<Self, Error> {
        let mut next = Self {
            id: self.id,
            layer: self.layer,
            source: Arc::clone(&self.source),
            mask: Arc::clone(&self.mask),
            mips: Arc::clone(&self.mips),
            footprint: self.footprint,
            origin: Arc::clone(&self.origin),
            transform: self.transform,
            inverse: self.inverse,
            integer_translation: self.integer_translation,
            keep_original: self.keep_original,
            pasted: self.pasted,
            moved_mask: None,
            moved: None,
            whole_canvas: self.whole_canvas,
        };
        next.update_placement(self.transform.then(&transform))?;
        Ok(next)
    }

    /// Canvas-clipped rectangles where the composite can differ from stored pixels.
    pub(crate) fn affected_bounds(&self) -> impl Iterator<Item = Bounds> {
        [
            (!self.keep_original).then(|| self.origin.bounds()),
            self.moved.as_ref().map(|selection| selection.bounds()),
        ]
        .into_iter()
        .flatten()
    }

    /// Produces the same clipped layer for finishing and read-only serialization.
    pub(crate) fn finished_layer(
        &self,
        layer: &PixelStore,
        resampling: Resampling,
    ) -> Result<PixelStore, Error> {
        if !self.pasted && self.transform == Affine::IDENTITY {
            return Ok(layer.clone());
        }
        let clear = self.whole_canvas && !self.keep_original;
        let mut pixels = if clear {
            PixelStore::new(layer.width(), layer.height(), Color::TRANSPARENT)
        } else {
            layer.clone()
        };
        if !clear && !self.keep_original {
            self.write_rect(layer, &mut pixels, self.origin.bounds(), resampling)?;
        }
        if let Some(selection) = &self.moved {
            let (min_x, min_y, max_x, max_y) = selection.bounds();
            if self.source.background().a == 0 {
                let padding = if self.integer_translation || resampling == Resampling::Nearest {
                    0.
                } else {
                    self.footprint.padding()
                };
                for (left, top, right, bottom) in self.source.allocated_rects() {
                    let (left, top, right, bottom) = transformed_rect(
                        &self.transform,
                        (
                            f64::from(left) - padding,
                            f64::from(top) - padding,
                            f64::from(right) + padding,
                            f64::from(bottom) + padding,
                        ),
                    );
                    let bounds = (
                        saturating_u32(left.floor()).max(min_x),
                        saturating_u32(top.floor()).max(min_y),
                        saturating_u32(right.ceil()).min(max_x),
                        saturating_u32(bottom.ceil()).min(max_y),
                    );
                    self.write_rect(layer, &mut pixels, bounds, resampling)?;
                }
            } else {
                self.write_rect(layer, &mut pixels, selection.bounds(), resampling)?;
            }
        }
        Ok(pixels)
    }

    fn write_rect(
        &self,
        layer: &PixelStore,
        pixels: &mut PixelStore,
        (left, top, right, bottom): Bounds,
        resampling: Resampling,
    ) -> Result<(), Error> {
        for y in top..bottom {
            for x in left..right {
                let color = self.pixel(layer.get(x, y), x, y, resampling);
                if pixels.get(x, y) != color {
                    pixels.set(x, y, color)?;
                }
            }
        }
        Ok(())
    }
}

fn transformed_rect(
    transform: &Affine,
    (left, top, right, bottom): (f64, f64, f64, f64),
) -> (f64, f64, f64, f64) {
    [(left, top), (left, bottom), (right, top), (right, bottom)]
        .into_iter()
        .map(|(x, y)| transform.apply(Point::new(x, y)))
        .fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |(left, top, right, bottom), p| {
                (left.min(p.x), top.min(p.y), right.max(p.x), bottom.max(p.y))
            },
        )
}
