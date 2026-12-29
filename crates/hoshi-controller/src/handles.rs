use super::tools::{
    PointerInput, ToolState,
    gradient::GradientTool,
    move_pixels::{CENTER, MoveTarget, PixelGesture},
    shapes::ShapeGesture,
};
use super::{ActiveDrag, Controller, ControllerError, EditCursor, HandleKind, HandlePoint, Tool};
use crate::convert;
use hoshi_core::geometry::{Affine, Frame, Point, ResizeHandle};
use hoshi_core::{Pressure, Shape};

impl Controller {
    pub fn rotation_pivot(&self) -> Option<Point> {
        if let Some(target) = self.tool.move_target() {
            return Some(self.pixel_pivot(target.frame(&self.document)?));
        }
        self.document
            .active_shape()
            .map(|shape| self.pivot_for(shape))
    }
    pub(super) fn pivot_for(&self, shape: Shape) -> Point {
        self.edit_state
            .pivot
            .unwrap_or(Frame::from_shape(shape).center)
    }
    fn pixel_pivot(&self, frame: Affine) -> Point {
        self.edit_state
            .pixel_pivot
            .unwrap_or_else(|| frame.apply(CENTER))
    }

    fn handle_at(&self, point: Point, kind: HandleKind) -> HandlePoint {
        let (x, y) = self.viewport.to_logical(point.x, point.y);
        HandlePoint { x, y, kind }
    }

    fn resize_handles(&self, position: impl Fn(ResizeHandle) -> Point) -> Vec<HandlePoint> {
        ResizeHandle::ALL
            .into_iter()
            .map(|handle| self.handle_at(position(handle), HandleKind::Resize(handle)))
            .collect()
    }

    /// Gradients have start and end nubs only.
    /// Lines have four ordered nubs followed by Move. Frames have resize handles
    /// in `ResizeHandle::ALL` order, then rotate (shapes only) and pivot.
    pub fn handle_positions(&self) -> Vec<HandlePoint> {
        if let Some(gradient) = self.document.active_gradient() {
            return vec![
                self.handle_at(gradient.start, HandleKind::Nub(crate::NubIndex::Start)),
                self.handle_at(gradient.end, HandleKind::Nub(crate::NubIndex::End)),
            ];
        }
        if let Some(line) = self.document.active_line() {
            use crate::NubIndex::*;
            let mut handles: Vec<_> = line
                .points
                .into_iter()
                .zip([Start, First, Second, End])
                .map(|(p, i)| self.handle_at(p, HandleKind::Nub(i)))
                .collect();
            let mut handle = self.handle_at(line.points[0], HandleKind::Move);
            handle.y -= 24.;
            handles.push(handle);
            return handles;
        }
        if let Some(target) = self.tool.move_target() {
            let Some(frame) = target.frame(&self.document) else {
                return Vec::new();
            };
            let mut points = self.resize_handles(|handle| {
                let (sx, sy) = handle.signs();
                frame.apply(Point::new((1. + sx) / 2., (1. + sy) / 2.))
            });
            points.push(self.handle_at(self.pixel_pivot(frame), HandleKind::Pivot));
            return points;
        }
        let Some(shape) = self.document.active_shape() else {
            return Vec::new();
        };
        let frame = Frame::from_shape(shape);
        let mut points = self.resize_handles(|handle| frame.handle(handle));
        let (_, axis) = frame.axes();
        let top = frame.handle(ResizeHandle::Top);
        let (top_x, top_y) = self.viewport.to_logical(top.x, top.y);
        points.push(HandlePoint {
            x: top_x - axis.x * 28.,
            y: top_y - axis.y * 28.,
            kind: HandleKind::Rotate,
        });
        points.push(self.handle_at(self.pivot_for(shape), HandleKind::Pivot));
        points
    }
    pub(super) fn hit_handle(&self, x: f64, y: f64) -> Option<HandlePoint> {
        self.handle_positions()
            .into_iter()
            .filter(|h| (h.x - x).hypot(h.y - y) <= self.handle_hit_radius())
            .min_by(|a, b| {
                (a.x - x)
                    .hypot(a.y - y)
                    .total_cmp(&(b.x - x).hypot(b.y - y))
            })
    }
    pub(super) fn near_rotation_edge(&self, frame: Frame, point: Point) -> bool {
        let padded = Frame {
            width: frame.width + 24. / self.viewport.zoom,
            height: frame.height + 24. / self.viewport.zoom,
            ..frame
        };
        !frame.contains(point) && padded.contains(point)
    }
    pub fn hover_cursor(&self, x: f64, y: f64) -> EditCursor {
        if let Some(target) = self.tool.move_target() {
            return self.pixel_hover_cursor(target, x, y);
        }
        if self.tool != Tool::Rectangle {
            return EditCursor::Draw;
        }
        if matches!(
            self.shape_gesture().copied(),
            Some(ShapeGesture::Rotate { .. })
        ) {
            return EditCursor::Rotate;
        }
        if matches!(
            self.shape_gesture().copied(),
            Some(ShapeGesture::Pivot { .. })
        ) {
            return EditCursor::Pivot;
        }
        let Some(shape) = self.document.active_shape() else {
            return EditCursor::Draw;
        };
        if let Some(hit) = self.hit_handle(x, y) {
            return match hit.kind {
                HandleKind::Nub(_) | HandleKind::Move => EditCursor::Move,
                HandleKind::Pivot => EditCursor::Pivot,
                HandleKind::Rotate => EditCursor::Rotate,
                HandleKind::Resize(handle) => {
                    let (sx, sy) = handle.signs();
                    resize_cursor(f64::from(shape.rotation_degrees) + sy.atan2(sx).to_degrees())
                }
            };
        }
        let Ok(p) = self.document_point(x, y) else {
            return EditCursor::Draw;
        };
        let p = Point::new(p.0, p.1);
        let frame = Frame::from_shape(shape);
        if frame.contains(p) {
            EditCursor::Move
        } else if self.near_rotation_edge(frame, p) {
            EditCursor::Rotate
        } else {
            EditCursor::Draw
        }
    }
    fn pixel_hover_cursor(&self, target: MoveTarget, x: f64, y: f64) -> EditCursor {
        match self.move_pixels_gesture() {
            Some(PixelGesture::Rotate) => return EditCursor::Rotate,
            Some(PixelGesture::Pivot) => return EditCursor::Pivot,
            _ => {}
        }
        let Some(frame) = target.frame(&self.document) else {
            return EditCursor::Draw;
        };
        if let Some(hit) = self.hit_handle(x, y) {
            return match hit.kind {
                HandleKind::Nub(_) | HandleKind::Move => EditCursor::Move,
                HandleKind::Pivot => EditCursor::Pivot,
                HandleKind::Rotate => EditCursor::Rotate,
                HandleKind::Resize(handle) => {
                    let (sx, sy) = handle.signs();
                    let [a, b, c, d, ..] = frame.coefficients();
                    let u = sx / a.hypot(b);
                    let v = sy / c.hypot(d);
                    resize_cursor((b * u + d * v).atan2(a * u + c * v).to_degrees())
                }
            };
        }
        if let Ok((x, y)) = self.document_point(x, y)
            && let Ok(inverse) = frame.inverse()
        {
            let p = inverse.apply(Point::new(x, y));
            if (0. ..=1.).contains(&p.x) && (0. ..=1.).contains(&p.y) {
                return EditCursor::Move;
            }
        }
        EditCursor::Draw
    }

