use crate::{Document, Error, HistoryLabel, HistoryStep, State};

impl Document {
    pub fn undo_len(&self) -> usize {
        self.history.position()
    }
    pub fn redo_len(&self) -> usize {
        self.history.redo_len()
    }
    pub fn history_position(&self) -> usize {
        self.history.position()
    }
    pub fn history_generation(&self) -> u64 {
        self.history.generation()
    }
    pub fn history_structure_generation(&self) -> u64 {
        self.history.structure_generation()
    }
    pub fn history_len(&self) -> usize {
        self.history.len()
    }
    pub fn history_cleanup_pending(&self) -> bool {
        self.history.cleanup_pending()
    }
    pub fn history_storage_bytes(&self) -> u64 {
        self.history.bytes()
    }
    /// Set a scratch directory before the first successful edit. The directory
    /// must already exist; an inaccessible path fails the edit without data loss.
    pub fn set_history_directory(
        &mut self,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), Error> {
        self.history.set_directory(path.as_ref())
    }
    pub fn history_step(&self, index: usize) -> Option<HistoryStep> {
        Some(HistoryStep {
            label: self.history.label(index)?,
            is_current: index == self.history.position(),
            is_redo: index > self.history.position(),
        })
    }
    pub fn history_steps(&self) -> Vec<HistoryStep> {
        (0..self.history_len())
            .filter_map(|i| self.history_step(i))
            .collect()
    }
    /// Restore the requested state directly; distant jumps do not deserialize
    /// every intervening edit or grow the redo stack by replaying operations.
    pub fn go_to_history_step(&mut self, index: usize) -> Result<bool, Error> {
        if index >= self.history_len() {
            return Err(Error::InvalidHistoryStep);
        }
        self.reject_active_stroke()?;
        if self.active.is_some() {
            return Err(Error::ActiveShape);
        }
        if let Some(state) = self.history.navigate(&self.state, index)? {
            self.state = state;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    pub(crate) fn checkpoint(&mut self, before: State, label: HistoryLabel) -> Result<(), Error> {
        if before == self.state {
            return Ok(());
        }
        if let Err(error) = self.history.checkpoint(&before, &self.state, label) {
            self.state = before;
            return Err(error);
        }
        Ok(())
    }

    pub fn undo(&mut self) -> Result<bool, Error> {
        self.reject_active_stroke()?;
        self.commit_shape()?;
        let Some(target) = self.history_position().checked_sub(1) else {
            return Ok(false);
        };
        self.go_to_history_step(target)
    }
    pub fn redo(&mut self) -> Result<bool, Error> {
        self.reject_active_stroke()?;
        if self.active.is_some() {
            return Err(Error::ActiveShape);
        }
        if self.redo_len() == 0 {
            return Ok(false);
        }
        self.go_to_history_step(self.history_position() + 1)
    }
}
