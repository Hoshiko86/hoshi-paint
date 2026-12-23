//! Rectangle and ellipse selection gestures in document pixels.
use super::{PointerInput, ToolBehavior, ToolCx};
use crate::{ControllerError, InputModifiers, PointerButton};
use hoshi_core::geometry::{Frame, Point};
use hoshi_core::{Document, SelectionArea, SelectionMode};

/// Shape inscribed in the drag bounds.
pub(crate) enum SelectShape {
    Rectangle,
    Ellipse,
}

/// A selection drag with the combination mode fixed at press time.
pub(crate) struct SelectTool {
    shape: SelectShape,
    mode: SelectionMode,
    anchor: Option<Point>,
    area: Option<SelectionArea<'static>>,
}

/// Resolves the combination mode at press time for all selection tools.
pub(crate) fn selection_mode(button: PointerButton, modifiers: InputModifiers) -> SelectionMode {
    match (button, modifiers.control, modifiers.alt) {
        (PointerButton::Primary, true, _) => SelectionMode::Add,
        (PointerButton::Secondary, true, _) => SelectionMode::Invert,
        (PointerButton::Primary, false, true) => SelectionMode::Subtract,
        (PointerButton::Secondary, false, true) => SelectionMode::Intersect,
        _ => SelectionMode::Replace,
    }
}

impl SelectTool {
    /// Creates a gesture for the pressed button and modifiers.
    pub(crate) fn new(
        shape: SelectShape,
        button: PointerButton,
        modifiers: InputModifiers,
    ) -> Self {
        Self {
            shape,
            mode: selection_mode(button, modifiers),
            anchor: None,
            area: None,
        }
    }

    /// Computes the combined outline for a nonempty drag.
    pub(crate) fn contours(&self, document: &Document) -> Option<Vec<Vec<Point>>> {
        document
            .preview_selection_contours(self.area?, self.mode)
            .ok()
    }

    /// Applies the area, or deselects on a replace-mode click.
    pub(crate) fn finish(&self, document: &mut Document) -> Result<(), ControllerError> {
        if let Some(area) = self.area {
            document.select(area, self.mode)?;
        } else if self.mode == SelectionMode::Replace {
            document.deselect_all()?;
        }
        Ok(())
    }
}

impl ToolBehavior for SelectTool {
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
            self.area = (w > 0. && h > 0.).then(|| match self.shape {
                SelectShape::Rectangle => SelectionArea::Rectangle {
                    x,
                    y,
                    width: w,
                    height: h,
                },
                SelectShape::Ellipse => SelectionArea::Ellipse(Frame {
                    center: Point::new(x + w / 2., y + h / 2.),
                    width: w,
                    height: h,
                    angle_degrees: 0.,
                    flip_horizontal: false,
                    flip_vertical: false,
                }),
            });
        }
        Ok(())
    }

    fn pointer_up(&mut self, _cx: &mut ToolCx<'_>) {
        self.anchor = None;
        self.area = None;
    }
}

fn axis_bounds(anchor: f64, end: f64) -> (f64, f64) {
    if anchor == end {
        (anchor.floor(), anchor.floor())
    } else {
        (anchor.min(end).floor(), anchor.max(end).ceil())
    }
}
