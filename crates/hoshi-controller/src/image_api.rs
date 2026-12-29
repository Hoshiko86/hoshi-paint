#[cfg(test)]
use super::PreviewImage;
use super::{
    Anchor, Color, Controller, ControllerError, Document, EditState, Error, ImageTransform,
    InputModifiers, LayerTransform, ResizeOptions, Tool,
};
use hoshi_core::PixelStore;

impl Controller {
    /// Refuses saving or exporting until the active effect is applied or canceled.
    pub fn check_save_preview(&self) -> Result<(), ControllerError> {
        if self.document.has_effect_preview() {
            return Err(Error::ActiveEffect.into());
        }
        Ok(())
    }

    pub fn flatten_for_export(&mut self, matte: Option<Color>) -> Result<(), ControllerError> {
        self.check_save_preview()?;
        self.pointer_up()?;
        self.finish_edit()?;
        self.document.flatten_for_save(matte)?;
        Ok(())
    }
    /// Flattens using the current document's staged export pixels.
    /// Finish edits and gestures before staging the pixels.
    pub fn flatten_for_export_with(&mut self, pixels: PixelStore) -> Result<(), ControllerError> {
        self.check_save_preview()?;
        if pixels.width() != self.document.width() || pixels.height() != self.document.height() {
            return Err(Error::InvalidDimensions.into());
        }
        if self.is_dragging()
            || self.document.active_shape().is_some()
            || self.document.active_line().is_some()
            || self.document.active_gradient().is_some()
            || self.document.has_active_stroke()
            || self.has_floating()
        {
            return Err(ControllerError::InvalidInput);
        }
        self.pointer_up()?;
        self.finish_edit()?;
        self.document.flatten_for_save_with(pixels)?;
        Ok(())
    }
    /// Releases derived render data without changing the document.
    pub fn release_caches(&mut self) {
        self.composite_cache.get_mut().clear();
    }

    pub fn replace_document(&mut self, mut document: Document) {
        self.clear_gesture();
        document.set_pixel_resampling(self.settings.pixel_resampling);
        self.release_caches();
        self.document = document;
        self.pick = None;
        self.last_pointer = None;
        self.modifiers = InputModifiers::default();
        self.tool = Tool::Rectangle;
        self.previous_tool = Tool::Rectangle;
        self.edit_state = EditState::default();
        self.reset_view();
    }
    pub fn new_image(
        &mut self,
        width: u32,
        height: u32,
        resolution: f64,
        background: Color,
    ) -> Result<(), ControllerError> {
        let document = Document::new_with_background(width, height, resolution, background)?;
        self.replace_document(document);
        Ok(())
    }
    pub fn resize_image(
        &mut self,
        width: u32,
        height: u32,
        resolution: f64,
        options: impl Into<ResizeOptions>,
    ) -> Result<(), ControllerError> {
        Document::validate_image_size(width, height)?;
        Document::validate_resolution(resolution)?;
        self.pointer_up()?;
        self.finish_edit()?;
        self.document
            .resize_image(width, height, resolution, options)?;
        self.composite_cache.get_mut().sync_size(&self.document);
        Ok(())
    }
    pub fn resize_canvas(
        &mut self,
        width: u32,
        height: u32,
        anchor: Anchor,
        fill: Color,
    ) -> Result<(), ControllerError> {
        Document::validate_image_size(width, height)?;
        if anchor.column > 2 || anchor.row > 2 {
            return Err(Error::InvalidDimensions.into());
        }
        self.pointer_up()?;
        self.finish_edit()?;
        self.document.resize_canvas(width, height, anchor, fill)?;
        self.composite_cache.get_mut().sync_size(&self.document);
        Ok(())
    }
    pub fn transform_image(&mut self, transform: ImageTransform) -> Result<(), ControllerError> {
        self.pointer_up()?;
        self.finish_edit()?;
        self.document.transform_image(transform)?;
        self.composite_cache.get_mut().sync_size(&self.document);
        Ok(())
    }
    /// Finish pending edits before transforming the active layer.
    pub fn transform_layer(&mut self, transform: LayerTransform) -> Result<(), ControllerError> {
        self.pointer_up()?;
        self.finish_edit()?;
        self.document.transform_layer(transform)?;
        Ok(())
    }
    pub fn flatten(&mut self) -> Result<(), ControllerError> {
        let layers = self.document.layers();
        if layers.len() == 1 && layers[0].visible() && layers[0].opacity() == 255 {
            return Ok(());
        }
        self.pointer_up()?;
        self.finish_edit()?;
        self.document.flatten()?;
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn release_caches_returns_memory_and_preserves_pixels() {
    use hoshi_core::memory_usage;

    // Isolate the process-wide memory counter from parallel tests.
    if std::env::var_os("HOSHI_RELEASE_CHILD").is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "image_api::release_caches_returns_memory_and_preserves_pixels"
                ])
                .env("HOSHI_RELEASE_CHILD", "1")
                .status()
                .unwrap()
                .success()
        );
        return;
    }

    let mut controller = Controller::new(300, 200).unwrap();
    let baseline = memory_usage();
    let before = controller.cached_document_into::<PreviewImage>();
    assert!(memory_usage() > baseline);
    controller.release_caches();
    assert_eq!(memory_usage(), baseline);
    assert_eq!(
        controller.cached_document_into::<PreviewImage>().rgba,
        before.rgba
    );
}

#[cfg(test)]
#[test]
fn staged_export_rejection_preserves_edit_pixels_and_history() {
    let mut controller = Controller::new(32, 32).unwrap();
    let before = controller.document().flattened_pixels(None).unwrap();
    let generation = controller.document().history_generation();
    controller.pointer_down(4., 4.).unwrap();
    controller.pointer_move(24., 24.).unwrap();
    controller.pointer_up().unwrap();
    let rectangle = controller.document().active_shape().unwrap();

    for (pixels, error) in [
        (before.clone(), ControllerError::InvalidInput),
        (
            PixelStore::new(32, 31, Color::TRANSPARENT),
            ControllerError::Core(Error::InvalidDimensions),
        ),
    ] {
        assert_eq!(controller.flatten_for_export_with(pixels), Err(error));
        let document = controller.document();
        assert_eq!(document.active_shape(), Some(rectangle));
        assert_eq!(document.layers()[0].pixels(), &before);
        assert_eq!(document.history_generation(), generation);
    }
}
