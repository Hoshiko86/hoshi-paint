use super::{Controller, ControllerError, EditState, HistoryStep, InputModifiers};

impl Controller {
    pub fn history_steps(&self) -> Vec<HistoryStep> {
        self.document.history_steps()
    }

    pub fn history_position(&self) -> usize {
        self.document.history_position()
    }

    pub fn go_to_history_step(&mut self, index: usize) -> Result<bool, ControllerError> {
        // Reject live previews before ending any active gesture. History row
        // navigation is explicit, unlike the toolbar's commit-then-undo action.
        let changed = self.document.go_to_history_step(index)?;
        self.composite_cache.get_mut().sync_size(&self.document);
        self.clear_gesture();
        self.pick = None;
        self.modifiers = InputModifiers::default();
        self.last_pointer = None;
        self.edit_state = EditState::default();
        Ok(changed)
    }

    pub fn undo(&mut self) -> Result<bool, ControllerError> {
        self.finish_stroke()?;
        self.end_move_pixels_drag()?;
        self.clear_gesture();
        self.pick = None;
        let changed = self.document.undo()?;
        self.composite_cache.get_mut().sync_size(&self.document);
        if changed {
            self.edit_state.pixel_pivot = None;
        }
        Ok(changed)
    }

    pub fn redo(&mut self) -> Result<bool, ControllerError> {
        self.finish_stroke()?;
        self.end_move_pixels_drag()?;
        self.clear_gesture();
        self.pick = None;
        let changed = self.document.redo()?;
        self.composite_cache.get_mut().sync_size(&self.document);
        if changed {
            self.edit_state.pixel_pivot = None;
        }
        Ok(changed)
    }
}
