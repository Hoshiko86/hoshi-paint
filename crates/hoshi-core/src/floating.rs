use std::sync::Arc;

use crate::active_edit::ActiveEdit;
use crate::clip::clip_color;
use crate::geometry::Affine;
use crate::mask::MaskStore;
use crate::selection::{ClipQuality, CombineMode, Selection, SelectionShape};
use crate::{Color, Document, Error, HistoryLabel, PixelStore, TILE_SIZE};

type Bounds = (u32, u32, u32, u32);

/// Lifted layer tiles and the geometry needed to render and finish their placement.
pub(crate) struct Floating {
    pub(crate) layer: usize,
    pub(crate) source: Arc<PixelStore>,
    mask: Arc<MaskStore>,
    pub(crate) origin: Arc<Selection>,
    pub(crate) transform: Affine,
    pub(crate) keep_original: bool,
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
    }
}

// Translation coefficients are validated as finite before construction.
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

    /// Rebuilds derived masks from the archived selection and translation.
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
            layer,
            source: Arc::new(source),
            origin,
            transform,
            keep_original,
            mask: Arc::new(mask),
            whole_canvas,
            moved: None,
            moved_mask: None,
        };
        floating.update_placement(transform)?;
        Ok(floating)
    }

    fn update_placement(&mut self, transform: Affine) -> Result<(), Error> {
        if !transform.is_finite() {
            return Err(Error::InvalidShape);
        }
        let moved = self.origin.transformed(&transform)?;
        let moved_mask = if transform == Affine::IDENTITY || self.whole_canvas {
            None
        } else {
            moved
                .as_ref()
                .map(|selection| selection.mask(ClipQuality::Antialiased))
                .transpose()?
        };
        self.transform = transform;
        self.moved = moved.map(Arc::new);
        self.moved_mask = moved_mask;
        Ok(())
    }

    fn translated(&self, dx: f64, dy: f64) -> Result<Self, Error> {
        let mut next = Self {
            layer: self.layer,
            source: Arc::clone(&self.source),
            mask: Arc::clone(&self.mask),
            origin: Arc::clone(&self.origin),
            transform: self.transform,
            keep_original: self.keep_original,
            moved_mask: None,
            moved: None,
            whole_canvas: self.whole_canvas,
        };
        next.update_placement(self.transform.then(&Affine::translate(dx, dy)))?;
        Ok(next)
    }

    fn sample_source(&self, x: i64, y: i64) -> (Color, u8) {
        let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
            return (Color::TRANSPARENT, 0);
        };
        let coverage = self.mask.get(x, y);
        if coverage == 0 {
            (Color::TRANSPARENT, 0)
        } else {
            (self.source.get(x, y), coverage)
        }
    }

    fn placed_pixel(&self, x: u32, y: u32) -> Color {
        let [_, _, _, _, dx, dy] = self.transform.coefficients();
        let coverage = if self.whole_canvas {
            let (width, height) = self.origin.canvas();
            let overlap = |pixel: u32, start: f64, length: u32| {
                let pixel = f64::from(pixel);
                ((pixel + 1.).min(start + f64::from(length)) - pixel.max(start)).clamp(0., 1.)
            };
            (255. * overlap(x, dx, width) * overlap(y, dy, height)).round() as u8
        } else if self.transform == Affine::IDENTITY {
            self.mask.get(x, y)
        } else {
            self.moved_mask.as_ref().map_or(0, |mask| mask.get(x, y))
        };
        if coverage == 0 {
            return Color::TRANSPARENT;
        }
        let (sx, sy) = (f64::from(x) - dx, f64::from(y) - dy);
        let (ix, iy) = (sx.floor() as i64, sy.floor() as i64);
        let (fx, fy) = (sx - sx.floor(), sy - sy.floor());
        let color = if fx == 0. && fy == 0. {
            self.sample_source(ix, iy).0
        } else {
            self.bilinear(ix, iy, fx, fy)
        };
        clip_color(Color::TRANSPARENT, color, coverage)
    }

    fn bilinear(&self, x: i64, y: i64, fx: f64, fy: f64) -> Color {
        let mut total = 0.;
        let mut alpha = 0.;
        let (mut red, mut green, mut blue) = (0., 0., 0.);
        for (ox, wx) in [(0, 1. - fx), (1, fx)] {
            for (oy, wy) in [(0, 1. - fy), (1, fy)] {
                let (color, coverage) = self.sample_source(x + ox, y + oy);
                let weight = wx * wy * f64::from(coverage);
                total += weight;
                let contribution = weight * f64::from(color.a);
                alpha += contribution;
                red += contribution * f64::from(color.r);
                green += contribution * f64::from(color.g);
                blue += contribution * f64::from(color.b);
            }
        }
        if alpha == 0. {
            return Color::TRANSPARENT;
        }
        Color::rgba(
            (red / alpha).round() as u8,
            (green / alpha).round() as u8,
            (blue / alpha).round() as u8,
            (alpha / total).round() as u8,
        )
    }

    /// Samples the layer with the hole and translated source applied.
    pub(crate) fn pixel(&self, original: Color, x: u32, y: u32) -> Color {
        if !self.keep_original && self.transform == Affine::IDENTITY {
            return original;
        }
        let base = if self.keep_original {
            original
        } else {
            clip_color(original, Color::TRANSPARENT, self.mask.get(x, y))
        };
        let placed = self.placed_pixel(x, y);
        if placed.a == 0 {
            base
        } else {
            placed.over(base, 255)
        }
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
    pub(crate) fn finished_layer(&self, layer: &PixelStore) -> Result<PixelStore, Error> {
        if !self.keep_original && self.transform == Affine::IDENTITY {
            return Ok(layer.clone());
        }
        let clear = self.whole_canvas && !self.keep_original;
        let mut pixels = if clear {
            PixelStore::new(layer.width(), layer.height(), Color::TRANSPARENT)
        } else {
            layer.clone()
        };
        if !clear && !self.keep_original {
            self.write_rect(layer, &mut pixels, self.origin.bounds())?;
        }
        if self.source.background().a == 0 {
            let [_, _, _, _, dx, dy] = self.transform.coefficients();
            let (width, height) = self.origin.canvas();
            for (left, top, right, bottom) in self.source.allocated_rects() {
                let edge = |coordinate: f64, limit| coordinate.clamp(0., f64::from(limit)) as u32;
                let bounds = (
                    edge(f64::from(left) + dx.floor(), width),
                    edge(f64::from(top) + dy.floor(), height),
                    edge(f64::from(right) + dx.ceil(), width),
                    edge(f64::from(bottom) + dy.ceil(), height),
                );
                self.write_rect(layer, &mut pixels, bounds)?;
            }
        } else if let Some(selection) = &self.moved {
            self.write_rect(layer, &mut pixels, selection.bounds())?;
        }
        Ok(pixels)
    }

    fn write_rect(
        &self,
        layer: &PixelStore,
        pixels: &mut PixelStore,
        (left, top, right, bottom): Bounds,
    ) -> Result<(), Error> {
        for y in top..bottom {
            for x in left..right {
                let color = self.pixel(layer.get(x, y), x, y);
                if pixels.get(x, y) != color {
                    pixels.set(x, y, color)?;
                }
            }
        }
        Ok(())
    }
}

