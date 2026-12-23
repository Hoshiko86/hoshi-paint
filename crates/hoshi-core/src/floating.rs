use std::sync::Arc;

use crate::active_edit::ActiveEdit;
use crate::clip::clip_color;
use crate::convert::{saturating_i64, saturating_u8, saturating_u32};
use crate::geometry::{Affine, Point};
use crate::mask::MaskStore;
use crate::pixels::next_tile_id;
use crate::resampling::cubic;
use crate::selection::{ClipQuality, CombineMode, Selection, SelectionShape};
use crate::{
    Color, Document, Error, HistoryLabel, Layer, MAX_LAYERS, PixelStore, Resampling, State,
    TILE_SIZE,
};

type Bounds = (u32, u32, u32, u32);

fn insert_paste_layer(state: &mut State, name: String) -> Result<(), Error> {
    state
        .layers
        .try_reserve(1)
        .map_err(|_| Error::MemoryLimit)?;
    let index = state.selected + 1;
    state.layers.insert(
        index,
        Layer {
            name,
            visible: true,
            opacity: 255,
            pixels: Arc::new(PixelStore::new(
                state.width,
                state.height,
                Color::TRANSPARENT,
            )),
        },
    );
    state.selected = index;
    Ok(())
}

/// Lifted layer tiles and the geometry needed to render and finish their placement.
pub(crate) struct Floating {
    /// Identifies the lifted source and mask across placement changes.
    pub(crate) id: u64,
    pub(crate) layer: usize,
    pub(crate) source: Arc<PixelStore>,
    mask: Arc<MaskStore>,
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

