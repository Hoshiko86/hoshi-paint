//! Drag-start geometry and document-space transforms for pixels and selection outlines.
use super::{PointerInput, ToolBehavior, ToolCx};
use crate::{ControllerError, InputModifiers};
use hoshi_core::Document;
use hoshi_core::geometry::{Affine, Point, ResizeHandle};

pub(crate) const CENTER: Point = Point::new(0.5, 0.5);

/// The document edit driven by the shared transform gestures.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveTarget {
    Pixels,
    Selection,
}

impl MoveTarget {
    /// Returns the target bounds, or no frame for an empty outline.
    pub(crate) fn frame(self, document: &Document) -> Option<Affine> {
        match self {
            Self::Pixels => Some(frame(document)),
            Self::Selection => selection_frame(document),
        }
    }
}

fn frame(document: &Document) -> Affine {
    document
        .floating_frame()
        .or_else(|| selection_frame(document))
        .unwrap_or_else(|| Affine::scale(f64::from(document.width()), f64::from(document.height())))
}

/// Map the unit square onto the outline bounds, captured before starting a drag.
fn selection_frame(document: &Document) -> Option<Affine> {
    let (left, top, right, bottom) = document.selection_bounds()?;
    Some(
        Affine::scale(f64::from(right - left), f64::from(bottom - top))
            .then(&Affine::translate(f64::from(left), f64::from(top))),
    )
}

#[derive(Clone, Copy)]
pub(crate) enum PixelGesture {
    Move,
    Resize(ResizeHandle),
    Rotate,
    Pivot,
}

pub(crate) struct MovePixelsTool {
    target: MoveTarget,
    pub(crate) gesture: PixelGesture,
    frame: Affine,
    anchor: Point,
    pivot: Option<Point>,
    changed: bool,
}

impl MovePixelsTool {
    pub(crate) fn new(
        target: MoveTarget,
        gesture: PixelGesture,
        frame: Affine,
        pivot: Option<Point>,
    ) -> Self {
        Self {
            target,
            gesture,
            frame,
            anchor: Point::new(0., 0.),
            pivot,
            changed: false,
        }
    }

    pub(crate) fn end(&self, document: &mut Document) -> Result<(), ControllerError> {
        if self.changed {
            match self.target {
                MoveTarget::Pixels => document.end_pixel_drag()?,
                MoveTarget::Selection => {
                    document.end_selection_drag()?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn cancel(mut self, cx: &mut ToolCx<'_>) {
        self.pointer_up(cx);
        *cx.pivot = self.pivot;
    }

    fn transform(
        &self,
        point: Point,
        modifiers: InputModifiers,
    ) -> Result<Affine, ControllerError> {
        let transform = match self.gesture {
            PixelGesture::Move => {
                Affine::translate(point.x - self.anchor.x, point.y - self.anchor.y)
            }
            PixelGesture::Rotate => {
                let pivot = self.pivot.unwrap_or_else(|| self.frame.apply(CENTER));
                let angle = |p: Point| (p.y - pivot.y).atan2(p.x - pivot.x);
                let mut delta = (angle(point) - angle(self.anchor)).to_degrees();
                if modifiers.shift && point != self.anchor {
                    let [a, b, ..] = self.frame.coefficients();
                    let start_angle = b.atan2(a).to_degrees();
                    delta = ((start_angle + delta) / 15.).round() * 15. - start_angle;
                }
                Affine::rotate_about(pivot, delta)
            }
            PixelGesture::Resize(handle) if point != self.anchor => {
                self.resize(handle, point, modifiers)?
            }
            PixelGesture::Resize(_) | PixelGesture::Pivot => Affine::IDENTITY,
        };
        Ok(transform)
    }

    fn resize(
        &self,
        handle: ResizeHandle,
        point: Point,
        modifiers: InputModifiers,
    ) -> Result<Affine, ControllerError> {
        let inverse = self.frame.inverse()?;
        let start = inverse.apply(self.anchor);
        let end = inverse.apply(point);
        let (sx, sy) = handle.signs();
        let factor = if modifiers.alt { 2. } else { 1. };
        let mut x = 1. + factor * sx * (end.x - start.x);
        let mut y = 1. + factor * sy * (end.y - start.y);
        if modifiers.shift {
            let [a, b, c, d, ..] = self.frame.coefficients();
            let width = a.hypot(b) * sx.abs();
            let height = c.hypot(d) * sy.abs();
            let scale = (x.abs() * width.powi(2) + y.abs() * height.powi(2))
                / (width.powi(2) + height.powi(2));
            x = scale.copysign(x);
            y = scale.copysign(y);
        }
        // A handle can cross its opposite. Keep the transform invertible at
        // the crossing so the preview can continue into a reflection.
        let clamp_scale = |scale: f64| scale.abs().max(1e-4).copysign(scale);
        let fixed = if modifiers.alt {
            CENTER
        } else {
            Point::new((1. - sx) / 2., (1. - sy) / 2.)
        };
        let scale = Affine::scale_about(fixed, clamp_scale(x), clamp_scale(y));
        if scale == Affine::IDENTITY {
            return Ok(scale);
        }
        Ok(inverse.then(&scale).then(&self.frame))
    }
}

impl ToolBehavior for MovePixelsTool {
    fn pointer_down(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let (x, y) = cx.viewport.to_document(p.x, p.y);
        self.anchor = Point::new(x, y);
        if !matches!(self.gesture, PixelGesture::Pivot) {
            match self.target {
                MoveTarget::Pixels => cx.document.begin_pixel_drag(cx.modifiers.control)?,
                MoveTarget::Selection => cx.document.begin_selection_drag()?,
            }
        }
        Ok(())
    }

    fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let (x, y) = cx.viewport.to_document(p.x, p.y);
        let point = Point::new(x, y);
        if matches!(self.gesture, PixelGesture::Rotate)
            && point == self.pivot.unwrap_or_else(|| self.frame.apply(CENTER))
        {
            return Ok(());
        }
        if matches!(self.gesture, PixelGesture::Pivot) {
            let original = self.pivot.unwrap_or_else(|| self.frame.apply(CENTER));
            *cx.pivot = Some(original.translated(x - self.anchor.x, y - self.anchor.y));
        } else {
            let transform = self.transform(point, cx.modifiers)?;
            match self.target {
                MoveTarget::Pixels => cx.document.update_pixel_drag_transform(transform)?,
                MoveTarget::Selection => cx.document.update_selection_drag_transform(transform)?,
            }
            self.changed = transform != Affine::IDENTITY;
            *cx.pivot = self.pivot.map(|pivot| transform.apply(pivot));
        }
        Ok(())
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_>) {
        // The controller ends the preview fallibly before releasing the tool.
        match self.target {
            MoveTarget::Pixels => cx.document.cancel_pixel_drag(),
            MoveTarget::Selection => cx.document.cancel_selection_drag(),
        }
    }
}
