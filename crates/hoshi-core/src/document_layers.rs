use std::sync::Arc;

use crate::{Color, Document, Error, HistoryLabel, Layer, MAX_LAYERS, PixelStore};

impl Document {
    pub(crate) fn editable(&self, layer: usize) -> Result<(), Error> {
        if layer >= self.state.layers.len() {
            return Err(Error::InvalidLayer);
        }
        self.reject_live_edit()
    }

    /// Selecting a different layer first commits the active shape.
    pub fn select_layer(&mut self, layer: usize) -> Result<(), Error> {
        if layer >= self.state.layers.len() {
            return Err(Error::InvalidLayer);
        }
        self.reject_active_stroke()?;
        if layer != self.state.selected {
            self.commit_shape()?;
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
                name: name.into(),
                visible: true,
                opacity: 255,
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
        self.state
            .layers
            .try_reserve(1)
            .map_err(|_| Error::MemoryLimit)?;
        self.finish_pixels()?;
        let source = self.state.layers.get(layer).ok_or(Error::InvalidLayer)?;
        let duplicate = Layer {
            name: name.into(),
            visible: source.visible,
            opacity: source.opacity,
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
        self.finish_pixels()?;
        let before = self.state.clone();
        self.state.layers[layer].name = name.into();
        self.checkpoint(before, HistoryLabel::RenameLayer)?;
        Ok(())
    }

    pub fn set_layer_properties(
        &mut self,
        layer: usize,
        visible: bool,
        opacity: u8,
    ) -> Result<(), Error> {
        self.editable(layer)?;
        self.finish_pixels()?;
        let before = self.state.clone();
        self.state.layers[layer].visible = visible;
        self.state.layers[layer].opacity = opacity;
        self.checkpoint(before, HistoryLabel::LayerProperties)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BrushTip, StrokeBlend, StrokeStyle, geometry, history_store};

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
