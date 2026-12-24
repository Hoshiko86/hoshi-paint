//! Shared application controller and logical-coordinate input boundary.
//!
//! UI adapters pass logical window coordinates, never physical device pixels.
//! This controller owns document mutations; views receive immutable state and
//! an RGBA image. It has no windowing, rendering-framework, or filesystem dependency.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss
    )
)]

mod bounds;
pub use bounds::BoundsField;
mod clipboard;
pub mod color;
mod colors_api;
mod composite_cache;
mod editing;
mod error;
mod handles;
mod history_api;
mod image_api;
mod input;
mod layers;
pub mod named_colors;
mod painting;
pub mod palette;
mod preview;
mod rendering;
mod selection;
mod shape_api;
mod tool_id;
mod tools;
mod viewport;
use editing::{EditState, Gesture};
pub use error::ControllerError;
pub use hoshi_core::convert;
pub use hoshi_core::geometry::ResizeHandle;
pub use input::{EditCursor, InputModifiers, PointerButton};
pub use preview::{OverlayOptions, PreviewBuffer, PreviewImage};
pub use tool_id::ToolId;
pub use tools::color_picker::{AfterClick, PickerSampling, PickerSettings, SampleSize};
pub use tools::line_curve::NubIndex;
pub use tools::settings::{
    BrushSettings, BrushWidth, ColorSlot, ColorState, FloodSettings, LineSettings, SelectSettings,
    SelectSize, ShapeMode, ShapeSettings, ToolSettings,
};
use tools::{
    PointerInput, ToolCx, ToolState,
    color_picker::ColorPick,
    pan::PanTool,
    shapes::{ShapeGesture, ShapeTool},
};
pub use viewport::{ScrollAnchor, Viewport, ZoomStep};

pub use hoshi_core::{
    Anchor, Color, FillPattern, HistoryLabel, HistoryStep, ImageTransform, LayerTransform,
    LineStyle, RenderOptions, Resampling, ResizeOptions, ShapeStyle,
};
use hoshi_core::{Document, Error, Pressure, Shape, ShapeKind};

pub const MAX_LAYER_NAME_CHARS: usize = 128;
const MAX_VIEW_OFFSET: f64 = 1_000_000_000.0;

/// The editing operation represented by a control point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleKind {
    /// Move one line control point.
    Nub(NubIndex),
    /// Translate the whole line.
    Move,
    /// Resize the frame using this corner or edge.
    Resize(ResizeHandle),
    /// Rotate the frame around its pivot.
    Rotate,
    /// Move the frame's rotation pivot.
    Pivot,
}

/// Control point in logical viewport pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandlePoint {
    pub x: f64,
    pub y: f64,
    pub kind: HandleKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Rectangle,
    /// Draw an editable four-point stroke.
    LineCurve,
    Pan,
    Eyedropper,
    /// Paint a circular brush stroke.
    Brush,
    /// Draw a hard, aliased one-pixel line.
    Pencil,
    /// Erase alpha with a circular brush stroke.
    Eraser,
    /// Transform selected pixels or the whole active layer.
    MovePixels,
    /// Select a rectangular region of the canvas.
    RectangleSelect,
    /// Select the ellipse inscribed in the drag bounds.
    EllipseSelect,
    /// Select the region enclosed by a freehand path.
    LassoSelect,
    /// Select pixels matching the color under the pointer.
    MagicWand,
    /// Fill pixels matching the color under the pointer.
    PaintBucket,
}

/// Exactly one legacy gesture or migrated tool may own the current drag.
enum ActiveDrag {
    Gesture(Gesture),
    Tool { state: ToolState, temporary: bool },
}

pub struct Controller {
    composite_cache: std::cell::RefCell<composite_cache::CompositeCache>,
    document: Document,
    viewport: Viewport,
    handle_hit_radius: f64,
    tool: Tool,
    drag: Option<ActiveDrag>,
    settings: ToolSettings,
    colors: ColorState,
    modifiers: InputModifiers,
    edit_state: EditState,
    shape_kind: ShapeKind,
    corner_radius: f64,
    last_pointer: Option<(f64, f64)>,
    pick: Option<ColorPick>,
    previous_tool: Tool,
}

impl Default for Controller {
    fn default() -> Self {
        Self::from_document(Document::default())
    }
}

impl Controller {
    pub fn new(width: u32, height: u32) -> Result<Self, Error> {
        Ok(Self::from_document(Document::new(width, height)?))
    }

    fn from_document(mut document: Document) -> Self {
        let settings = ToolSettings::default();
        document.set_pixel_resampling(settings.pixel_resampling);
        Self {
            composite_cache: Default::default(),
            document,
            viewport: Viewport::default(),
            handle_hit_radius: 8.0,
            tool: Tool::Rectangle,
            drag: None,
            settings,
            colors: ColorState::default(),
            modifiers: InputModifiers::default(),
            edit_state: EditState::default(),
            shape_kind: ShapeKind::Rectangle,
            corner_radius: 20.0,
            last_pointer: None,
            pick: None,
            previous_tool: Tool::Rectangle,
        }
    }

