use super::{Controller, ControllerError};
use hoshi_core::effects::{Effect, Params};

impl Controller {
    /// Finishes live edits and replaces any existing preview with a synchronous render.
    pub fn begin_effect(
        &mut self,
        effect: &'static dyn Effect,
        params: Params,
    ) -> Result<(), ControllerError> {
        self.cancel_effect();
        self.pointer_up()?;
        self.finish_edit()?;
        self.document.begin_effect(effect, params)?;
        Ok(())
    }

    /// Re-renders the active effect, preserving the previous preview on failure.
    pub fn set_effect_params(&mut self, params: Params) -> Result<(), ControllerError> {
        self.document.set_effect_params(params)?;
        Ok(())
    }

    /// Commits one history entry if the effect changed pixels and reports whether it did.
    pub fn apply_effect(&mut self) -> Result<bool, ControllerError> {
        Ok(self.document.commit_effect()?)
    }

    /// Discards the effect preview without changing history.
    pub fn cancel_effect(&mut self) {
        self.document.cancel_effect();
    }

    /// Returns whether the document is previewing an effect.
    pub fn has_effect_preview(&self) -> bool {
        self.document.has_effect_preview()
    }
}
