use crate::{Controller, ControllerError, Tool};
use hoshi_core::{CopySource, PixelStore, convert};

impl Controller {
    /// Pastes at the top-left of the visible canvas, keeping the image within bounds.
    pub fn paste(&mut self, pixels: &PixelStore) -> Result<(), ControllerError> {
        self.finish_stroke()?;
        self.finish_selection_drag()?;
        self.document.commit_line()?;
        self.document.commit_shape()?;

        // When the canvas origin is visible, both viewport coordinates clamp to zero.
        let (x, y) = self.viewport.to_document(0., 0.);
        let max_x = self.document.width().saturating_sub(pixels.width());
        let max_y = self.document.height().saturating_sub(pixels.height());
        let at = (
            convert::saturating_u32(x.floor()).min(max_x),
            convert::saturating_u32(y.floor()).min(max_y),
        );
        self.document.paste_pixels(pixels, at)?;
        self.clear_gesture();
        self.pick = None;
        self.edit_state = Default::default();
        self.set_tool(Tool::MovePixels)
    }

    /// Finishes live edits and copies the selection or the entire active layer.
    pub fn copy(&mut self) -> Result<PixelStore, ControllerError> {
        self.finish_edit()?;
        Ok(self.document.copy_pixels(CopySource::Layer)?)
    }

    /// Finishes live edits and copies the selection or canvas from the visible composite.
    pub fn copy_flattened(&mut self) -> Result<PixelStore, ControllerError> {
        self.finish_edit()?;
        Ok(self.document.copy_pixels(CopySource::Flattened)?)
    }

    /// Copies the active layer's selected pixels before clearing them to transparent white.
    pub fn cut(&mut self) -> Result<PixelStore, ControllerError> {
        let pixels = self.copy()?;
        self.document.cut_selection()?;
        Ok(pixels)
    }
}
