use super::tools::{
    PointerInput, ToolState,
    brush::BrushTool,
    move_pixels::PixelGesture,
    select::{SelectShape, SelectTool, selection_mode},
    shapes::ShapeGesture,
};
use super::{ActiveDrag, Controller, ControllerError, Gesture, HandleKind, PointerButton, Tool};
use crate::convert;
use crate::tools::color_picker::ColorPick;
use hoshi_core::geometry::{Frame, Point};
use hoshi_core::{Color, FloodMode, FloodSampling, Pressure, Shape};

impl Controller {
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
            let (color, pattern_color) = match button {
                PointerButton::Primary => (self.colors.primary, self.colors.secondary),
                PointerButton::Secondary => (self.colors.secondary, self.colors.primary),
            };
            self.document.paint_bucket(
                seed,
                (flood.fill, color, pattern_color),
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

    /// Starts a logical pointer gesture with pressure for brush strokes.
    pub fn pointer_down_with_pressure(
        &mut self,
        x: f64,
        y: f64,
        button: PointerButton,
        pressure: Pressure,
    ) -> Result<(), ControllerError> {
        if self.has_effect_preview() {
            return Ok(());
        }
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
            Tool::Gradient => self.begin_gradient_drag(point, input, button)?,
            Tool::LineCurve => {
                let hit = self.hit_handle(x, y).map(|h| h.kind);
                self.begin_line_drag(point, input, button, hit)?;
            }
            Tool::MovePixels | Tool::MoveSelection => {
                let Some(target) = self.tool.move_target() else {
                    return Ok(());
                };
                self.prepare_move(target)?;
                let gesture = if button == PointerButton::Secondary {
                    PixelGesture::Rotate
                } else {
                    match self.hit_handle(x, y).map(|handle| handle.kind) {
                        Some(HandleKind::Resize(handle)) => PixelGesture::Resize(handle),
                        Some(HandleKind::Pivot) => PixelGesture::Pivot,
                        _ => PixelGesture::Move,
                    }
                };
                self.begin_move_pixels(target, input, gesture)?;
            }
            Tool::RectangleSelect | Tool::EllipseSelect | Tool::LassoSelect => {
                self.finish_edit()?;
                let shape = match self.tool {
                    Tool::LassoSelect => SelectShape::Lasso(Vec::new()),
                    Tool::EllipseSelect => SelectShape::Ellipse,
                    _ => SelectShape::Rectangle,
                };
                let tool = SelectTool::new(shape, button, self.modifiers, self.settings.select);
                self.begin_tool(ToolState::Select(tool), input, false)?;
            }
            Tool::MagicWand | Tool::PaintBucket => self.flood_click(point, button)?,
            Tool::Pencil => {
                self.commit()?;
                let tool = BrushTool::pencil(self.button_color(button), point)?;
                self.begin_tool(ToolState::Brush(tool), input, false)?;
            }
            Tool::Brush | Tool::Eraser | Tool::CloneStamp => {
                self.begin_paint(input, button, point)?
            }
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

    /// Updates a logical pointer gesture with pressure for brush strokes.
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
}