    /// Returns the handle and nub hit radius in screen pixels (default 8).
    pub fn handle_hit_radius(&self) -> f64 {
        self.handle_hit_radius
    }

    /// Sets the radius in screen pixels, capped at 64. Non-finite values and
    /// values below 1 leave the current radius unchanged and return an error.
    pub fn set_handle_hit_radius(&mut self, radius: f64) -> Result<(), ControllerError> {
        if !radius.is_finite() || radius < 1.0 {
            return Err(ControllerError::InvalidInput);
        }
        self.handle_hit_radius = radius.min(64.0);
        Ok(())
    }

    pub fn document(&self) -> &Document {
        &self.document
    }
    /// Reports whether pixels are lifted and can be finished.
    pub fn has_floating(&self) -> bool {
        self.document.has_floating()
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }
    pub fn tool(&self) -> Tool {
        self.tool
    }
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Tool changes commit lines and preserve the editable shape. Starting a new rectangle outside
    /// its bounds commits it; sampling a color updates its current style.
    pub fn set_tool(&mut self, tool: Tool) -> Result<(), ControllerError> {
        self.finish_stroke()?;
        if tool != self.tool {
            if self.document.active_line().is_some() {
                self.finish_edit()?;
            }
            if self.tool == Tool::MovePixels {
                self.finish_moving_pixels()?;
            }
            self.clear_gesture();
            self.pick = None;
            if self.tool != Tool::Eyedropper {
                self.previous_tool = self.tool;
            }
            self.tool = tool;
        }
        Ok(())
    }

