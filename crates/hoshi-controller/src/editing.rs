//! Shared selection editing: hit testing, gestures, pivots and color roles.
//!
//! This module edits a generic frame. Shape rasterization lives in hoshi-core;
//! native pointer/key events are translated by the UI adapter.
use super::tools::{
    PointerInput, ToolState,
    line_curve::LineCurveTool,
    move_pixels::{MovePixelsTool, MoveTarget, PixelGesture},
    select::SelectTool,
    shapes::ShapeGesture,
};
use super::{ActiveDrag, Controller, ControllerError, InputModifiers};
use hoshi_core::ShapeKind;
use hoshi_core::geometry::Point;
#[derive(Clone, Copy, Default)]
pub(super) struct EditState {
    pub pivot: Option<Point>,
    pub pixel_pivot: Option<Point>,
    pub secondary_colors: bool,
    pub numeric_ratio: Option<(u32, u32)>,
}
#[derive(Clone, Copy)]
pub(super) enum Gesture {
    Sample,
}
impl Controller {
    pub fn aspect_lock(&self) -> bool {
        self.modifiers.shift
    }
    pub fn set_aspect_lock(&mut self, shift: bool) -> Result<(), ControllerError> {
        self.set_input_modifiers(InputModifiers {
            shift,
            ..self.modifiers
        })
    }
    pub fn set_input_modifiers(
        &mut self,
        modifiers: InputModifiers,
    ) -> Result<(), ControllerError> {
        if modifiers == self.modifiers {
            return Ok(());
        }
        self.modifiers = modifiers;
        let refresh = matches!(
            self.drag,
            Some(ActiveDrag::Tool {
                state: ToolState::LineCurve(LineCurveTool::Draw { .. }) | ToolState::Gradient(_),
                ..
            })
        ) || matches!(
            self.shape_gesture().copied(),
            Some(
                ShapeGesture::Resize { .. }
                    | ShapeGesture::Rotate { .. }
                    | ShapeGesture::CreateShape { .. }
            )
        ) || matches!(
            self.move_pixels_gesture(),
            Some(PixelGesture::Resize(_) | PixelGesture::Rotate)
        ) || self.rectangle_select_gesture().is_some();
        if refresh && let Some((x, y)) = self.last_pointer {
            self.pointer_move(x, y)?;
        }
        Ok(())
    }
    /// Shape kind selected for the next drawing gesture.
    pub fn shape_kind(&self) -> ShapeKind {
        self.shape_kind
    }
    pub fn set_shape_kind(&mut self, kind: ShapeKind) -> Result<(), ControllerError> {
        if let Some(mut shape) = self.document.active_shape() {
            shape.kind = kind;
            self.document.adjust_shape(shape)?;
            if let Some(ActiveDrag::Tool {
                state: ToolState::Shapes(tool),
                ..
            }) = &mut self.drag
            {
                tool.set_kind(kind);
            }
        }
        self.shape_kind = kind;
        Ok(())
    }

    /// Corner radius in document pixels for the next shape.
    pub fn corner_radius(&self) -> f64 {
        self.corner_radius
    }

    /// Adjusts the preview and future shapes, capping finite nonnegative radii at 1000 px.
    pub fn set_corner_radius(&mut self, radius: f64) -> Result<(), ControllerError> {
        if !radius.is_finite() || radius < 0.0 {
            return Err(ControllerError::InvalidInput);
        }
        let radius = radius.min(1000.0);
        if let Some(mut shape) = self.document.active_shape() {
            shape.corner_radius = radius;
            self.document.adjust_shape(shape)?;
            if let Some(ActiveDrag::Tool {
                state: ToolState::Shapes(tool),
                ..
            }) = &mut self.drag
            {
                tool.set_corner_radius(radius);
            }
        }
        self.corner_radius = radius;
        Ok(())
    }

    pub(super) fn move_pixels_gesture(&self) -> Option<PixelGesture> {
        match &self.drag {
            Some(ActiveDrag::Tool {
                state: ToolState::MovePixels(tool),
                ..
            }) => Some(tool.gesture),
            _ => None,
        }
    }

    /// Returns the active selection drag for preview and cancellation.
    pub(super) fn rectangle_select_gesture(&self) -> Option<&SelectTool> {
        match &self.drag {
            Some(ActiveDrag::Tool {
                state: ToolState::Select(tool),
                ..
            }) => Some(tool),
            _ => None,
        }
    }

    pub(super) fn finish_selection_drag(&mut self) -> Result<bool, ControllerError> {
        if let Some(ActiveDrag::Tool {
            state: ToolState::Select(tool),
            ..
        }) = &self.drag
        {
            let generation = self.document.history_generation();
            tool.finish(&mut self.document)?;
            self.clear_gesture();
            return Ok(self.document.history_generation() != generation);
        }
        Ok(false)
    }

    pub(super) fn prepare_move(&mut self, target: MoveTarget) -> Result<(), ControllerError> {
        if target == MoveTarget::Selection && self.document.has_floating() && self.has_selection() {
            self.finish_moving_pixels()?;
        } else {
            self.end_move_pixels_drag()?;
        }
        Ok(())
    }

    pub(super) fn begin_move_pixels(
        &mut self,
        target: MoveTarget,
        p: PointerInput,
        gesture: PixelGesture,
    ) -> Result<(), ControllerError> {
        let Some(frame) = target.frame(&self.document) else {
            return Ok(());
        };
        if !matches!(gesture, PixelGesture::Pivot) {
            self.document.commit_shape()?;
        }
        let tool = MovePixelsTool::new(target, gesture, frame, self.edit_state.pixel_pivot);
        self.begin_tool(ToolState::MovePixels(tool), p, false)
    }
}