impl Document {
    /// Translates lifted pixels by a completed drag, with a separate undo entry.
    /// Copy applies when the pixels are first lifted.
    pub fn move_pixels(&mut self, dx: f64, dy: f64, copy: bool) -> Result<(), Error> {
        self.reject_live_edit()?;
        let base = self.pixel_move_base(copy)?;
        self.commit_pixel_move(Arc::new(base.translated(dx, dy)?))
    }

    fn pixel_move_base(&self, copy: bool) -> Result<Arc<Floating>, Error> {
        match &self.state.floating {
            Some(floating) => Ok(Arc::clone(floating)),
            None => Floating::lift(self, copy).map(Arc::new),
        }
    }

    fn commit_pixel_move(&mut self, next: Arc<Floating>) -> Result<(), Error> {
        let before = self.state.clone();
        self.state.selection = next.moved.clone();
        self.state.floating = Some(next);
        self.checkpoint(before, HistoryLabel::MovePixels)
    }

    /// Commits the rendered floating layer as a separate undo entry.
    pub fn finish_pixels(&mut self) -> Result<bool, Error> {
        self.reject_live_edit()?;
        let Some(floating) = self.state.floating.as_deref() else {
            return Ok(false);
        };
        let index = floating.layer;
        let layer = self.state.layers.get(index).ok_or(Error::InvalidLayer)?;
        let pixels = Arc::new(floating.finished_layer(&layer.pixels)?);
        let before = self.state.clone();
        self.state
            .layers
            .get_mut(index)
            .ok_or(Error::InvalidLayer)?
            .pixels = pixels;
        self.state.floating = None;
        self.checkpoint(before, HistoryLabel::FinishPixels)?;
        Ok(true)
    }

    /// Indicates whether the committed document contains lifted pixels.
    pub fn has_floating(&self) -> bool {
        self.state.floating.is_some()
    }

    /// Returns (left, top, width, height) without clipping to the canvas.
    pub fn floating_bounds(&self) -> Option<(i64, i64, u32, u32)> {
        let floating = self.state.floating.as_deref()?;
        let [_, _, _, _, dx, dy] = floating.transform.coefficients();
        let (left, top, right, bottom) = floating.origin.contours().flatten().fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |(left, top, right, bottom), &(x, y)| {
                (left.min(x), top.min(y), right.max(x), bottom.max(y))
            },
        );
        let x = left + dx;
        let y = top + dy;
        Some((
            x.floor() as i64,
            y.floor() as i64,
            (right - left + x.fract().rem_euclid(1.)).ceil() as u32,
            (bottom - top + y.fract().rem_euclid(1.)).ceil() as u32,
        ))
    }

    /// Starts a drag whose preview can be updated or cancelled without history.
    pub fn begin_pixel_drag(&mut self, copy: bool) -> Result<(), Error> {
        self.reject_live_edit()?;
        let base = self.pixel_move_base(copy)?;
        self.active = Some(ActiveEdit::MovePixels {
            preview: Arc::clone(&base),
            base,
        });
        Ok(())
    }

    /// Replaces the preview offset relative to the start of the drag.
    pub fn update_pixel_drag(&mut self, dx: f64, dy: f64) -> Result<(), Error> {
        let Some(ActiveEdit::MovePixels { base, preview }) = &mut self.active else {
            return Err(Error::NoActivePixelDrag);
        };
        *preview = Arc::new(base.translated(dx, dy)?);
        Ok(())
    }

    /// Commits the last preview as one undo step, preserving it on failure.
    pub fn end_pixel_drag(&mut self) -> Result<(), Error> {
        let Some(ActiveEdit::MovePixels { preview, .. }) = &self.active else {
            return Err(Error::NoActivePixelDrag);
        };
        self.commit_pixel_move(Arc::clone(preview))?;
        self.active = None;
        Ok(())
    }

    /// Discards a live drag and restores the committed composite.
    pub fn cancel_pixel_drag(&mut self) {
        if matches!(self.active, Some(ActiveEdit::MovePixels { .. })) {
            self.active = None;
        }
    }
}
