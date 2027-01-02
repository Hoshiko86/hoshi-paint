use std::sync::Arc;

use crate::{
    BlendMode, Color, Document, Error, HistoryLabel, Layer, LayerProperties, MAX_LAYERS,
    MemoryReservation, PixelStore, State, TILE_SIZE,
};

fn checked_layer_name(name: impl Into<String>) -> Result<String, Error> {
    let name = name.into();
    if !crate::project::valid_layer_name(&name) {
        return Err(Error::InvalidLayerName);
    }
    Ok(name)
}

impl Document {
    pub(crate) fn editable(&self, layer: usize) -> Result<(), Error> {
        if layer >= self.state.layers.len() {
            return Err(Error::InvalidLayer);
        }
        self.reject_live_edit()
    }

    /// Selecting a different layer first commits the active shape, line, or gradient.
    pub fn select_layer(&mut self, layer: usize) -> Result<(), Error> {
        if layer >= self.state.layers.len() {
            return Err(Error::InvalidLayer);
        }
        self.reject_active_stroke()?;
        if layer != self.state.selected {
            self.commit_shape()?;
            self.commit_line()?;
            self.commit_gradient()?;
            self.finish_pixels()?;
            self.state.selected = layer;
        }
        Ok(())
    }

    /// Inserts a transparent layer directly above the selected layer and selects it.
    pub fn add_layer(&mut self, name: impl Into<String>) -> Result<usize, Error> {
        self.editable(self.state.selected)?;
        if self.state.layers.len() >= MAX_LAYERS {
            return Err(Error::LayerLimit);
        }
        let name = checked_layer_name(name)?;
        self.state
            .layers
            .try_reserve(1)
            .map_err(|_| Error::MemoryLimit)?;
        self.finish_pixels()?;
        let before = self.state.clone();
        let index = self.state.selected + 1;
        self.state.layers.insert(
            index,
            Layer {
                name,
                visible: true,
                opacity: 255,
                blend_mode: BlendMode::Normal,
                pixels: Arc::new(PixelStore::new(
                    self.width(),
                    self.height(),
                    Color::TRANSPARENT,
                )),
            },
        );
        self.state.selected = index;
        self.checkpoint(before, HistoryLabel::AddLayer)?;
        Ok(index)
    }

    /// Imports pixels above the selected layer, growing the canvas at the right and bottom
    /// as needed. Growth and insertion share one undo step.
    pub fn import_layer(&mut self, pixels: &PixelStore, name: &str) -> Result<(), Error> {
        self.editable(self.state.selected)?;
        if self.state.layers.len() >= MAX_LAYERS {
            return Err(Error::LayerLimit);
        }
        let name = checked_layer_name(name)?;
        Self::validate_image_size(pixels.width(), pixels.height())?;
        let width = self.width().max(pixels.width());
        let height = self.height().max(pixels.height());
        Self::validate_image_size(width, height)?;

        let finished = self.stage_finished_pixels()?;
        let mut next = finished.as_ref().unwrap_or(&self.state).clone();
        next.layers.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
        if (width, height) != (next.width, next.height) {
            for layer in &mut next.layers {
                layer.pixels = Arc::new(padded_pixels(&layer.pixels, width, height)?);
            }
            next.width = width;
            next.height = height;
            next.selection = None;
        }
        next.selected += 1;
        next.layers.insert(
            next.selected,
            Layer {
                name,
                visible: true,
                opacity: 255,
                blend_mode: BlendMode::Normal,
                pixels: Arc::new(padded_pixels(pixels, width, height)?),
            },
        );
        self.history.checkpoint_with_finished_pixels(
            &self.state,
            finished.as_ref(),
            &next,
            HistoryLabel::ImportFromFile,
        )?;
        self.state = next;
        Ok(())
    }

    // Keep the floating edit live until both history entries can be published.
    fn stage_finished_pixels(&self) -> Result<Option<State>, Error> {
        let Some(floating) = &self.state.floating else {
            return Ok(None);
        };
        let mut state = self.state.clone();
        let layer = state
            .layers
            .get_mut(floating.layer)
            .ok_or(Error::InvalidLayer)?;
        layer.pixels = Arc::new(floating.finished_layer(&layer.pixels, self.pixel_resampling)?);
        state.floating = None;
        Ok(Some(state))
    }

