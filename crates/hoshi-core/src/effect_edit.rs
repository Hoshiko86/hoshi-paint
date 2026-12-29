use std::sync::Arc;

use crate::active_edit::{ActiveEdit, EffectPreview};
use crate::effects::{Effect, EffectError, EffectRenderer, Params, SerialRenderer};
use crate::mask::MaskStore;
use crate::{Document, Error, MemoryReservation, PixelStore};

fn render_preview(
    renderer: &dyn EffectRenderer,
    effect: &dyn Effect,
    params: &Params,
    source: &PixelStore,
    clip: Option<&MaskStore>,
) -> Result<PixelStore, EffectError> {
    let Some(mask) = clip else {
        return renderer.render(effect, params, source, None);
    };
    // Selection masks store only tiles with nonzero coverage, in hash order.
    let count = mask.stored_tiles().count();
    let _reservation = MemoryReservation::new((count * size_of::<(u32, u32)>()) as u64)
        .map_err(|_| EffectError::MemoryLimit)?;
    let mut positions = Vec::new();
    positions
        .try_reserve_exact(count)
        .map_err(|_| EffectError::MemoryLimit)?;
    positions.extend(mask.stored_tiles().map(|(position, _)| position));
    positions.sort_unstable_by_key(|&(x, y)| (y, x));
    renderer.render(effect, params, source, Some(&positions))
}

impl Document {
    /// Returns the selected layer with floating pixels placed, without changing history or state.
    pub fn effect_source(&self) -> Result<PixelStore, Error> {
        self.effect_layer(self.selected_layer())
    }

    fn effect_layer(&self, index: usize) -> Result<PixelStore, Error> {
        let layer = self.layers().get(index).ok_or(Error::InvalidLayer)?;
        match self.state.floating.as_deref() {
            Some(floating) if floating.layer == index => {
                floating.finished_layer(layer.pixels(), self.pixel_resampling)
            }
            // The caller owns the snapshot, sharing unchanged tiles with the layer.
            _ => Ok(layer.pixels().clone()),
        }
    }

    /// Renders the selected layer and captures selection coverage for a live preview.
    pub fn begin_effect(
        &mut self,
        effect: &'static dyn Effect,
        params: Params,
    ) -> Result<(), EffectError> {
        self.begin_effect_with(effect, params, &SerialRenderer)
    }

    /// Begins a preview using the supplied renderer and current selection.
    pub fn begin_effect_with(
        &mut self,
        effect: &'static dyn Effect,
        params: Params,
        renderer: &dyn EffectRenderer,
    ) -> Result<(), EffectError> {
        self.reject_live_edit()?;
        let layer = self.selected_layer();
        let finished = if let Some(floating) = self.state.floating.as_deref() {
            let mut state = Box::new(self.state.clone());
            let target = state
                .layers
                .get_mut(floating.layer)
                .ok_or(Error::InvalidLayer)?;
            target.pixels = Arc::new(self.effect_layer(floating.layer)?);
            state.floating = None;
            Some(state)
        } else {
            None
        };
        let source = finished
            .as_deref()
            .unwrap_or(&self.state)
            .layers
            .get(layer)
            .ok_or(Error::InvalidLayer)?;
        let preview_clip = self.build_preview_clip()?;
        let rendered = render_preview(
            renderer,
            effect,
            &params,
            source.pixels(),
            preview_clip.as_ref(),
        )?;
        self.active = Some(ActiveEdit::Effect(EffectPreview {
            revision: crate::pixels::next_tile_id()?,
            layer,
            effect,
            params,
            preview_clip,
            finished,
            rendered,
        }));
        Ok(())
    }

    /// Re-renders from the original placement, keeping the previous preview on failure.
    pub fn set_effect_params(&mut self, params: Params) -> Result<(), EffectError> {
        self.set_effect_params_with(params, &SerialRenderer)
    }

    /// Replaces the active preview only after the supplied renderer succeeds.
    pub fn set_effect_params_with(
        &mut self,
        params: Params,
        renderer: &dyn EffectRenderer,
    ) -> Result<(), EffectError> {
        let Some(ActiveEdit::Effect(active)) = &mut self.active else {
            return Err(Error::NoActiveEffect.into());
        };
        let source = active
            .finished
            .as_deref()
            .unwrap_or(&self.state)
            .layers
            .get(active.layer)
            .ok_or(Error::InvalidLayer)?;
        let rendered = render_preview(
            renderer,
            active.effect,
            &params,
            source.pixels(),
            active.preview_clip.as_ref(),
        )?;
        if active.params != params {
            active.revision = crate::pixels::next_tile_id()?;
        }
        active.rendered = rendered;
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
        let placement = active.finished.as_deref().unwrap_or(&self.state);
        let source = placement
            .layers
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
            let mut after = placement.clone();
            after
                .layers
                .get_mut(active.layer)
                .ok_or(Error::InvalidLayer)?
                .pixels = Arc::new(pixels);
            self.history.checkpoint_with_finished_pixels(
                &self.state,
                active.finished.as_deref(),
                &after,
                active.effect.history_label(),
            )?;
            self.state = after;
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
