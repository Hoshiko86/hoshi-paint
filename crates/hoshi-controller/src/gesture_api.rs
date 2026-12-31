use super::{
    ActiveDrag, AfterClick, ColorPick, Controller, ControllerError, EditState, Gesture,
    InputModifiers, Tool, ToolState,
};

impl Controller {
    /// Release or capture loss commits strokes, pixel drags and selection drags.
    /// Shapes, lines and nonempty gradients remain editable.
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
    /// and selected color. Interrupted strokes, lines and gradients commit. Shape gestures discard
    /// their preview. Pixel drags commit and selection drags are discarded.
    pub fn cancel_pointer(&mut self) -> Result<(), ControllerError> {
        let result = if matches!(
            self.drag,
            Some(ActiveDrag::Tool {
                state: ToolState::Pan(_),
                temporary: true,
            })
        ) {
            // Temporary panning leaves the preview's tool selected.
            self.clear_gesture();
            Ok(())
        } else if matches!(self.tool, Tool::LineCurve | Tool::Gradient) {
            return self.finish_edit().map(|_| ());
        } else if self.move_pixels_gesture().is_some() {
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
                | Tool::MoveSelection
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

    pub(super) fn finish_edit(&mut self) -> Result<bool, ControllerError> {
        let stroke_changed = self.finish_stroke()?;
        let pixels_finished = self.finish_moving_pixels()?;
        let selection_changed = self.finish_selection_drag()?;
        self.clear_gesture();
        self.pick = None;
        let changed = self.document.commit_line()?
            || self.document.commit_gradient()?
            || self.document.commit_shape()?
            || stroke_changed
            || pixels_finished
            || selection_changed;
        self.edit_state = EditState::default();
        Ok(changed)
    }

    /// Commits other live edits while preserving the floating placement and its pivot.
    pub(super) fn finish_edit_keep_floating(&mut self) -> Result<bool, ControllerError> {
        let stroke_changed = self.finish_stroke()?;
        let selection_changed = self.finish_selection_drag()?;
        self.clear_gesture();
        self.pick = None;
        let changed = self.document.commit_line()?
            || self.document.commit_gradient()?
            || self.document.commit_shape()?
            || stroke_changed
            || selection_changed;
        self.edit_state = EditState {
            pixel_pivot: self.edit_state.pixel_pivot,
            ..EditState::default()
        };
        Ok(changed)
    }

    pub fn cancel(&mut self) {
        if self.document.active_gradient().is_some() {
            self.clear_gesture();
            self.pick = None;
            self.document.cancel_gradient();
            self.edit_state = EditState::default();
            return;
        }
        if self.rectangle_select_gesture().is_some() {
            let _ = self.finish_selection_drag();
            return;
        }
        if self.tool.move_target().is_some() {
            if self.move_pixels_gesture().is_some()
                && let Some(ActiveDrag::Tool {
                    state: ToolState::MovePixels(tool),
                    ..
                }) = self.drag.take()
            {
                tool.cancel(&mut self.tool_cx());
            } else if self.tool == Tool::MovePixels {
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