    /// Duplicates a layer directly above the original and selects the copy.
    pub fn duplicate_layer(
        &mut self,
        layer: usize,
        name: impl Into<String>,
    ) -> Result<usize, Error> {
        self.editable(layer)?;
        if self.state.layers.len() >= MAX_LAYERS {
            return Err(Error::LayerLimit);
        }
        let name = checked_layer_name(name)?;
        self.state
            .layers
            .try_reserve(1)
            .map_err(|_| Error::MemoryLimit)?;
        self.finish_pixels()?;
        let source = self.state.layers.get(layer).ok_or(Error::InvalidLayer)?;
        let duplicate = Layer {
            name,
            visible: source.visible,
            opacity: source.opacity,
            blend_mode: source.blend_mode,
            pixels: Arc::clone(&source.pixels),
        };
        let before = self.state.clone();
        let index = layer + 1;
        self.state.layers.insert(index, duplicate);
        self.state.selected = index;
        self.checkpoint(before, HistoryLabel::DuplicateLayer)?;
        Ok(index)
    }

    pub fn delete_layer(&mut self, layer: usize) -> Result<(), Error> {
        self.editable(layer)?;
        if self.state.layers.len() == 1 {
            return Err(Error::LastLayer);
        }
        self.finish_pixels()?;
        let before = self.state.clone();
        self.state.layers.remove(layer);
        if self.state.selected > layer {
            self.state.selected -= 1;
        }
        self.state.selected = self.state.selected.min(self.state.layers.len() - 1);
        self.checkpoint(before, HistoryLabel::DeleteLayer)?;
        Ok(())
    }

    pub fn rename_layer(&mut self, layer: usize, name: impl Into<String>) -> Result<(), Error> {
        self.editable(layer)?;
        let name = checked_layer_name(name)?;
        self.finish_pixels()?;
        let before = self.state.clone();
        self.state.layers[layer].name = name;
        self.checkpoint(before, HistoryLabel::RenameLayer)?;
        Ok(())
    }

    /// Updates visibility and opacity while preserving the stored blend mode.
    pub fn set_layer_properties(
        &mut self,
        layer: usize,
        visible: bool,
        opacity: u8,
    ) -> Result<(), Error> {
        let current = self.state.layers.get(layer).ok_or(Error::InvalidLayer)?;
        self.apply_layer_properties(
            layer,
            LayerProperties {
                visible,
                opacity,
                blend_mode: current.blend_mode,
            },
        )
    }

    /// Finishes floating pixels and records changed layer settings in one history entry.
    pub fn apply_layer_properties(
        &mut self,
        layer: usize,
        properties: LayerProperties,
    ) -> Result<(), Error> {
        self.editable(layer)?;
        let finished = self.stage_finished_pixels()?;
        let mut updated = finished.as_ref().unwrap_or(&self.state).clone();
        let target = updated.layers.get_mut(layer).ok_or(Error::InvalidLayer)?;
        if target.properties() == properties {
            if finished.is_some() {
                self.history
                    .checkpoint(&self.state, &updated, HistoryLabel::FinishPixels)?;
                self.state = updated;
            }
            return Ok(());
        }
        target.visible = properties.visible;
        target.opacity = properties.opacity;
        target.blend_mode = properties.blend_mode;
        self.history.checkpoint_with_finished_pixels(
            &self.state,
            finished.as_ref(),
            &updated,
            HistoryLabel::LayerProperties,
        )?;
        self.state = updated;
        Ok(())
    }

    /// Finishes floating pixels, merges the layer into its neighbor below, and selects the result.
    /// An invalid index or a failed merge leaves the document and its history intact.
    pub fn merge_layer_down(&mut self, layer: usize) -> Result<(), Error> {
        let lower_index = layer.checked_sub(1).ok_or(Error::InvalidLayer)?;
        self.editable(layer)?;

        let finished = self.stage_finished_pixels()?;
        let mut merged = finished.as_ref().unwrap_or(&self.state).clone();
        let upper = merged.layers.remove(layer);
        let lower = merged
            .layers
            .get_mut(lower_index)
            .ok_or(Error::InvalidLayer)?;
        if upper.visible && upper.opacity != 0 {
            lower.pixels = Arc::new(merge_pixels(&upper, &lower.pixels)?);
        }
        merged.selected = lower_index;
        self.history.checkpoint_with_finished_pixels(
            &self.state,
            finished.as_ref(),
            &merged,
            HistoryLabel::MergeLayerDown,
        )?;
        self.state = merged;
        Ok(())
    }

