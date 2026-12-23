use crate::{Controller, ControllerError, Tool};
use hoshi_core::{CopySource, PixelStore};

impl Controller {
    /// Finishes live edits and switches to Move Pixels after pasting at the canvas origin.
    pub fn paste(&mut self, pixels: &PixelStore) -> Result<(), ControllerError> {
        self.finish_edit()?;
        self.document.paste_pixels(pixels, (0, 0))?;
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
