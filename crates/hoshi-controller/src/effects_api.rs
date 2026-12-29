use super::{Controller, ControllerError, ParallelRenderer};
use hoshi_core::effects::{Effect, Params, auto_level_effect, auto_level_params, defaults};

impl Controller {
    /// Stretches the active layer once and saves the computed endpoints for repeat.
    pub fn auto_level(&mut self) -> Result<bool, ControllerError> {
        self.cancel_effect();
        self.pointer_up()?;
        self.finish_edit()?;
        let layer = self
            .document
            .layers()
            .get(self.document.selected_layer())
            .ok_or(hoshi_core::Error::InvalidLayer)?;
        let params = auto_level_params(layer.pixels());
        let effect = auto_level_effect();
        // The schema defaults leave all three channels at 0..=255.
        if params == defaults(effect.schema()) {
            self.last_effect = Some((effect, params));
            return Ok(false);
        }
        self.begin_effect(effect, params)
            .and_then(|()| self.apply_effect())
            .inspect_err(|_| self.cancel_effect())
    }

    /// Finishes live edits and replaces any existing preview with a synchronous render.
    pub fn begin_effect(
        &mut self,
        effect: &'static dyn Effect,
        params: Params,
    ) -> Result<(), ControllerError> {
        self.cancel_effect();
        self.pointer_up()?;
        self.finish_edit()?;
        self.document
            .begin_effect_with(effect, params.clone(), &ParallelRenderer::default())?;
        self.pending_effect = Some((effect, params));
        Ok(())
    }

    /// Re-renders the active effect, preserving the previous preview on failure.
    pub fn set_effect_params(&mut self, params: Params) -> Result<(), ControllerError> {
        self.document
            .set_effect_params_with(params.clone(), &ParallelRenderer::default())?;
        if let Some((_, pending)) = &mut self.pending_effect {
            *pending = params;
        }
        Ok(())
    }

    /// Commits one history entry if the effect changed pixels and reports whether it did.
    pub fn apply_effect(&mut self) -> Result<bool, ControllerError> {
        let changed = self.document.commit_effect()?;
        self.last_effect = self.pending_effect.take();
        Ok(changed)
    }

    /// Discards the effect preview without changing history.
    pub fn cancel_effect(&mut self) {
        self.document.cancel_effect();
        self.pending_effect = None;
    }

    /// Returns the last successfully applied effect, per document because each tab owns a controller.
    pub fn last_effect(&self) -> Option<&'static dyn Effect> {
        self.last_effect.as_ref().map(|(effect, _)| *effect)
    }

    /// Reapplies the last effect with its saved parameters, returning false if absent or unchanged.
    pub fn repeat_effect(&mut self) -> Result<bool, ControllerError> {
        let Some((effect, params)) = &self.last_effect else {
            return Ok(false);
        };
        self.begin_effect(*effect, params.clone())?;
        self.apply_effect().inspect_err(|_| self.cancel_effect())
    }

    /// Returns whether the document is previewing an effect.
    pub fn has_effect_preview(&self) -> bool {
        self.document.has_effect_preview()
    }
}