    fn keyboard_move_selection(&mut self, transform: Affine) -> Result<(), ControllerError> {
        self.document.begin_selection_drag()?;
        let result = self
            .document
            .update_selection_drag_transform(transform)
            .and_then(|()| self.document.end_selection_drag());
        if result.is_err() {
            self.document.cancel_selection_drag();
        }
        result?;
        Ok(())
    }

    fn keyboard_move(
        &mut self,
        target: MoveTarget,
        dx: i32,
        dy: i32,
        secondary_held: bool,
        control: bool,
    ) -> Result<(), ControllerError> {
        if dx == 0 && dy == 0 {
            return Ok(());
        }
        let gesture = self.move_pixels_gesture();
        self.prepare_move(target)?;
        let Some(frame) = target.frame(&self.document) else {
            return Ok(());
        };
        self.document.commit_shape()?;
        let transform = if secondary_held {
            let step = if self.modifiers.shift { 15. } else { 1. };
            let pivot = self.pixel_pivot(frame);
            Affine::rotate_about(pivot, (f64::from(dx) + f64::from(dy)) * step)
        } else {
            let step = if control { 10. } else { 1. };
            Affine::translate(f64::from(dx) * step, f64::from(dy) * step)
        };
        match target {
            MoveTarget::Pixels => self.document.transform_pixels(transform, false)?,
            MoveTarget::Selection => self.keyboard_move_selection(transform)?,
        }
        self.edit_state.pixel_pivot = self.edit_state.pixel_pivot.map(|p| transform.apply(p));
        if let (Some(gesture), Some((x, y))) = (gesture, self.last_pointer) {
            self.begin_move_pixels(
                target,
                PointerInput {
                    x,
                    y,
                    pressure: Pressure::FULL,
                },
                gesture,
            )?;
        }
        Ok(())
    }

