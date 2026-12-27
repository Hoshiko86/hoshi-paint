use std::sync::Arc;

use crate::active_edit::{ActiveEdit, ActiveLine};
use crate::{Document, Error, HistoryLabel, LineCurve, MemoryReservation, TILE_SIZE};

impl Document {
    /// Starts a line preview after committing any live shape or line.
    pub fn begin_line(&mut self, line: LineCurve) -> Result<(), Error> {
        let bounds = line.bounds().ok_or(Error::InvalidShape)?;
        self.reject_active_stroke()?;
        let revision = crate::pixels::next_tile_id()?;
        let preview_clip = self.prepare_preview()?;
        self.active = Some(ActiveEdit::Line(ActiveLine {
            revision,
            bounds,
            line,
            preview_clip,
        }));
        Ok(())
    }

    /// Replaces the live line without changing its selection clip.
    pub fn adjust_line(&mut self, line: LineCurve) -> Result<(), Error> {
        let active = self.active_line_mut().ok_or(Error::NoActiveShape)?;
        let bounds = line.bounds().ok_or(Error::InvalidShape)?;
        if active.line != line {
            active.revision = crate::pixels::next_tile_id()?;
            active.line = line;
            active.bounds = bounds;
        }
        Ok(())
    }

    /// Discards only a line preview, leaving committed pixels untouched.
    pub fn cancel_line(&mut self) {
        if self.active_line_preview().is_some() {
            self.active = None;
        }
    }

    /// Commits one history step if pixels changed, retaining the preview on error.
    pub fn commit_line(&mut self) -> Result<bool, Error> {
        let changed = self.commit_line_pixels()?;
        self.cancel_line();
        Ok(changed)
    }

    /// Paints the line while keeping its clip available for the next preview.
    pub(crate) fn commit_line_pixels(&mut self) -> Result<bool, Error> {
        let Some(active) = self.active_line_preview() else {
            return Ok(false);
        };
        let Some((left, top, width, height)) = self.live_edit_bounds() else {
            return Ok(false);
        };
        let right = left + width;
        let bottom = top + height;
        // Preflight copy-on-write tiles. PixelStore accounts for actual allocations.
        let span = |start: u32, end: u32, limit: u32| {
            (end.div_ceil(TILE_SIZE) * TILE_SIZE).min(limit) - start / TILE_SIZE * TILE_SIZE
        };
        let bytes = u64::from(span(left, right, self.width()))
            * u64::from(span(top, bottom, self.height()))
            * 4;
        drop(MemoryReservation::new(bytes)?);

        let raster = active.line.prepare().ok_or(Error::InvalidShape)?;
        let source = &self.state.layers[self.state.selected].pixels;
        let mut pixels = (**source).clone();
        for y in top..bottom {
            for x in left..right {
                if let Some(color) = raster.color_at(i64::from(x), i64::from(y)) {
                    let previous = source.get(x, y);
                    let result = color.over(previous, 255);
                    if result != previous {
                        pixels.set(x, y, result)?;
                    }
                }
            }
        }
        let pixels = self.clip_to_selection(source, pixels, active.preview_clip.as_ref())?;
        if pixels == **source {
            return Ok(false);
        }
        let before = self.state.clone();
        self.state.layers[self.state.selected].pixels = Arc::new(pixels);
        self.checkpoint(before, HistoryLabel::LineCurve)?;
        Ok(true)
    }
}
