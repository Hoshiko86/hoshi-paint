use crate::{Controller, ControllerError, MAX_LAYER_NAME_CHARS};
use hoshi_core::{Document, Error, MAX_LAYERS, PixelStore};

fn validate_layer_name(name: &str) -> Result<(), ControllerError> {
    if name.trim().is_empty()
        || name.chars().take(MAX_LAYER_NAME_CHARS + 1).count() > MAX_LAYER_NAME_CHARS
    {
        return Err(ControllerError::InvalidLayerName);
    }
    Ok(())
}

impl Controller {
    /// Selects a layer (0 = bottom), committing the live edit; the current layer is a no-op.
    pub fn select_layer(&mut self, layer: usize) -> Result<(), ControllerError> {
        if layer >= self.document.layers().len() {
            return Err(Error::InvalidLayer.into());
        }
        if layer == self.document.selected_layer() {
            return Ok(());
        }
        self.commit()?;
        self.document.select_layer(layer)?;
        Ok(())
    }

    /// Adds and selects a transparent layer above the selected layer.
    /// Invalid names and the layer limit fail before commit.
    pub fn add_layer(&mut self, name: &str) -> Result<usize, ControllerError> {
        validate_layer_name(name)?;
        if self.document.layers().len() >= MAX_LAYERS {
            return Err(Error::LayerLimit.into());
        }
        self.commit()?;
        Ok(self.document.add_layer(name)?)
    }

    /// Commits live edits and imports an image above the selected layer at the top left.
    pub fn import_layer(&mut self, pixels: &PixelStore, name: &str) -> Result<(), ControllerError> {
        validate_layer_name(name)?;
        if self.document.layers().len() >= MAX_LAYERS {
            return Err(Error::LayerLimit.into());
        }
        Document::validate_image_size(pixels.width(), pixels.height())?;
        Document::validate_image_size(
            self.document.width().max(pixels.width()),
            self.document.height().max(pixels.height()),
        )?;
        self.composite_cache.get_mut().clear();
        self.end_move_pixels_drag()?;
        // finish_edit would publish floating pixels before core can stage them
        // with the import, discarding redo even if the import fails.
        if self.has_floating() {
            self.clear_gesture();
            self.pick = None;
        } else {
            self.finish_edit()?;
        }
        self.document.import_layer(pixels, name)?;
        self.edit_state.pixel_pivot = None;
        self.composite_cache.get_mut().sync_size(&self.document);
        Ok(())
    }

    /// Duplicates the selected layer above the original and selects the copy.
    /// Invalid names and the layer limit fail before commit.
    pub fn duplicate_layer(&mut self, name: &str) -> Result<usize, ControllerError> {
        validate_layer_name(name)?;
        if self.document.layers().len() >= MAX_LAYERS {
            return Err(Error::LayerLimit.into());
        }
        self.commit()?;
        Ok(self
            .document
            .duplicate_layer(self.document.selected_layer(), name)?)
    }

    /// Deletes the selected layer after committing; the last layer cannot be deleted.
    pub fn delete_layer(&mut self) -> Result<(), ControllerError> {
        if self.document.layers().len() == 1 {
            return Err(Error::LastLayer.into());
        }
        self.commit()?;
        self.document.delete_layer(self.document.selected_layer())?;
        Ok(())
    }

    /// Returns whether the selected layer has a neighbor below it.
    pub fn can_merge_layer_down(&self) -> bool {
        self.document.selected_layer() > 0
    }

    /// Commits the live edit and merges down, or returns false at the bottom.
    pub fn merge_layer_down(&mut self) -> Result<bool, ControllerError> {
        if !self.can_merge_layer_down() {
            return Ok(false);
        }
        self.commit()?;
        self.document
            .merge_layer_down(self.document.selected_layer())?;
        Ok(true)
    }

    /// Selects the top layer, committing a live edit when changing layers.
    pub fn select_top_layer(&mut self) -> Result<(), ControllerError> {
        self.select_layer(self.document.layers().len() - 1)
    }

    /// Selects the bottom layer, committing a live edit when changing layers.
    pub fn select_bottom_layer(&mut self) -> Result<(), ControllerError> {
        self.select_layer(0)
    }

    /// Moves the selected layer to the top after committing any live edit.
    pub fn move_layer_to_top(&mut self) -> Result<(), ControllerError> {
        self.move_selected_layer(self.document.layers().len() - 1)
    }

    /// Moves the selected layer to the bottom after committing any live edit.
    pub fn move_layer_to_bottom(&mut self) -> Result<(), ControllerError> {
        self.move_selected_layer(0)
    }

    fn move_selected_layer(&mut self, to: usize) -> Result<(), ControllerError> {
        self.move_layer(self.document.selected_layer(), to)
    }

    /// Validates both indices before committing and selects the moved layer.
    pub fn move_layer(&mut self, from: usize, to: usize) -> Result<(), ControllerError> {
        let count = self.document.layers().len();
        if from >= count || to >= count {
            return Err(Error::InvalidLayer.into());
        }
        if from == to {
            return Ok(());
        }
        self.commit()?;
        self.document.move_layer(from, to)?;
        self.document.select_layer(to)?;
        Ok(())
    }

    /// Moves the selected layer one step up, committing first; the top layer is a no-op.
    pub fn move_layer_up(&mut self) -> Result<(), ControllerError> {
        let layer = self.document.selected_layer();
        self.move_selected_layer((layer + 1).min(self.document.layers().len() - 1))
    }

    /// Moves the selected layer one step down, committing first; the bottom layer is a no-op.
    pub fn move_layer_down(&mut self) -> Result<(), ControllerError> {
        let layer = self.document.selected_layer();
        self.move_selected_layer(layer.saturating_sub(1))
    }

    /// Sets visibility without selecting the layer; invalid indices fail before commit, unchanged is a no-op.
    pub fn set_layer_visible(
        &mut self,
        layer: usize,
        visible: bool,
    ) -> Result<(), ControllerError> {
        let opacity = self
            .document
            .layers()
            .get(layer)
            .ok_or(Error::InvalidLayer)?
            .opacity();
        self.set_layer_properties(layer, visible, opacity)
    }

    /// Sets visibility and opacity in one history entry after commit; unchanged values are a no-op.
    pub fn set_layer_properties(
        &mut self,
        layer: usize,
        visible: bool,
        opacity: u8,
    ) -> Result<(), ControllerError> {
        let current = self
            .document
            .layers()
            .get(layer)
            .ok_or(Error::InvalidLayer)?;
        if current.visible() == visible && current.opacity() == opacity {
            return Ok(());
        }
        self.commit()?;
        self.document
            .set_layer_properties(layer, visible, opacity)?;
        Ok(())
    }

    pub fn rename_layer(&mut self, name: &str) -> Result<(), ControllerError> {
        // Validate before committing an active shape or allocating a new name.
        validate_layer_name(name)?;
        self.commit()?;
        self.document
            .rename_layer(self.document.selected_layer(), name)?;
        Ok(())
    }
}
