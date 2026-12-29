use super::{Controller, ControllerError, ShapeMode, ShapeStyle, Tool};

impl Controller {
    pub fn nudge_shape(&mut self, dx: i32, dy: i32) -> Result<(), ControllerError> {
        let mut shape = self
            .document
            .active_shape()
            .ok_or(ControllerError::NoActiveShape)?;
        shape.x = shape.x.saturating_add(dx);
        shape.y = shape.y.saturating_add(dy);
        self.document.adjust_shape(shape)?;
        self.edit_state.pivot = self
            .edit_state
            .pivot
            .map(|p| p.translated(f64::from(dx), f64::from(dy)));
        Ok(())
    }

    pub fn set_shape_bounds(
        &mut self,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<(), ControllerError> {
        let mut shape = self
            .document
            .active_shape()
            .ok_or(ControllerError::NoActiveShape)?;
        let dx = f64::from(x) - f64::from(shape.x);
        let dy = f64::from(y) - f64::from(shape.y);
        shape.x = x;
        shape.y = y;
        shape.width = width;
        shape.height = height;
        self.document.adjust_shape(shape)?;
        self.edit_state.pivot = self.edit_state.pivot.map(|p| p.translated(dx, dy));
        // Numeric edits replace an unfinished pointer gesture, so its stale
        // drag-start frame cannot overwrite the entered bounds on release.
        self.clear_gesture();
        self.edit_state.numeric_ratio = None;
        Ok(())
    }

    pub fn set_shape_rotation(&mut self, degrees: i32) -> Result<(), ControllerError> {
        let mut shape = self
            .document
            .active_shape()
            .ok_or(ControllerError::NoActiveShape)?;
        shape.rotation_degrees = degrees.rem_euclid(360);
        self.document.adjust_shape(shape)?;
        Ok(())
    }

    pub(super) fn drawing_style(&self) -> ShapeStyle {
        let (primary, secondary) = if self.edit_state.secondary_colors {
            (self.colors.secondary, self.colors.primary)
        } else {
            (self.colors.primary, self.colors.secondary)
        };
        match self.settings.shape.mode {
            ShapeMode::Fill => ShapeStyle::Fill(primary),
            ShapeMode::Outline => ShapeStyle::Outline {
                color: primary,
                width: self.settings.brush.width.get(),
            },
            ShapeMode::Both => ShapeStyle::Both {
                fill: secondary,
                outline: primary,
                width: self.settings.brush.width.get(),
            },
        }
    }

    pub(super) fn refresh_preview_style(&mut self) -> Result<(), ControllerError> {
        if let Some(mut shape) = self.document.active_shape() {
            shape.style = self.drawing_style();
            shape.rendering = self.drawing_render_options();
            self.document.adjust_shape(shape)?;
        } else if let Some(gradient) = self.document.active_gradient() {
            self.document.adjust_gradient(self.gradient_template(
                gradient.start,
                gradient.end,
                self.edit_state.secondary_colors,
            ))?;
        } else if self.tool == Tool::LineCurve {
            self.refresh_line_style()?;
        }
        Ok(())
    }
}