    pub fn keyboard_transform(
        &mut self,
        dx: i32,
        dy: i32,
        secondary_held: bool,
        control: bool,
    ) -> Result<(), ControllerError> {
        if let Some(target) = self.tool.move_target() {
            return self.keyboard_move(target, dx, dy, secondary_held, control);
        }
        if let Some(line) = self.document.active_line() {
            return self.keyboard_line(line, dx, dy, secondary_held, control);
        }
        if let Some(mut gradient) = self.document.active_gradient() {
            let step = if control { 10. } else { 1. };
            let (x, y) = (f64::from(dx) * step, f64::from(dy) * step);
            gradient.start = gradient.start.translated(x, y);
            gradient.end = gradient.end.translated(x, y);
            self.document.adjust_gradient(gradient)?;
            if let Some(ActiveDrag::Tool {
                state: ToolState::Gradient(drag),
                ..
            }) = &mut self.drag
                && let Some((x, y)) = self.last_pointer
            {
                let (x, y) = self.viewport.to_document(x, y);
                let (endpoint, offset) = match drag {
                    GradientTool::Start(offset) => (gradient.start, offset),
                    GradientTool::End(offset) => (gradient.end, offset),
                };
                *offset = Point::new(endpoint.x - x, endpoint.y - y);
            }
            return Ok(());
        }
        let Some(shape) = self.document.active_shape() else {
            return Ok(());
        };
        if secondary_held {
            let step = if self.modifiers.shift { 15 } else { 1 };
            let pivot = self.pivot_for(shape);
            let angle = f64::from(shape.rotation_degrees) + f64::from(dx + dy) * f64::from(step);
            let updated = Frame::from_shape(shape)
                .rotated_about(pivot, angle)
                .apply_to(shape);
            self.document.adjust_shape(updated)?;
            if let Some((x, y)) = self.last_pointer {
                let p = self.document_point(x, y)?;
                self.begin_shape(ShapeGesture::Rotate {
                    original: updated,
                    pivot,
                    anchor_angle: (p.1 - pivot.y).atan2(p.0 - pivot.x),
                });
            }
        } else {
            let amount = if control { 10 } else { 1 };
            self.nudge_shape(dx.saturating_mul(amount), dy.saturating_mul(amount))?;
            let Some(updated) = self.document.active_shape() else {
                return Ok(());
            };
            if let Some((x, y)) = self.last_pointer
                && let Some(ShapeGesture::Resize {
                    original, handle, ..
                }) = self.shape_gesture().copied()
            {
                // The dragged physical corner changes sides after crossing its
                // opposite. Rebase keyboard movement without losing that corner.
                let mut index = handle.index();
                if original.flip_horizontal != updated.flip_horizontal {
                    index = [2, 1, 0, 7, 6, 5, 4, 3][index];
                }
                if original.flip_vertical != updated.flip_vertical {
                    index = [6, 5, 4, 3, 2, 1, 0, 7][index];
                }
                let p = self.document_point(x, y)?;
                self.begin_shape(ShapeGesture::Resize {
                    original: updated,
                    handle: ResizeHandle::ALL[index],
                    pointer_anchor: Point::new(p.0, p.1),
                });
            }
            if let Some((x, y)) = self.last_pointer
                && let Some(ShapeGesture::Move { .. }) = self.shape_gesture().copied()
            {
                let p = self.document_point(x, y)?;
                self.begin_shape(ShapeGesture::Move {
                    anchor: Point::new(p.0, p.1),
                    original: updated,
                    pivot: self.edit_state.pivot,
                });
            }
        }
        Ok(())
    }
}

fn resize_cursor(angle: f64) -> EditCursor {
    match convert::saturating_i32((angle.rem_euclid(180.) / 45.).round()) % 4 {
        0 => EditCursor::ResizeHorizontal,
        1 => EditCursor::ResizeDiagonalBackward,
        2 => EditCursor::ResizeVertical,
        _ => EditCursor::ResizeDiagonalForward,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_positions_have_each_kind_once_in_documented_order() {
        let mut controller = Controller::new(256, 256).unwrap();
        controller.pointer_down(40., 40.).unwrap();
        controller.pointer_move(140., 100.).unwrap();
        controller.pointer_up().unwrap();
        let expected = ResizeHandle::ALL
            .into_iter()
            .map(HandleKind::Resize)
            .chain([HandleKind::Rotate, HandleKind::Pivot])
            .collect::<Vec<_>>();
        assert_eq!(
            controller
                .handle_positions()
                .into_iter()
                .map(|p| p.kind)
                .collect::<Vec<_>>(),
            expected
        );
    }
}
