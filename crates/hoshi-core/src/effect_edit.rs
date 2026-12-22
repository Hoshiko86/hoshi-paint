use std::sync::Arc;

use crate::active_edit::{ActiveEdit, EffectPreview};
use crate::effects::{Effect, EffectError, Params, render_layer};
use crate::{Document, Error};

impl Document {
    /// Renders the selected layer and captures selection coverage for a live preview.
    pub fn begin_effect(
        &mut self,
        effect: &'static dyn Effect,
        params: Params,
    ) -> Result<(), EffectError> {
        self.reject_live_edit()?;
        let layer = self.selected_layer();
        let source = self
            .layers()
            .get(layer)
            .ok_or(Error::InvalidLayer)?
            .pixels();
        // Render before prepare_preview finalizes floating pixels so a failed
        // render cannot add a history step. Sample the same placement it will commit.
        let placed = self
            .state
            .floating
            .as_ref()
            .filter(|floating| floating.layer == layer)
            .map(|floating| floating.finished_layer(source, self.pixel_resampling))
            .transpose()?;
        let rendered = render_layer(effect, &params, placed.as_ref().unwrap_or(source))?;
        drop(placed);
        let preview_clip = self.prepare_preview()?;
        self.active = Some(ActiveEdit::Effect(EffectPreview {
            layer,
            effect,
            params,
            preview_clip,
            rendered,
        }));
        Ok(())
    }

    /// Re-renders from the committed layer, keeping the previous preview on failure.
    pub fn set_effect_params(&mut self, params: Params) -> Result<(), EffectError> {
        let Some(ActiveEdit::Effect(active)) = &mut self.active else {
            return Err(Error::NoActiveEffect.into());
        };
        let source = self
            .state
            .layers
            .get(active.layer)
            .ok_or(Error::InvalidLayer)?;
        active.rendered = render_layer(active.effect, &params, source.pixels())?;
        active.params = params;
        Ok(())
    }

    /// Commits one clipped adjustment, returning false for an unchanged layer.
    /// A failed commit keeps the preview available for retry.
    pub fn commit_effect(&mut self) -> Result<bool, EffectError> {
        let Some(ActiveEdit::Effect(active)) = &self.active else {
            return Err(Error::NoActiveEffect.into());
        };
        if self.live_edit_bounds().is_none() {
            self.cancel_effect();
            return Ok(false);
        }
        let source = self
            .layers()
            .get(active.layer)
            .ok_or(Error::InvalidLayer)?
            .pixels();
        // Share the rendered tiles with the preview until the checkpoint succeeds.
        let pixels = self.clip_to_selection(
            source,
            active.rendered.clone(),
            active.preview_clip.as_ref(),
        )?;
        let changed = &pixels != source;
        if changed {
            let before = self.state.clone();
            self.state
                .layers
                .get_mut(active.layer)
                .ok_or(Error::InvalidLayer)?
                .pixels = Arc::new(pixels);
            self.checkpoint(before, active.effect.history_label())?;
        }
        self.cancel_effect();
        Ok(changed)
    }

    /// Discards only an effect preview without recording history.
    pub fn cancel_effect(&mut self) {
        if self.has_effect_preview() {
            self.active = None;
        }
    }

    /// Returns whether an adjustment is being previewed.
    pub fn has_effect_preview(&self) -> bool {
        matches!(self.active, Some(ActiveEdit::Effect(_)))
    }
}
