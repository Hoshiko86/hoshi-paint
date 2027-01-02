use std::sync::Arc;

use crate::floating::Floating;
use crate::geometry::Affine;
use crate::selection::{CombineMode, Selection, SelectionShape};
use crate::{Color, Document, Error, HistoryLabel, Layer, MAX_LAYERS, PixelStore, State};

fn insert_paste_layer(state: &mut State, name: String) -> Result<(), Error> {
    state
        .layers
        .try_reserve(1)
        .map_err(|_| Error::MemoryLimit)?;
    let index = state.selected + 1;
    state.layers.insert(
        index,
        Layer {
            name,
            visible: true,
            opacity: 255,
            blend_mode: crate::BlendMode::Normal,
            pixels: Arc::new(PixelStore::new(
                state.width,
                state.height,
                Color::TRANSPARENT,
            )),
        },
    );
    state.selected = index;
    Ok(())
}

impl Document {
    /// Places a fitting image as a floating selection, finishing any previous
    /// placement in the same undo step. Errors leave the document unchanged.
    pub fn paste_pixels(&mut self, pixels: &PixelStore, at: (u32, u32)) -> Result<(), Error> {
        self.paste_at(pixels, at, None)
    }

    /// Finishes any floating pixels and pastes above the selected layer in one undo step.
    pub fn paste_into_new_layer(
        &mut self,
        pixels: &PixelStore,
        at: (u32, u32),
        name: impl Into<String>,
    ) -> Result<(), Error> {
        self.paste_at(pixels, at, Some(name.into()))
    }

    fn paste_at(
        &mut self,
        pixels: &PixelStore,
        at: (u32, u32),
        new_layer: Option<String>,
    ) -> Result<(), Error> {
        self.reject_live_edit()?;
        if let Some(name) = &new_layer {
            if self.state.layers.len() >= MAX_LAYERS {
                return Err(Error::LayerLimit);
            }
            if !crate::project::valid_layer_name(name) {
                return Err(Error::InvalidLayerName);
            }
        }
        let (origin, source) = self.paste_source(pixels, at)?;
        let mut next = self.state.clone();
        if let Some(previous) = next.floating.take() {
            let layer = next
                .layers
                .get_mut(previous.layer)
                .ok_or(Error::InvalidLayer)?;
            layer.pixels = Arc::new(previous.finished_layer(&layer.pixels, self.pixel_resampling)?);
        }
        let label = if let Some(name) = new_layer {
            insert_paste_layer(&mut next, name)?;
            HistoryLabel::PasteIntoNewLayer
        } else {
            HistoryLabel::Paste
        };
        let mut floating = Floating::restore(
            next.selected,
            source,
            Arc::new(origin),
            Affine::IDENTITY,
            true,
        )?;
        floating.pasted = true;
        next.selection = Some(Arc::clone(&floating.origin));
        next.floating = Some(Arc::new(floating));
        self.history.checkpoint(&self.state, &next, label)?;
        self.state = next;
        Ok(())
    }

    fn paste_source(
        &self,
        pixels: &PixelStore,
        at: (u32, u32),
    ) -> Result<(Selection, PixelStore), Error> {
        let (width, height) = (pixels.width(), pixels.height());
        let canvas = (self.width(), self.height());
        if pixels.is_empty() {
            return Err(Error::InvalidDimensions);
        }
        if width > canvas.0 || height > canvas.1 {
            return Err(Error::PasteTooLarge { width, height });
        }
        if at.0 > canvas.0 - width || at.1 > canvas.1 - height {
            return Err(Error::InvalidDimensions);
        }
        let origin = Selection::combine(
            None,
            SelectionShape::Rect {
                x: f64::from(at.0),
                y: f64::from(at.1),
                width: f64::from(width),
                height: f64::from(height),
            },
            CombineMode::Replace,
            canvas,
        )?
        .ok_or(Error::InvalidShape)?;
        let mut source = PixelStore::new(canvas.0, canvas.1, Color::TRANSPARENT);
        for y in 0..height {
            for x in 0..width {
                source.set(at.0 + x, at.1 + y, pixels.get(x, y))?;
            }
        }
        Ok((origin, source))
    }
}
