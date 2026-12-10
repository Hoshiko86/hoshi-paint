//! Rectangle selection gestures in document pixels.
use super::{PointerInput, ToolBehavior, ToolCx};
use crate::{ControllerError, InputModifiers, PointerButton};
use hoshi_core::geometry::Point;
use hoshi_core::{Document, SelectionArea, SelectionMode};

/// A rectangle drag with the combination mode fixed at press time.
pub(crate) struct RectangleSelectTool {
    mode: SelectionMode,
    anchor: Option<Point>,
    rectangle: Option<(f64, f64, f64, f64)>,
}

impl RectangleSelectTool {
    /// Creates a gesture for the pressed button and modifiers.
    pub(crate) fn new(button: PointerButton, modifiers: InputModifiers) -> Self {
        let mode = match (button, modifiers.control, modifiers.alt) {
            (PointerButton::Primary, true, _) => SelectionMode::Add,
            (PointerButton::Secondary, true, _) => SelectionMode::Invert,
            (PointerButton::Primary, false, true) => SelectionMode::Subtract,
            (PointerButton::Secondary, false, true) => SelectionMode::Intersect,
            _ => SelectionMode::Replace,
        };
        Self {
            mode,
            anchor: None,
            rectangle: None,
        }
    }

    /// Computes the combined outline when the drag encloses a rectangle.
    pub(crate) fn contours(&self, document: &Document) -> Option<Vec<Vec<Point>>> {
        let (x, y, width, height) = self.rectangle?;
        document
            .preview_rectangle_selection_contours(x, y, width, height, self.mode)
            .ok()
    }

    /// Applies the rectangle, or handles a click without a rectangle.
    pub(crate) fn finish(&self, document: &mut Document) -> Result<(), ControllerError> {
        if let Some((x, y, width, height)) = self.rectangle {
            document.select(
                SelectionArea::Rectangle {
                    x,
                    y,
                    width,
                    height,
                },
                self.mode,
            )?;
        } else if self.mode == SelectionMode::Replace {
            document.deselect_all()?;
        }
        Ok(())
    }
}

impl ToolBehavior for RectangleSelectTool {
    fn pointer_down(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let (x, y) = cx.viewport.to_document(p.x, p.y);
        let (width, height) = (
            f64::from(cx.document.width()),
            f64::from(cx.document.height()),
        );
        self.anchor =
            ((0. ..width).contains(&x) && (0. ..height).contains(&y)).then_some(Point::new(x, y));
        Ok(())
    }

    fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        if let Some(anchor) = self.anchor {
            let (end_x, end_y) = cx.viewport.to_document(p.x, p.y);
            let (width, height) = (
                f64::from(cx.document.width()),
                f64::from(cx.document.height()),
            );
            let (left, right) = axis_bounds(anchor.x, end_x.clamp(0., width));
            let (top, bottom) = axis_bounds(anchor.y, end_y.clamp(0., height));
            let (mut x, mut y, mut w, mut h) = (left, top, right - left, bottom - top);
            if cx.modifiers.shift {
                // Cap both extents together to keep the square inside the canvas.
                let leftward = end_x < anchor.x;
                let upward = end_y < anchor.y;
                let available_x = if leftward { right } else { width - left };
                let available_y = if upward { bottom } else { height - top };
                let size = w.max(h).min(available_x).min(available_y);
                if leftward {
                    x = right - size;
                }
                if upward {
                    y = bottom - size;
                }
                (w, h) = (size, size);
            }
            self.rectangle = (w > 0. && h > 0.).then_some((x, y, w, h));
        }
        Ok(())
    }

    fn pointer_up(&mut self, _cx: &mut ToolCx<'_>) {
        self.anchor = None;
        self.rectangle = None;
    }
}

fn axis_bounds(anchor: f64, end: f64) -> (f64, f64) {
    if anchor == end {
        (anchor.floor(), anchor.floor())
    } else {
        (anchor.min(end).floor(), anchor.max(end).ceil())
    }
}
