use std::sync::Arc;

use crate::{Color, Document, Error, HistoryLabel, PixelStore, State, clip::clip_color};

impl Document {
    /// Erases selected pixels (or the entire active layer) to transparent black and deselects.
    pub fn erase_selection(&mut self) -> Result<bool, Error> {
        self.replace_selected_pixels(Color::TRANSPARENT, HistoryLabel::EraseSelection)
    }

    /// Fills selected pixels (or the entire active layer) without changing the selection.
    pub fn fill_selection(&mut self, color: Color) -> Result<bool, Error> {
        self.replace_selected_pixels(color, HistoryLabel::FillSelection)
    }

    /// Clears selected pixels (or the entire active layer) to transparent white and deselects.
    pub fn cut_selection(&mut self) -> Result<bool, Error> {
        self.replace_selected_pixels(Color::rgba(255, 255, 255, 0), HistoryLabel::Cut)
    }

    fn replace_selected_pixels(
        &mut self,
        color: Color,
        label: HistoryLabel,
    ) -> Result<bool, Error> {
        self.edit_selection(label, |doc, next| {
            let layer = next
                .layers
                .get_mut(next.selected)
                .ok_or(Error::InvalidLayer)?;
            let mask = doc.build_preview_clip()?;
            let fill = PixelStore::new(next.width, next.height, color);
            layer.pixels = Arc::new(doc.clip_to_selection(&layer.pixels, fill, mask.as_ref())?);
            if label != HistoryLabel::FillSelection {
                next.selection = None;
            }
            Ok(())
        })
    }

    /// Crops all layers to the selection, clearing uncovered pixels and deselecting.
    /// Returns false when there is no selection or its bounds are empty.
    pub fn crop_to_selection(&mut self) -> Result<bool, Error> {
        let Some((left, top, right, bottom)) = self.selection_bounds() else {
            return Ok(false);
        };
        if right <= left || bottom <= top {
            return Ok(false);
        }
        self.edit_selection(HistoryLabel::CropToSelection, |doc, next| {
            next.selection = None;
            // A full-canvas rectangle only needs to be deselected.
            let Some(mask) = doc.build_preview_clip()? else {
                return Ok(());
            };
            next.width = right - left;
            next.height = bottom - top;
            for layer in &mut next.layers {
                let mut pixels =
                    PixelStore::new(next.width, next.height, layer.pixels.background());
                for y in top..bottom {
                    for x in left..right {
                        let source = layer.pixels.get(x, y);
                        let color = clip_color(Color::TRANSPARENT, source, mask.get(x, y));
                        pixels.set(x - left, y - top, color)?;
                    }
                }
                layer.pixels = Arc::new(pixels);
            }
            Ok(())
        })
    }

    fn edit_selection(
        &mut self,
        label: HistoryLabel,
        edit: impl FnOnce(&Self, &mut State) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        self.editable(self.selected_layer())?;
        // Stage a pending Finish Pixels entry so a failed edit preserves floating pixels and redo.
        let mut next = self.state.clone();
        let finished = if let Some(floating) = next.floating.take() {
            let layer = next
                .layers
                .get_mut(floating.layer)
                .ok_or(Error::InvalidLayer)?;
            layer.pixels = Arc::new(floating.finished_layer(&layer.pixels, self.pixel_resampling)?);
            Some(next.clone())
        } else {
            None
        };
        edit(self, &mut next)?;
        if &next == finished.as_ref().unwrap_or(&self.state) {
            return Ok(false);
        }
        self.history.checkpoint_with_finished_pixels(
            &self.state,
            finished.as_ref(),
            &next,
            label,
        )?;
        self.state = next;
        Ok(true)
    }
}
