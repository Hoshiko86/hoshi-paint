//! Narrow tool capabilities and behavior, introduced one tool at a time.
pub(crate) mod color_picker;
pub(crate) mod settings;
use super::{ControllerError, InputModifiers, Viewport};
use hoshi_core::{Document, Pressure, Shape, geometry::Point};

/// Pointer position in logical view pixels (same units as Controller::pointer_move).
#[derive(Clone, Copy, Debug)]
pub(crate) struct PointerInput {
    pub x: f64,
    pub y: f64,
    /// Full pressure for input devices without pressure samples.
    pub pressure: Pressure,
}

/// Narrow capabilities a tool may touch (ADR 0003 §2).
pub(crate) struct ToolCx<'a> {
    pub viewport: &'a mut Viewport,
    /// Current modifier snapshot, refreshed for every tool call.
    pub modifiers: InputModifiers,
    /// Document-space rotation pivot owned by the active edit.
    pub pivot: &'a mut Option<Point>,
    /// Current shape kind/style/rendering; shape tools replace its bounds.
    pub template: Shape,
    pub document: &'a mut Document,
}

#[cfg(test)]
impl<'a> ToolCx<'a> {
    /// Default modifiers and the controller's default shape template.
    pub(crate) fn for_test(
        document: &'a mut Document,
        viewport: &'a mut Viewport,
        pivot: &'a mut Option<Point>,
    ) -> Self {
        Self {
            viewport,
            modifiers: InputModifiers::default(),
            pivot,
            template: crate::Controller::new(1, 1)
                .unwrap()
                .create_shape(0, 0, 1, 1),
            document,
        }
    }
}

/// Pointer behavior shared by migrated tools, without access to the controller.
pub(crate) trait ToolBehavior {
    fn pointer_down(&mut self, cx: &mut ToolCx<'_>, p: PointerInput)
    -> Result<(), ControllerError>;
    fn pointer_move(&mut self, cx: &mut ToolCx<'_>, p: PointerInput)
    -> Result<(), ControllerError>;
    /// Release, capture loss or focus loss.
    fn pointer_up(&mut self, cx: &mut ToolCx<'_>);
}

pub(crate) mod brush;
pub(crate) mod gradient;
pub(crate) mod line_curve;
pub(crate) mod move_pixels;
pub(crate) mod pan;
pub(crate) mod select;
pub(crate) mod shapes;

impl crate::Tool {
    /// Identifies which document edit receives transform gestures.
    pub(crate) fn move_target(self) -> Option<move_pixels::MoveTarget> {
        match self {
            Self::MovePixels => Some(move_pixels::MoveTarget::Pixels),
            Self::MoveSelection => Some(move_pixels::MoveTarget::Selection),
            _ => None,
        }
    }
}

/// Closed dispatch over migrated tools.
pub(crate) enum ToolState {
    Gradient(gradient::GradientTool),
    LineCurve(line_curve::LineCurveTool),
    Pan(pan::PanTool),
    Shapes(shapes::ShapeTool),
    Brush(brush::BrushTool),
    /// Shared gestures for pixels and the selection outline.
    MovePixels(move_pixels::MovePixelsTool),
    Select(select::SelectTool),
}

impl ToolState {
    /// Starts the selected tool using only its granted capabilities.
    pub(crate) fn pointer_down(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        match self {
            Self::Gradient(tool) => tool.pointer_down(cx, p),
            Self::LineCurve(tool) => tool.pointer_down(cx, p),
            Self::Pan(tool) => tool.pointer_down(cx, p),
            Self::Shapes(tool) => tool.pointer_down(cx, p),
            Self::Brush(tool) => tool.pointer_down(cx, p),
            Self::MovePixels(tool) => tool.pointer_down(cx, p),
            Self::Select(tool) => tool.pointer_down(cx, p),
        }
    }

    /// Extends the active tool drag in logical view coordinates.
    pub(crate) fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        match self {
            Self::Gradient(tool) => tool.pointer_move(cx, p),
            Self::LineCurve(tool) => tool.pointer_move(cx, p),
            Self::Pan(tool) => tool.pointer_move(cx, p),
            Self::Shapes(tool) => tool.pointer_move(cx, p),
            Self::Brush(tool) => tool.pointer_move(cx, p),
            Self::MovePixels(tool) => tool.pointer_move(cx, p),
            Self::Select(tool) => tool.pointer_move(cx, p),
        }
    }

    /// Releases tool-local input; fallible document commits stay in the controller.
    pub(crate) fn pointer_up(&mut self, cx: &mut ToolCx<'_>) {
        match self {
            Self::Gradient(tool) => tool.pointer_up(cx),
            Self::LineCurve(tool) => tool.pointer_up(cx),
            Self::Pan(tool) => tool.pointer_up(cx),
            Self::Shapes(tool) => tool.pointer_up(cx),
            Self::Brush(tool) => tool.pointer_up(cx),
            Self::MovePixels(tool) => tool.pointer_up(cx),
            Self::Select(tool) => tool.pointer_up(cx),
        }
    }
}
