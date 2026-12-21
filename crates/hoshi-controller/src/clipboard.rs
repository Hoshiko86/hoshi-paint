use crate::{Controller, ControllerError};
use hoshi_core::{CopySource, PixelStore};

impl Controller {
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
