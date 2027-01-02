//! Raster layer properties and shared pixel storage.

use std::sync::Arc;

use crate::{BlendMode, PixelStore};

/// Layer settings that can be applied together in one history step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerProperties {
    /// Whether the layer participates in compositing.
    pub visible: bool,
    /// Layer opacity from 0 (transparent) to 255 (opaque).
    pub opacity: u8,
    /// Stored blend mode, currently ignored by compositing.
    pub blend_mode: BlendMode,
}

/// A raster layer in [`crate::Document::layers`] (bottom first), edited through document operations with one history entry per edit.
/// [`crate::Document::add_layer`] adds a transparent, visible, document-sized layer at opacity 255.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub(crate) name: String,
    pub(crate) visible: bool,
    pub(crate) opacity: u8,
    pub(crate) blend_mode: BlendMode,
    pub(crate) pixels: Arc<PixelStore>,
}

impl Layer {
    /// Returns the stored, unvalidated name; the controller validates names.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Returns whether the layer participates in compositing; hidden layers are skipped.
    pub fn visible(&self) -> bool {
        self.visible
    }
    /// Returns opacity (0 transparent, 255 opaque), multiplied by each pixel's alpha during compositing.
    pub fn opacity(&self) -> u8 {
        self.opacity
    }
    /// Returns the stored blend mode.
    pub fn blend_mode(&self) -> BlendMode {
        self.blend_mode
    }
    /// Returns the settings accepted by [`crate::Document::apply_layer_properties`].
    pub fn properties(&self) -> LayerProperties {
        LayerProperties {
            visible: self.visible,
            opacity: self.opacity,
            blend_mode: self.blend_mode,
        }
    }
    /// Borrows document-sized sparse, copy-on-write pixels shared with history; reading never copies.
    pub fn pixels(&self) -> &PixelStore {
        &self.pixels
    }
}