    pub fn move_layer(&mut self, from: usize, to: usize) -> Result<(), Error> {
        self.editable(from)?;
        self.editable(to)?;
        if from == to {
            return Ok(());
        }
        self.finish_pixels()?;
        let before = self.state.clone();
        let layer = self.state.layers.remove(from);
        self.state.layers.insert(to, layer);
        self.state.selected = if self.state.selected == from {
            to
        } else if from < self.state.selected && self.state.selected <= to {
            self.state.selected - 1
        } else if to <= self.state.selected && self.state.selected < from {
            self.state.selected + 1
        } else {
            self.state.selected
        };
        self.checkpoint(before, HistoryLabel::ReorderLayer)?;
        Ok(())
    }
}

fn padded_pixels(source: &PixelStore, width: u32, height: u32) -> Result<PixelStore, Error> {
    if (source.width(), source.height()) == (width, height) {
        // The new layer owns its store and shares tiles until the first write.
        return Ok(source.clone());
    }
    let mut padded = PixelStore::new(width, height, Color::TRANSPARENT);
    let mut copy_rect = |(left, top, right, bottom)| {
        for y in top..bottom {
            for x in left..right {
                padded.set(x, y, source.get(x, y))?;
            }
        }
        Ok::<(), Error>(())
    };
    if source.background() == Color::TRANSPARENT {
        source.allocated_rects().try_for_each(copy_rect)?;
    } else {
        // As in resize_canvas, preflight materializing the uniform background.
        let area = u64::from(source.width()) * u64::from(source.height());
        drop(MemoryReservation::new(area * 4)?);
        copy_rect((0, 0, source.width(), source.height()))?;
    }
    Ok(padded)
}

fn merge_pixels(upper: &Layer, lower: &PixelStore) -> Result<PixelStore, Error> {
    let source = &upper.pixels;
    // ADR 0004 slice 5: use the upper layer's blend mode here.
    let blend = |source: Color, destination| source.over(destination, upper.opacity);
    let mut merged = if source.background().a == 0 {
        lower.clone()
    } else {
        let mut pixels = PixelStore::new(
            lower.width(),
            lower.height(),
            blend(source.background(), lower.background()),
        );
        // The new background already covers positions uniform in both stores.
        for (tx, ty) in lower.tile_positions() {
            blend_tile(source, lower, &mut pixels, tx, ty, blend)?;
        }
        pixels
    };

    for (tx, ty) in source.tile_positions() {
        blend_tile(source, lower, &mut merged, tx, ty, blend)?;
    }
    Ok(merged)
}