    fn placed_pixel(&self, x: u32, y: u32, resampling: Resampling) -> Color {
        let coverage = if self.transform == Affine::IDENTITY {
            self.mask.get(x, y)
        } else {
            self.moved_mask.as_ref().map_or(0, |mask| mask.get(x, y))
        };
        if coverage == 0 {
            return Color::TRANSPARENT;
        }
        let source = self
            .inverse
            .apply(Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5));
        let color = if self.integer_translation || resampling == Resampling::Nearest {
            self.sample_source(
                saturating_i64(source.x.floor()),
                saturating_i64(source.y.floor()),
            )
            .0
        } else {
            let (sx, sy) = (source.x - 0.5, source.y - 0.5);
            let (ix, iy) = (sx.floor(), sy.floor());
            // The source footprint here is point reconstruction. A downscale
            // prefilter can be added separately.
            let weights = |f| match resampling {
                Resampling::Bilinear => [0., 1. - f, f, 0.],
                _ => [
                    cubic(1. + f, 0., 0.5),
                    cubic(f, 0., 0.5),
                    cubic(1. - f, 0., 0.5),
                    cubic(2. - f, 0., 0.5),
                ],
            };
            self.interpolate(
                saturating_i64(ix),
                saturating_i64(iy),
                weights(sx - ix),
                weights(sy - iy),
            )
        };
        clip_color(Color::TRANSPARENT, color, coverage)
    }

    fn interpolate(&self, x: i64, y: i64, wx: [f64; 4], wy: [f64; 4]) -> Color {
        let mut total = 0.;
        let mut alpha = 0.;
        let (mut red, mut green, mut blue) = (0., 0., 0.);
        for (ox, wx) in (-1_i64..=2).zip(wx).filter(|&(_, weight)| weight != 0.) {
            for (oy, wy) in (-1_i64..=2).zip(wy).filter(|&(_, weight)| weight != 0.) {
                let (color, coverage) =
                    self.sample_source(x.saturating_add(ox), y.saturating_add(oy));
                let weight = wx * wy * f64::from(coverage);
                total += weight;
                let contribution = weight * f64::from(color.a);
                alpha += contribution;
                red += contribution * f64::from(color.r);
                green += contribution * f64::from(color.g);
                blue += contribution * f64::from(color.b);
            }
        }
        if alpha <= 0. || total <= 0. {
            return Color::TRANSPARENT;
        }
        Color::rgba(
            saturating_u8((red / alpha).round()),
            saturating_u8((green / alpha).round()),
            saturating_u8((blue / alpha).round()),
            saturating_u8((alpha / total).round()),
        )
    }

    /// Samples the layer with the hole and transformed source applied.
    pub(crate) fn pixel(&self, original: Color, x: u32, y: u32, resampling: Resampling) -> Color {
        if !self.pasted && self.transform == Affine::IDENTITY {
            return original;
        }
        let base = if self.keep_original {
            original
        } else {
            clip_color(original, Color::TRANSPARENT, self.mask.get(x, y))
        };
        let placed = self.placed_pixel(x, y, resampling);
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
                    2.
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

impl Document {
    /// Sets the preview and finish kernel without creating a history entry.
    /// Variants other than Nearest, Bilinear and Bicubic use Bicubic.
    pub fn set_pixel_resampling(&mut self, resampling: Resampling) {
        self.pixel_resampling = resampling;
    }

    /// Returns the current pixel move resampling setting.
    pub fn pixel_resampling(&self) -> Resampling {
        self.pixel_resampling
    }

    /// Translates lifted pixels by a completed drag, with a separate undo entry.
    /// Copy applies when the pixels are first lifted.
    pub fn move_pixels(&mut self, dx: f64, dy: f64, copy: bool) -> Result<(), Error> {
        self.transform_pixels(Affine::translate(dx, dy), copy)
    }

    /// Applies a transform after the current placement in one undo step.
    /// Copy applies when the pixels are first lifted.
    pub fn transform_pixels(&mut self, transform: Affine, copy: bool) -> Result<(), Error> {
        self.reject_live_edit()?;
        Floating::placement_inverse(&transform)?;
        let base = self.pixel_move_base(copy)?;
        self.commit_pixel_move(Arc::new(base.transformed(transform)?))
    }

    /// Places a fitting image as a floating selection, finishing any previous
    /// placement in the same undo step. Errors leave the document unchanged.
    pub fn paste_pixels(&mut self, pixels: &PixelStore, at: (u32, u32)) -> Result<(), Error> {
        self.paste_at(pixels, at, None)
    }

    /// Finishes any floating pixels and pastes above the selected layer in one undo step.
    pub fn paste_into_new_layer(
        &mut self,
        pixels: &PixelStore,
        at: (u32, u32),
        name: impl Into<String>,
    ) -> Result<(), Error> {
        self.paste_at(pixels, at, Some(name.into()))
    }

    fn paste_at(
        &mut self,
        pixels: &PixelStore,
        at: (u32, u32),
        new_layer: Option<String>,
    ) -> Result<(), Error> {
        self.reject_live_edit()?;
        if let Some(name) = &new_layer {
            if self.state.layers.len() >= MAX_LAYERS {
                return Err(Error::LayerLimit);
            }
            if !crate::project::valid_layer_name(name) {
                return Err(Error::InvalidLayerName);
            }
        }
        let (origin, source) = self.paste_source(pixels, at)?;
        let mut next = self.state.clone();
        if let Some(previous) = next.floating.take() {
            let layer = next
                .layers
                .get_mut(previous.layer)
                .ok_or(Error::InvalidLayer)?;
            layer.pixels = Arc::new(previous.finished_layer(&layer.pixels, self.pixel_resampling)?);
        }
        let label = if let Some(name) = new_layer {
            insert_paste_layer(&mut next, name)?;
            HistoryLabel::PasteIntoNewLayer
        } else {
            HistoryLabel::Paste
        };
        let mut floating = Floating::restore(
            next.selected,
            source,
            Arc::new(origin),
            Affine::IDENTITY,
            true,
        )?;
        floating.pasted = true;
        next.selection = Some(Arc::clone(&floating.origin));
        next.floating = Some(Arc::new(floating));
        self.history.checkpoint(&self.state, &next, label)?;
        self.state = next;
        Ok(())
    }

    fn paste_source(
        &self,
        pixels: &PixelStore,
        at: (u32, u32),
    ) -> Result<(Selection, PixelStore), Error> {
        let (width, height) = (pixels.width(), pixels.height());
        let canvas = (self.width(), self.height());
        if pixels.is_empty() {
            return Err(Error::InvalidDimensions);
        }
        if width > canvas.0 || height > canvas.1 {
            return Err(Error::PasteTooLarge { width, height });
        }
        if at.0 > canvas.0 - width || at.1 > canvas.1 - height {
            return Err(Error::InvalidDimensions);
        }
        let origin = Selection::combine(
            None,
            SelectionShape::Rect {
                x: f64::from(at.0),
                y: f64::from(at.1),
                width: f64::from(width),
                height: f64::from(height),
            },
            CombineMode::Replace,
            canvas,
        )?
        .ok_or(Error::InvalidShape)?;
        let mut source = PixelStore::new(canvas.0, canvas.1, Color::TRANSPARENT);
        for y in 0..height {
            for x in 0..width {
                source.set(at.0 + x, at.1 + y, pixels.get(x, y))?;
            }
        }
        Ok((origin, source))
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
        let pixels = Arc::new(floating.finished_layer(&layer.pixels, self.pixel_resampling)?);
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
        let (left, top, right, bottom) =
            transformed_rect(&floating.transform, (left, top, right, bottom));
        Some((
            saturating_i64(left.floor()),
            saturating_i64(top.floor()),
            saturating_u32(right.ceil() - left.floor()),
            saturating_u32(bottom.ceil() - top.floor()),
        ))
    }

    /// Maps the unit square onto the unclipped floating frame, including its live preview.
    pub fn floating_frame(&self) -> Option<Affine> {
        let floating = match &self.active {
            Some(ActiveEdit::MovePixels { preview, .. }) => preview,
            _ => self.state.floating.as_ref()?,
        };
        let (left, top, right, bottom) = floating.origin.bounds();
        Some(
            Affine::scale(f64::from(right - left), f64::from(bottom - top))
                .then(&Affine::translate(f64::from(left), f64::from(top)))
                .then(&floating.transform),
        )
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
        self.update_pixel_drag_transform(Affine::translate(dx, dy))
    }

    /// Replaces the preview transform relative to the start of the drag.
    pub fn update_pixel_drag_transform(&mut self, transform: Affine) -> Result<(), Error> {
        let Some(ActiveEdit::MovePixels { base, preview }) = &mut self.active else {
            return Err(Error::NoActivePixelDrag);
        };
        Floating::placement_inverse(&transform)?;
        *preview = Arc::new(base.transformed(transform)?);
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
