use super::{Controller, ControllerError, EditState, ParallelRenderer};
use hoshi_core::effects::{Effect, Params, auto_level_effect, auto_level_params, defaults};

impl Controller {
    /// Counts visible source pixels without changing the active effect preview or history.
    pub fn effect_histogram(&self) -> Result<hoshi_core::effects::RgbHistogram, ControllerError> {
        let source = self.document.effect_source()?;
        Ok(hoshi_core::effects::rgb_histogram(&source))
    }

    /// Computes shared Levels endpoints from the active source without changing its preview.
    pub fn levels_auto_params(&self) -> Result<Params, ControllerError> {
        let source = self.document.effect_source()?;
        Ok(hoshi_core::effects::levels_auto_params(&source))
    }

    /// Stretches the active layer once and saves the computed endpoints for repeat.
    pub fn auto_level(&mut self) -> Result<bool, ControllerError> {
        self.cancel_effect();
        self.pointer_up()?;
        self.finish_edit_keep_floating()?;
        let params = auto_level_params(&self.document.effect_source()?);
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

    /// Finishes other live edits and previews the effect over the staged pixel placement.
    pub fn begin_effect(
        &mut self,
        effect: &'static dyn Effect,
        params: Params,
    ) -> Result<(), ControllerError> {
        self.cancel_effect();
        self.pointer_up()?;
        self.finish_edit_keep_floating()?;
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

    /// Commits the staged placement and effect if pixels changed, reporting whether they did.
    pub fn apply_effect(&mut self) -> Result<bool, ControllerError> {
        let changed = self.document.commit_effect()?;
        if !self.document.has_floating() {
            self.edit_state = EditState::default();
        }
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
