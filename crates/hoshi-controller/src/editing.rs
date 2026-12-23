//! Shared selection editing: hit testing, gestures, pivots and color roles.
//!
//! This module edits a generic frame. Shape rasterization lives in hoshi-core;
//! native pointer/key events are translated by the UI adapter.
use super::tools::{
    PointerInput, ToolState,
    brush::BrushTool,
    line_curve::LineCurveTool,
    move_pixels::{self, CENTER, MovePixelsTool, PixelGesture},
    select::{SelectShape, SelectTool, selection_mode},
    shapes::ShapeGesture,
};
use super::{
    ActiveDrag, Controller, ControllerError, EditCursor, HandleKind, HandlePoint, InputModifiers,
    PointerButton, Tool,
};
use crate::convert;
use crate::tools::color_picker::ColorPick;
use hoshi_core::geometry::{Affine, Frame, Point, ResizeHandle};
use hoshi_core::{Color, FloodMode, FloodSampling, Pressure, Shape, ShapeKind};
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
                state: ToolState::LineCurve(LineCurveTool::Draw { .. }),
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

    pub fn rotation_pivot(&self) -> Option<Point> {
        if self.tool == Tool::MovePixels {
            return Some(self.pixel_pivot(move_pixels::frame(&self.document)));
        }
        self.document
            .active_shape()
            .map(|shape| self.pivot_for(shape))
    }
    fn pivot_for(&self, shape: Shape) -> Point {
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

    /// Lines have four ordered nubs followed by Move. Frames have resize handles
    /// in `ResizeHandle::ALL` order, then rotate (shapes only) and pivot.
    pub fn handle_positions(&self) -> Vec<HandlePoint> {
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
        if self.tool == Tool::MovePixels {
            let frame = move_pixels::frame(&self.document);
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
    fn hit_handle(&self, x: f64, y: f64) -> Option<HandlePoint> {
        self.handle_positions()
            .into_iter()
            .filter(|h| (h.x - x).hypot(h.y - y) <= self.handle_hit_radius())
            .min_by(|a, b| {
                (a.x - x)
                    .hypot(a.y - y)
                    .total_cmp(&(b.x - x).hypot(b.y - y))
            })
    }
    fn near_rotation_edge(&self, frame: Frame, point: Point) -> bool {
        let padded = Frame {
            width: frame.width + 24. / self.viewport.zoom,
            height: frame.height + 24. / self.viewport.zoom,
            ..frame
        };
        !frame.contains(point) && padded.contains(point)
    }
    pub fn hover_cursor(&self, x: f64, y: f64) -> EditCursor {
        if self.tool == Tool::MovePixels {
            return self.pixel_hover_cursor(x, y);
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
    fn pixel_hover_cursor(&self, x: f64, y: f64) -> EditCursor {
        match self.move_pixels_gesture() {
            Some(PixelGesture::Rotate) => return EditCursor::Rotate,
            Some(PixelGesture::Pivot) => return EditCursor::Pivot,
            _ => {}
        }
        let frame = move_pixels::frame(&self.document);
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

    fn begin_move_pixels(
        &mut self,
        p: PointerInput,
        gesture: PixelGesture,
    ) -> Result<(), ControllerError> {
        if !matches!(gesture, PixelGesture::Pivot) {
            self.document.commit_shape()?;
        }
        let tool = MovePixelsTool::new(
            gesture,
            move_pixels::frame(&self.document),
            self.edit_state.pixel_pivot,
        );
        self.begin_tool(ToolState::MovePixels(tool), p, false)
    }

    fn begin_rotation(&mut self, shape: Shape, point: Point) {
        let pivot = self.pivot_for(shape);
        self.begin_shape(ShapeGesture::Rotate {
            original: shape,
            pivot,
            anchor_angle: (point.y - pivot.y).atan2(point.x - pivot.x),
        });
    }
    pub fn pointer_down(&mut self, x: f64, y: f64) -> Result<(), ControllerError> {
        self.pointer_down_with_button(x, y, PointerButton::Primary)
    }
    pub fn pointer_down_with_button(
        &mut self,
        x: f64,
        y: f64,
        button: PointerButton,
    ) -> Result<(), ControllerError> {
        self.pointer_down_with_pressure(x, y, button, Pressure::FULL)
    }

    fn button_color(&self, button: PointerButton) -> Color {
        match button {
            PointerButton::Primary => self.colors.primary,
            PointerButton::Secondary => self.colors.secondary,
        }
    }

    fn flood_click(&mut self, point: Point, button: PointerButton) -> Result<(), ControllerError> {
        if !(0. ..f64::from(self.document.width())).contains(&point.x)
            || !(0. ..f64::from(self.document.height())).contains(&point.y)
        {
            return Ok(());
        }
        self.finish_edit()?;
        let seed = (
            convert::saturating_u32(point.x.floor()),
            convert::saturating_u32(point.y.floor()),
        );
        let flood = self.settings.flood;
        let mode = if self.modifiers.shift {
            FloodMode::Global
        } else {
            flood.mode
        };
        if self.tool == Tool::PaintBucket {
            let sampling = if self.modifiers.control {
                FloodSampling::Image
            } else {
                flood.sampling
            };
            self.document.paint_bucket(
                seed,
                self.button_color(button),
                flood.tolerance,
                mode,
                flood.alpha,
                sampling,
            )?;
        } else {
            self.document.select_flood(
                seed,
                flood.tolerance,
                mode,
                flood.alpha,
                flood.sampling,
                selection_mode(button, self.modifiers),
            )?;
        }
        Ok(())
    }

    /// Starts a logical pointer gesture with pressure for Brush and Eraser.
    pub fn pointer_down_with_pressure(
        &mut self,
        x: f64,
        y: f64,
        button: PointerButton,
        pressure: Pressure,
    ) -> Result<(), ControllerError> {
        let input = PointerInput { x, y, pressure };
        let p = self.document_point(x, y)?;
        let point = Point::new(p.0, p.1);
        self.last_pointer = Some((x, y));
        if self.tool == Tool::Rectangle
            && let Some(shape) = self.document.active_shape()
        {
            if let Some(hit) = self.hit_handle(x, y) {
                match hit.kind {
                    HandleKind::Move | HandleKind::Nub(_) => return Ok(()),
                    HandleKind::Rotate => self.begin_rotation(shape, point),
                    HandleKind::Pivot => self.begin_shape(ShapeGesture::Pivot {
                        original: self.pivot_for(shape),
                        anchor: point,
                    }),
                    HandleKind::Resize(handle) => {
                        self.edit_state.numeric_ratio = None;
                        self.begin_shape(ShapeGesture::Resize {
                            original: shape,
                            handle,
                            pointer_anchor: point,
                        })
                    }
                }
                return Ok(());
            }
            let frame = Frame::from_shape(shape);
            if button == PointerButton::Secondary || self.near_rotation_edge(frame, point) {
                self.begin_rotation(shape, point);
                return Ok(());
            }
            if frame.contains(point) {
                self.begin_shape(ShapeGesture::Move {
                    original: shape,
                    anchor: point,
                    pivot: self.edit_state.pivot,
                });
                return Ok(());
            }
        }
        match self.tool {
            Tool::LineCurve => {
                let hit = self.hit_handle(x, y).map(|h| h.kind);
                self.begin_line_drag(point, input, button, hit)?;
            }
            Tool::MovePixels => {
                self.end_move_pixels_drag()?;
                let gesture = if button == PointerButton::Secondary {
                    PixelGesture::Rotate
                } else {
                    match self.hit_handle(x, y).map(|handle| handle.kind) {
                        Some(HandleKind::Resize(handle)) => PixelGesture::Resize(handle),
                        Some(HandleKind::Pivot) => PixelGesture::Pivot,
                        _ => PixelGesture::Move,
                    }
                };
                self.begin_move_pixels(input, gesture)?;
            }
            Tool::RectangleSelect | Tool::EllipseSelect | Tool::LassoSelect => {
                self.finish_edit()?;
                let shape = match self.tool {
                    Tool::LassoSelect => SelectShape::Lasso(Vec::new()),
                    Tool::EllipseSelect => SelectShape::Ellipse,
                    _ => SelectShape::Rectangle,
                };
                let tool = SelectTool::new(shape, button, self.modifiers);
                self.begin_tool(ToolState::Select(tool), input, false)?;
            }
            Tool::MagicWand | Tool::PaintBucket => self.flood_click(point, button)?,
            Tool::Pencil => {
                self.commit()?;
                let tool = BrushTool::pencil(self.button_color(button), point)?;
                self.begin_tool(ToolState::Brush(tool), input, false)?;
            }
            Tool::Brush | Tool::Eraser => self.begin_paint(input, button)?,
            Tool::Rectangle => {
                self.commit()?;
                if point.x < 0.
                    || point.y < 0.
                    || point.x >= f64::from(self.document.width())
                    || point.y >= f64::from(self.document.height())
                {
                    self.clear_gesture();
                    return Ok(());
                }
                self.edit_state.secondary_colors = button == PointerButton::Secondary;
                self.begin_shape(ShapeGesture::CreateShape {
                    anchor: self.clip_point((point.x, point.y)),
                });
            }
            Tool::Pan => self.begin_pan(input, false)?,
            Tool::Eyedropper => {
                self.pick = Some(ColorPick::new(
                    &self.document,
                    self.settings.picker,
                    self.modifiers.control,
                    button,
                ));
                self.sample_color(p)?;
                self.begin_gesture(Gesture::Sample)
            }
        }
        Ok(())
    }
    pub fn pointer_move(&mut self, x: f64, y: f64) -> Result<(), ControllerError> {
        self.pointer_move_with_pressure(x, y, Pressure::FULL)
    }

    /// Updates a logical pointer gesture with pressure for Brush and Eraser.
    pub fn pointer_move_with_pressure(
        &mut self,
        x: f64,
        y: f64,
        pressure: Pressure,
    ) -> Result<(), ControllerError> {
        let p = self.document_point(x, y)?;
        self.last_pointer = Some((x, y));
        if let Some(mut drag) = self.drag.take() {
            let result = match &mut drag {
                ActiveDrag::Tool { state, .. } => {
                    state.pointer_move(&mut self.tool_cx(), PointerInput { x, y, pressure })
                }
                ActiveDrag::Gesture(Gesture::Sample) => self.sample_color(p),
            };
            self.drag = Some(drag);
            result?;
        }
        Ok(())
    }
    fn keyboard_move_pixels(
        &mut self,
        dx: i32,
        dy: i32,
        secondary_held: bool,
        control: bool,
    ) -> Result<(), ControllerError> {
        if dx == 0 && dy == 0 {
            return Ok(());
        }
        let gesture = self.move_pixels_gesture();
        self.end_move_pixels_drag()?;
        self.document.commit_shape()?;
        let transform = if secondary_held {
            let step = if self.modifiers.shift { 15. } else { 1. };
            let pivot = self.pixel_pivot(move_pixels::frame(&self.document));
            Affine::rotate_about(pivot, (f64::from(dx) + f64::from(dy)) * step)
        } else {
            let step = if control { 10. } else { 1. };
            Affine::translate(f64::from(dx) * step, f64::from(dy) * step)
        };
        self.document.transform_pixels(transform, false)?;
        self.edit_state.pixel_pivot = self.edit_state.pixel_pivot.map(|p| transform.apply(p));
        if let (Some(gesture), Some((x, y))) = (gesture, self.last_pointer) {
            self.begin_move_pixels(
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
        if self.tool == Tool::MovePixels {
            return self.keyboard_move_pixels(dx, dy, secondary_held, control);
        }
        if let Some(line) = self.document.active_line() {
            return self.keyboard_line(line, dx, dy, secondary_held, control);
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
