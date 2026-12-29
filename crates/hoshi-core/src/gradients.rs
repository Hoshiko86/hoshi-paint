use std::sync::Arc;

use crate::active_edit::{ActiveEdit, ActiveGradient};
use crate::{
    Color, Document, Error, Gradient, HistoryLabel, MemoryReservation, PixelStore, TILE_SIZE,
};

impl ActiveGradient {
    /// Applies selection coverage before the gradient's single quantization step.
    pub(crate) fn render_pixel(&self, x: u32, y: u32, stored: Color) -> Color {
        let coverage = self
            .preview_clip
            .as_ref()
            .map_or(255, |mask| mask.get(x, y));
        self.gradient
            .render_pixel(x, y, stored, f64::from(coverage) / 255.0)
    }

    fn render(&self, source: &PixelStore) -> Result<PixelStore, Error> {
        if let Some(mask) = &self.preview_clip {
            self.render_tiles(source, || mask.stored_tiles().map(|(position, _)| position))
        } else {
            self.render_tiles(source, || {
                (0..source.height().div_ceil(TILE_SIZE))
                    .flat_map(|ty| (0..source.width().div_ceil(TILE_SIZE)).map(move |tx| (tx, ty)))
            })
        }
    }

    fn render_tiles<I: Iterator<Item = (u32, u32)>>(
        &self,
        source: &PixelStore,
        positions: impl Fn() -> I,
    ) -> Result<PixelStore, Error> {
        let tiles = || {
            positions().map(|(tx, ty)| {
                let (x, y) = (tx * TILE_SIZE, ty * TILE_SIZE);
                (
                    x..(x + TILE_SIZE).min(source.width()),
                    y..(y + TILE_SIZE).min(source.height()),
                )
            })
        };
        // Preflight all copy-on-write tiles. PixelStore reserves each actual allocation.
        let bytes = tiles()
            .map(|(xs, ys)| u64::from(xs.end - xs.start) * u64::from(ys.end - ys.start) * 4)
            .sum();
        drop(MemoryReservation::new(bytes)?);

        // Stage changes in a copy-on-write store so failed writes leave the layer intact.
        let mut pixels = source.clone();
        for (xs, ys) in tiles() {
            for y in ys {
                for x in xs.clone() {
                    let stored = source.get(x, y);
                    let color = self.render_pixel(x, y, stored);
                    if color != stored {
                        pixels.set(x, y, color)?;
                    }
                }
            }
        }
        Ok(pixels)
    }
}

fn validate_endpoints(gradient: &Gradient) -> Result<(), Error> {
    for point in [gradient.start, gradient.end] {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(Error::InvalidShape);
        }
    }
    Ok(())
}

impl Document {
    /// Starts a gradient preview, including a zero-length drag on press.
    pub fn begin_gradient(&mut self, gradient: Gradient) -> Result<(), Error> {
        self.reject_active_stroke()?;
        validate_endpoints(&gradient)?;
        let revision = crate::pixels::next_tile_id()?;
        let preview_clip = self.prepare_preview()?;
        self.active = Some(ActiveEdit::Gradient(ActiveGradient {
            gradient,
            revision,
            preview_clip,
        }));
        Ok(())
    }

    /// Updates the gradient without changing its selection clip.
    pub fn adjust_gradient(&mut self, gradient: Gradient) -> Result<(), Error> {
        let Some(ActiveEdit::Gradient(active)) = &mut self.active else {
            return Err(Error::NoActiveShape);
        };
        validate_endpoints(&gradient)?;
        if active.gradient != gradient {
            active.revision = crate::pixels::next_tile_id()?;
            active.gradient = gradient;
        }
        Ok(())
    }

    /// Discards only a gradient preview, leaving committed pixels untouched.
    pub fn cancel_gradient(&mut self) {
        if matches!(self.active, Some(ActiveEdit::Gradient(_))) {
            self.active = None;
        }
    }

    /// Commits one history step if pixels changed, retaining the preview on error.
    pub fn commit_gradient(&mut self) -> Result<bool, Error> {
        let changed = self.commit_gradient_pixels()?;
        self.cancel_gradient();
        Ok(changed)
    }

    /// Paints the gradient while keeping its clip available for the next preview.
    pub(crate) fn commit_gradient_pixels(&mut self) -> Result<bool, Error> {
        let Some(ActiveEdit::Gradient(active)) = &self.active else {
            return Ok(false);
        };
        if active.gradient.start == active.gradient.end {
            return Ok(false);
        }
        let selected = self.state.selected;
        let source = self
            .state
            .layers
            .get(selected)
            .ok_or(Error::InvalidLayer)?
            .pixels();
        let pixels = active.render(source)?;
        if pixels == *source {
            return Ok(false);
        }
        let before = self.state.clone();
        self.state
            .layers
            .get_mut(selected)
            .ok_or(Error::InvalidLayer)?
            .pixels = Arc::new(pixels);
        self.checkpoint(before, HistoryLabel::Gradient)?;
        Ok(true)
    }
}
