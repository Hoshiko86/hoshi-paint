use super::{
    Color, ColorSlot, ColorState, Controller, ControllerError, ShapeMode, ShapeSettings,
    ToolSettings, convert,
};

impl Controller {
    pub fn primary_color(&self) -> Color {
        self.colors.primary
    }
    pub fn selected_color(&self) -> Color {
        self.colors.selected()
    }
    pub fn color_slot(&self) -> ColorSlot {
        self.colors.slot
    }
    pub fn secondary_color(&self) -> Color {
        self.colors.secondary
    }
    pub fn shape_mode(&self) -> ShapeMode {
        self.settings.shape.mode
    }
    pub fn stroke_width(&self) -> u32 {
        convert::saturating_u32(self.settings.brush.width.get().ceil())
    }
    pub fn set_color_slot(&mut self, target: ColorSlot) {
        self.colors.slot = target;
    }

    pub fn set_shape_mode(&mut self, mode: ShapeMode) -> Result<(), ControllerError> {
        self.set_settings(ToolSettings {
            shape: ShapeSettings {
                mode,
                ..self.settings.shape
            },
            ..self.settings
        })
    }

    /// Integer compatibility adapter; decimal-aware callers use set_stroke_width_pixels.
    pub fn set_stroke_width(&mut self, width: u32) -> Result<(), ControllerError> {
        self.set_stroke_width_pixels(f64::from(width))
    }

    /// Set Primary regardless of which workspace slot is selected.
    pub fn set_primary_color(&mut self, color: Color) -> Result<(), ControllerError> {
        self.set_colors(ColorState {
            primary: color,
            ..self.colors
        })
    }
    pub fn set_secondary_color(&mut self, color: Color) -> Result<(), ControllerError> {
        self.set_colors(ColorState {
            secondary: color,
            ..self.colors
        })
    }
    pub fn swap_colors(&mut self) -> Result<(), ControllerError> {
        self.set_colors(self.colors.swapped())
    }
    pub fn reset_colors(&mut self) -> Result<(), ControllerError> {
        self.set_colors(ColorState {
            slot: self.colors.slot,
            ..ColorState::default()
        })
    }
    /// Color inputs and sampling edit this slot without changing tool semantics.
    pub fn set_selected_color(&mut self, color: Color) -> Result<(), ControllerError> {
        let mut colors = self.colors;
        colors.set_selected(color);
        self.set_colors(colors)
    }

    /// Return the validated shared toolbar values.
    pub fn settings(&self) -> ToolSettings {
        self.settings
    }
    /// Restyle the preview, restoring toolbar values if adjustment fails.
    pub fn set_settings(&mut self, settings: ToolSettings) -> Result<(), ControllerError> {
        let previous = std::mem::replace(&mut self.settings, settings);
        if let Err(error) = self.refresh_preview_style() {
            self.settings = previous;
            return Err(error);
        }
        self.document
            .set_pixel_resampling(settings.pixel_resampling);
        Ok(())
    }
    /// Return the independent workspace color state.
    pub fn colors(&self) -> ColorState {
        self.colors
    }
    /// Recolor the preview, restoring colors if adjustment fails.
    pub fn set_colors(&mut self, colors: ColorState) -> Result<(), ControllerError> {
        let previous = std::mem::replace(&mut self.colors, colors);
        if let Err(error) = self.refresh_preview_style() {
            self.colors = previous;
            return Err(error);
        }
        Ok(())
    }
}
