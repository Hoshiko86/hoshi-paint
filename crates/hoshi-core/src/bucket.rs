use std::sync::Arc;

use crate::{
    Color, Document, Error, FloodMode, FloodSampling, HistoryLabel, Tolerance, ToleranceAlpha,
    clip::clip_color, flood,
};

impl Document {
    /// Paints the seed region over the active layer, clipped to the current selection.
    /// Returns false without finishing floating pixels if the paint changes nothing.
    pub fn paint_bucket(
        &mut self,
        seed: (u32, u32),
        color: Color,
        tolerance: Tolerance,
        mode: FloodMode,
        alpha: ToleranceAlpha,
        sampling: FloodSampling,
    ) -> Result<bool, flood::Error> {
        let region = self.flood_region(seed, tolerance, mode, alpha, sampling)?;
        if color.a == 0 {
            return Ok(false);
        }
        let Some((left, top, right, bottom)) = region.covered_bounds() else {
            return Ok(false);
        };
        let (x0, y0, x1, y1) = self
            .selection_bounds()
            .unwrap_or((left, top, right, bottom));
        let clip = self.build_preview_clip()?;

        // Stage both edits so undo restores the floating placement in one step.
        let mut next = self.state.clone();
        if let Some(floating) = next.floating.take() {
            let layer = next
                .layers
                .get_mut(floating.layer)
                .ok_or(Error::InvalidLayer)?;
            layer.pixels = Arc::new(floating.finished_layer(&layer.pixels, self.pixel_resampling)?);
        }
        let layer = next
            .layers
            .get_mut(next.selected)
            .ok_or(Error::InvalidLayer)?;
        let pixels = Arc::make_mut(&mut layer.pixels);
        let mut changed = false;
        for y in top.max(y0)..bottom.min(y1) {
            for x in left.max(x0)..right.min(x1) {
                if region.get(x, y) == 0 {
                    continue;
                }
                let before = pixels.get(x, y);
                let painted = color.over(before, 255);
                let coverage = clip.as_ref().map_or(255, |mask| mask.get(x, y));
                let after = clip_color(before, painted, coverage);
                if after != before {
                    pixels.set(x, y, after)?;
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(false);
        }
        drop(region);
        drop(clip);
        self.history
            .checkpoint(&self.state, &next, HistoryLabel::PaintBucket)?;
        self.state = next;
        Ok(true)
    }
}