fn blend_tile(
    source: &PixelStore,
    lower: &PixelStore,
    merged: &mut PixelStore,
    tx: u32,
    ty: u32,
    blend: impl Fn(Color, Color) -> Color,
) -> Result<(), Error> {
    let left = tx * TILE_SIZE;
    let top = ty * TILE_SIZE;
    for y in top..(top + TILE_SIZE).min(lower.height()) {
        for x in left..(left + TILE_SIZE).min(lower.width()) {
            // PixelStore reserves each new tile before writing, including copy-on-write tiles.
            merged.set(x, y, blend(source.get(x, y), lower.get(x, y)))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BrushTip, StrokeBlend, StrokeStyle, geometry, history_store};

    #[test]
    fn merge_down_only_replaces_overlapping_lower_tile_storage() {
        let mut document = Document::new(2 * TILE_SIZE + 1, 1).unwrap();
        let red = Color::rgba(255, 0, 0, 255);
        let blue = Color::rgba(0, 0, 255, 255);
        let lower = Arc::make_mut(&mut document.state.layers[0].pixels);
        for x in [0, TILE_SIZE, 2 * TILE_SIZE] {
            lower.set(x, 0, red).unwrap();
        }
        document.add_layer("Ink").unwrap();
        Arc::make_mut(&mut document.state.layers[1].pixels)
            .set(TILE_SIZE, 0, blue)
            .unwrap();
        let ids = |doc: &Document| {
            let mut tiles: Vec<_> = doc.layers()[0]
                .pixels()
                .shared_tiles()
                .map(|(tx, _, tile)| (tx, tile.id()))
                .collect();
            tiles.sort_unstable();
            tiles
        };
        let before = ids(&document);
        document.merge_layer_down(1).unwrap();
        let after = ids(&document);
        assert_eq!(after.len(), 3);
        assert_eq!(after[0], before[0]);
        assert_ne!(after[1], before[1]);
        assert_eq!(after[2], before[2]);
        assert_eq!(document.layers()[0].pixels().get(TILE_SIZE, 0), blue);
    }

    #[test]
    fn merge_down_composites_the_uniform_background_and_tiles_from_both_layers() {
        let mut document = Document::new(2 * TILE_SIZE + 1, 1).unwrap();
        let red = Color::rgba(255, 0, 0, 255);
        let blue = Color::rgba(0, 0, 255, 255);
        Arc::make_mut(&mut document.state.layers[0].pixels)
            .set(0, 0, red)
            .unwrap();
        document.add_layer("Ink").unwrap();
        let mut upper = PixelStore::new(document.width(), 1, blue);
        upper.set(TILE_SIZE, 0, red).unwrap();
        document.state.layers[1].pixels = Arc::new(upper);
        document.set_layer_properties(1, true, 128).unwrap();

        let before = document.composite(false);
        document.merge_layer_down(1).unwrap();
        let pixels = document.layers()[0].pixels();
        assert_eq!(pixels.background(), Color::rgba(0, 0, 255, 128));
        assert_eq!(pixels.tile_positions().count(), 2);
        assert_eq!(document.composite(false), before);
    }

    #[test]
    fn layer_sanity_bound_rejects_edits_and_oversized_history_records() {
        let mut document = Document::new(1, 1).unwrap();
        let layer = document.state.layers[0].clone();
        document.state.layers.resize(MAX_LAYERS, layer.clone());
        let before = document.snapshot();

        assert_eq!(document.add_layer("extra"), Err(Error::LayerLimit));
        assert_eq!(document.duplicate_layer(0, "extra"), Err(Error::LayerLimit));
        assert_eq!(document.snapshot(), before);
        assert!(before.same_storage_as(&document));
        assert_eq!(document.selected_layer(), 0);
        assert_eq!(document.undo_len(), 0);
        assert_eq!(document.redo_len(), 0);

        let mut store = history_store::HistoryStore::new(None).unwrap();
        let records = store.archive_many(&[&document.state]).unwrap();
        assert_eq!(store.restore(records[0]).unwrap().layers.len(), MAX_LAYERS);

        document.state.layers.push(layer);
        let records = store.archive_many(&[&document.state]).unwrap();
        assert!(matches!(
            store.restore(records[0]),
            Err(Error::HistoryCorrupt)
        ));
    }

    #[test]
    fn duplicate_shares_pixels_until_the_copy_is_edited() {
        let mut document = Document::new(8, 8).unwrap();
        let point = geometry::Point::new(2.5, 2.5);
        let style = StrokeStyle {
            tip: BrushTip::DEFAULT,
            blend: StrokeBlend::Paint(Color::rgba(0, 0, 0, 255)),
        };
        document.begin_stroke(style, point).unwrap();
        assert!(document.commit_stroke().unwrap());
        assert_eq!(
            document.duplicate_layer(7, "Invalid"),
            Err(Error::InvalidLayer)
        );
        assert_eq!(document.duplicate_layer(0, "Copy").unwrap(), 1);
        assert!(Arc::ptr_eq(
            &document.state.layers[0].pixels,
            &document.state.layers[1].pixels
        ));
        let erase = StrokeStyle {
            blend: StrokeBlend::Erase,
            ..style
        };
        document.begin_stroke(erase, point).unwrap();
        assert!(document.commit_stroke().unwrap());
        assert_eq!(document.layers()[0].pixels().get(2, 2).a, 255);
        assert_eq!(document.layers()[1].pixels().get(2, 2).a, 0);
    }
}
