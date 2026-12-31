use crate::{Anchor, Color, Controller, ControllerError, MAX_LAYER_NAME_CHARS, Tool};
use hoshi_core::{CopySource, Error, MAX_LAYERS, PixelStore, convert};

impl Controller {
    /// Pastes at the top-left of the visible canvas, keeping the image within bounds.
    pub fn paste(&mut self, pixels: &PixelStore) -> Result<(), ControllerError> {
        self.paste_at_visible_corner(pixels, None)
    }

    /// Pastes normally if the image fits, otherwise grows the canvas in a separate
    /// undo step and places the floating pixels at the document origin.
    pub fn paste_expanding_canvas(&mut self, pixels: &PixelStore) -> Result<(), ControllerError> {
        let (width, height) = (self.document.width(), self.document.height());
        if pixels.width() <= width && pixels.height() <= height {
            return self.paste(pixels);
        }

        // resize_canvas validates the target before finishing live edits.
        self.resize_canvas(
            width.max(pixels.width()),
            height.max(pixels.height()),
            Anchor { column: 0, row: 0 },
            Color::TRANSPARENT,
        )?;
        if let Err(error) = self.document.paste_pixels(pixels, (0, 0)) {
            self.undo()?;
            return Err(error.into());
        }
        self.set_tool(Tool::MovePixels)
    }

    /// Pastes floating pixels on a new layer above the selection and activates Move Pixels.
    pub fn paste_into_new_layer(
        &mut self,
        pixels: &PixelStore,
        name: &str,
    ) -> Result<(), ControllerError> {
        // Match add_layer before finishing a preview can discard redo history.
        if name.trim().is_empty()
            || name.chars().take(MAX_LAYER_NAME_CHARS + 1).count() > MAX_LAYER_NAME_CHARS
        {
            return Err(ControllerError::InvalidLayerName);
        }
        if self.document.layers().len() >= MAX_LAYERS {
            return Err(Error::LayerLimit.into());
        }
        self.paste_at_visible_corner(pixels, Some(name))
    }

    fn paste_at_visible_corner(
        &mut self,
        pixels: &PixelStore,
        new_layer: Option<&str>,
    ) -> Result<(), ControllerError> {
        self.finish_stroke()?;
        self.finish_selection_drag()?;
        self.document.commit_line()?;
        self.document.commit_shape()?;
        self.document.commit_gradient()?;
        self.clear_gesture();
        self.pick = None;
        self.edit_state = Default::default();

        // When the canvas origin is visible, both viewport coordinates clamp to zero.
        let (x, y) = self.viewport.to_document(0., 0.);
        let max_x = self.document.width().saturating_sub(pixels.width());
        let max_y = self.document.height().saturating_sub(pixels.height());
        let at = (
            convert::saturating_u32(x.floor()).min(max_x),
            convert::saturating_u32(y.floor()).min(max_y),
        );
        match new_layer {
            Some(name) => self.document.paste_into_new_layer(pixels, at, name)?,
            None => self.document.paste_pixels(pixels, at)?,
        }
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