    fn document_point(&self, x: f64, y: f64) -> Result<(f64, f64), ControllerError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(ControllerError::InvalidInput);
        }
        let point = self.viewport.to_document(x, y);
        if !point.0.is_finite() || !point.1.is_finite() {
            return Err(ControllerError::InvalidInput);
        }
        Ok(point)
    }

    fn clip_point(&self, point: (f64, f64)) -> (f64, f64) {
        (
            point.0.clamp(0.0, f64::from(self.document.width())),
            point.1.clamp(0.0, f64::from(self.document.height())),
        )
    }

    fn sample_color(&mut self, point: (f64, f64)) -> Result<(), ControllerError> {
        if let Some(pick) = &mut self.pick
            && let Some(color) = pick.sample(&self.document, point)
        {
            match pick.target() {
                ColorSlot::Primary => self.set_primary_color(color)?,
                ColorSlot::Secondary => self.set_secondary_color(color)?,
            }
        }
        Ok(())
    }

    fn legacy_gesture(&self) -> Option<Gesture> {
        match &self.drag {
            Some(ActiveDrag::Gesture(gesture)) => Some(*gesture),
            _ => None,
        }
    }

    /// Starts `gesture`, ending any tool drag first (one drag at a time).
    fn begin_gesture(&mut self, gesture: Gesture) {
        self.clear_gesture();
        self.drag = Some(ActiveDrag::Gesture(gesture));
    }

    fn shape_gesture(&self) -> Option<&ShapeGesture> {
        match &self.drag {
            Some(ActiveDrag::Tool {
                state: ToolState::Shapes(tool),
                ..
            }) => Some(&tool.gesture),
            _ => None,
        }
    }

    fn begin_shape(&mut self, gesture: ShapeGesture) {
        self.clear_gesture();
        self.drag = Some(ActiveDrag::Tool {
            state: ToolState::Shapes(ShapeTool { gesture }),
            temporary: false,
        });
    }

    fn tool_cx(&mut self) -> ToolCx<'_> {
        let mut template = self.create_shape(0, 0, 1, 1);
        template.corner_radius = self.corner_radius;
        ToolCx {
            viewport: &mut self.viewport,
            document: &mut self.document,
            modifiers: self.modifiers,
            pivot: if self.tool == Tool::MovePixels {
                &mut self.edit_state.pixel_pivot
            } else {
                &mut self.edit_state.pivot
            },
            template,
        }
    }

    /// Ends every drag: legacy gestures and migrated tools.
    fn clear_gesture(&mut self) {
        if let Some(ActiveDrag::Tool { mut state, .. }) = self.drag.take() {
            state.pointer_up(&mut self.tool_cx());
        }
    }

    fn begin_tool(
        &mut self,
        mut state: ToolState,
        p: PointerInput,
        temporary: bool,
    ) -> Result<(), ControllerError> {
        state.pointer_down(&mut self.tool_cx(), p)?;
        self.clear_gesture();
        self.drag = Some(ActiveDrag::Tool { state, temporary });
        Ok(())
    }

    fn begin_pan(&mut self, p: PointerInput, temporary: bool) -> Result<(), ControllerError> {
        self.begin_tool(ToolState::Pan(PanTool::default()), p, temporary)
    }

    /// Temporarily navigate without selecting the Pan tool or committing the
    /// current preview. Coordinates are logical view pixels, like pointer_move.
    pub fn begin_temporary_pan(&mut self, x: f64, y: f64) -> Result<(), ControllerError> {
        self.document_point(x, y)?;
        self.pointer_up()?;
        self.modifiers = InputModifiers::default();
        self.last_pointer = Some((x, y));
        self.begin_pan(
            PointerInput {
                x,
                y,
                pressure: Pressure::FULL,
            },
            true,
        )?;
        Ok(())
    }

    pub fn end_temporary_pan(&mut self) -> Result<(), ControllerError> {
        if matches!(
            self.drag,
            Some(ActiveDrag::Tool {
                temporary: true,
                ..
            })
        ) {
            self.pointer_up()?;
        }
        Ok(())
    }

    fn end_move_pixels_drag(&mut self) -> Result<(), ControllerError> {
        if let Some(ActiveDrag::Tool {
            state: ToolState::MovePixels(tool),
            ..
        }) = &self.drag
        {
            tool.end(&mut self.document)?;
            self.clear_gesture();
        }
        Ok(())
    }

    fn finish_moving_pixels(&mut self) -> Result<bool, ControllerError> {
        self.end_move_pixels_drag()?;
        let finished = self.document.has_floating() && self.document.finish_pixels()?;
        self.edit_state.pixel_pivot = None;
        Ok(finished)
    }

    /// Release or capture loss commits strokes, pixel drags and selection drags.
    /// Shapes and lines remain editable.
    pub fn pointer_up(&mut self) -> Result<(), ControllerError> {
        let sampled = matches!(self.legacy_gesture(), Some(Gesture::Sample))
            && self.pick.as_ref().is_some_and(ColorPick::sampled);
        self.finish_stroke()?;
        self.end_move_pixels_drag()?;
        self.finish_selection_drag()?;
        self.clear_gesture();
        self.pick = None;
        if sampled {
            match self.settings.picker.after_click {
                AfterClick::DoNotSwitch => {}
                AfterClick::PreviousTool => self.set_tool(self.previous_tool)?,
                AfterClick::SwitchToPencil => self.set_tool(Tool::Pencil)?,
            }
        }
        Ok(())
    }

    /// Cancels pointer input without leaving an active drag.
    /// Interrupting sampling or viewport panning preserves the editable shape
    /// and selected color. Interrupted strokes and lines commit; shape gestures discard
    /// their preview. Pixel drags commit and selection drags are discarded.
    pub fn cancel_pointer(&mut self) -> Result<(), ControllerError> {
        if self.tool == Tool::LineCurve {
            return self.finish_edit().map(|_| ());
        }
        let result = if self.move_pixels_gesture().is_some() {
            let result = self.end_move_pixels_drag();
            if result.is_err() {
                self.cancel();
            }
            result
        } else if matches!(
            self.drag,
            Some(ActiveDrag::Tool {
                state: ToolState::Brush(_),
                ..
            })
        ) {
            self.finish_stroke().map(|_| ())
        } else if matches!(
            self.tool,
            Tool::MovePixels
                | Tool::RectangleSelect
                | Tool::EllipseSelect
                | Tool::LassoSelect
                | Tool::MagicWand
        ) || matches!(self.legacy_gesture(), Some(Gesture::Sample))
            || matches!(
                self.drag,
                Some(ActiveDrag::Tool {
                    state: ToolState::Pan(_),
                    ..
                })
            )
        {
            self.clear_gesture();
            self.pick = None;
            Ok(())
        } else {
            self.cancel();
            Ok(())
        };
        self.modifiers = InputModifiers::default();
        self.last_pointer = None;
        result
    }

    /// Finishes the current edit, or deselects with an idle selection tool.
    pub fn commit(&mut self) -> Result<bool, ControllerError> {
        let deselect = matches!(
            self.tool,
            Tool::RectangleSelect | Tool::EllipseSelect | Tool::LassoSelect | Tool::MagicWand
        ) && !self.is_dragging()
            && self.has_selection();
        let changed = self.finish_edit()?;
        if deselect {
            self.document.deselect_all()?;
        }
        Ok(changed || deselect)
    }

    fn finish_edit(&mut self) -> Result<bool, ControllerError> {
        let stroke_changed = self.finish_stroke()?;
        let pixels_finished = self.finish_moving_pixels()?;
        let selection_changed = self.finish_selection_drag()?;
        self.clear_gesture();
        self.pick = None;
        let changed = self.document.commit_line()?
            || self.document.commit_shape()?
            || stroke_changed
            || pixels_finished
            || selection_changed;
        self.edit_state = EditState::default();
        Ok(changed)
    }

    pub fn cancel(&mut self) {
        if self.rectangle_select_gesture().is_some() {
            let _ = self.finish_selection_drag();
            return;
        }
        if self.tool == Tool::MovePixels {
            if self.move_pixels_gesture().is_some()
                && let Some(ActiveDrag::Tool {
                    state: ToolState::MovePixels(tool),
                    ..
                }) = self.drag.take()
            {
                tool.cancel(&mut self.tool_cx());
            } else {
                // Keep the existing infallible Esc entry point. A failed finish
                // preserves the floating edit so it can be retried with Finish.
                let _ = self.finish_moving_pixels();
            }
            return;
        }
        self.clear_gesture();
        self.pick = None;
        self.document.cancel_line();
        self.document.cancel_shape();
        self.edit_state = EditState::default();
    }
}
