//! Selection gestures in document pixels.
use super::{PointerInput, ToolBehavior, ToolCx};
use crate::{ControllerError, InputModifiers, PointerButton, SelectSettings, SelectSize};
use hoshi_core::geometry::{Frame, Point};
use hoshi_core::{Document, SelectionArea, SelectionMode};

/// Selection shape and any freehand vertices collected during the drag.
pub(crate) enum SelectShape {
    Rectangle,
    Ellipse,
    Lasso(Vec<Point>),
}

/// A selection drag with the combination mode fixed at press time.
pub(crate) struct SelectTool {
    shape: SelectShape,
    mode: SelectionMode,
    size: SelectSize,
    anchor: Option<Point>,
    bounds: Option<(f64, f64, f64, f64)>,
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
        settings: SelectSettings,
    ) -> Self {
        Self {
            shape,
            size: settings.size(),
            mode: selection_mode(button, modifiers),
            anchor: None,
            bounds: None,
        }
    }

    fn area(&self) -> Option<SelectionArea<'_>> {
        match &self.shape {
            SelectShape::Lasso(points) => {
                // Thinning guarantees that the first two vertices differ.
                let [a, b, rest @ ..] = points.as_slice() else {
                    return None;
                };
                rest.iter()
                    .any(|p| p != a && p != b)
                    .then_some(SelectionArea::Lasso(points))
            }
            SelectShape::Rectangle => {
                let (x, y, width, height) = self.bounds?;
                Some(SelectionArea::Rectangle {
                    x,
                    y,
                    width,
                    height,
                })
            }
            SelectShape::Ellipse => {
                let (x, y, width, height) = self.bounds?;
                Some(SelectionArea::Ellipse(Frame {
                    center: Point::new(x + width / 2., y + height / 2.),
                    width,
                    height,
                    angle_degrees: 0.,
                    flip_horizontal: false,
                    flip_vertical: false,
                }))
            }
        }
    }

    /// Computes the combined outline for a nonempty drag.
    pub(crate) fn contours(&self, document: &Document) -> Option<Vec<Vec<Point>>> {
        document
            .preview_selection_contours(self.area()?, self.mode)
            .ok()
    }

    /// Applies the area, or deselects on a replace-mode click.
    pub(crate) fn finish(&self, document: &mut Document) -> Result<(), ControllerError> {
        if let Some(area) = self.area() {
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
        if let (SelectShape::Lasso(points), Some(anchor)) = (&mut self.shape, self.anchor) {
            points.push(anchor);
        } else if matches!(self.size, SelectSize::FixedSize { .. }) {
            return self.pointer_move(cx, p);
        }
        Ok(())
    }

    fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        if let Some(anchor) = self.anchor {
            let (end_x, end_y) = cx.viewport.to_document(p.x, p.y);
            if let SelectShape::Lasso(points) = &mut self.shape {
                let next = Point::new(end_x, end_y);
                if points.last().is_some_and(|last| last.distance(next) >= 0.5) {
                    points.push(next);
                }
                return Ok(());
            }
            let (width, height) = (
                f64::from(cx.document.width()),
                f64::from(cx.document.height()),
            );
            let ratio = match self.size {
                SelectSize::Normal => cx.modifiers.shift.then_some(1.),
                SelectSize::FixedRatio { width, height } => Some(width / height),
                SelectSize::FixedSize {
                    width: w,
                    height: h,
                } => {
                    let w = f64::from(w).min(width);
                    let h = f64::from(h).min(height);
                    let x = end_x.floor().clamp(0., width - w);
                    let y = end_y.floor().clamp(0., height - h);
                    self.bounds = Some((x, y, w, h));
                    return Ok(());
                }
            };
            let (left, right) = axis_bounds(anchor.x, end_x.clamp(0., width));
            let (top, bottom) = axis_bounds(anchor.y, end_y.clamp(0., height));
            let (mut x, mut y, mut w, mut h) = (left, top, right - left, bottom - top);
            if let Some(ratio) = ratio {
                // Cap both extents together to keep the selection inside the canvas.
                let leftward = end_x < anchor.x;
                let upward = end_y < anchor.y;
                let available_x = if leftward { right } else { width - left };
                let available_y = if upward { bottom } else { height - top };
                (w, h) = (
                    w.max(h * ratio).min(available_x).min(available_y * ratio),
                    h.max(w / ratio).min(available_y).min(available_x / ratio),
                );
                if leftward {
                    x = right - w;
                }
                if upward {
                    y = bottom - h;
                }
            }
            self.bounds = (w > 0. && h > 0.).then_some((x, y, w, h));
        }
        Ok(())
    }

    fn pointer_up(&mut self, _cx: &mut ToolCx<'_>) {
        self.anchor = None;
        self.bounds = None;
        if let SelectShape::Lasso(points) = &mut self.shape {
            points.clear();
        }
    }
}

fn axis_bounds(anchor: f64, end: f64) -> (f64, f64) {
    if anchor == end {
        (anchor.floor(), anchor.floor())
    } else {
        (anchor.min(end).floor(), anchor.max(end).ceil())
    }
}
