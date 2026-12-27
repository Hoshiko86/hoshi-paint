use std::sync::Arc;

use super::{Floating, transformed_rect};
use crate::active_edit::ActiveEdit;
use crate::convert::{saturating_i64, saturating_u32};
use crate::geometry::Affine;
use crate::{Document, Error, HistoryLabel, Resampling};

impl Document {
    /// Sets the preview and finish kernel without creating a history entry.
    /// Variants other than Nearest, Bilinear and Bicubic use Bicubic.
    pub fn set_pixel_resampling(&mut self, resampling: Resampling) {
        if self.pixel_resampling != resampling
            && let Some(ActiveEdit::MovePixels { revision, .. }) = &mut self.active
        {
            // This setter is infallible even if the shared ID space is exhausted.
            *revision = crate::pixels::next_tile_id().unwrap_or_else(|_| revision.wrapping_add(1));
        }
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
            revision: crate::pixels::next_tile_id()?,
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
        let Some(ActiveEdit::MovePixels {
            base,
            preview,
            revision,
        }) = &mut self.active
        else {
            return Err(Error::NoActivePixelDrag);
        };
        Floating::placement_inverse(&transform)?;
        let next = base.transformed(transform)?;
        if next.transform != preview.transform {
            *revision = crate::pixels::next_tile_id()?;
            *preview = Arc::new(next);
        }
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
