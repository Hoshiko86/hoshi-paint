//! UI-independent raster operations with private temporary disk-backed history.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss
    )
)]

use std::sync::Arc;

pub const MAX_DIMENSION: u32 = 262_144;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod active_edit;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod blend;
pub use blend::{BlendMode, blend_pixel};
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod clip;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod color;
mod document_history;
mod document_layers;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod floating;
pub use color::Color;
mod composite_tile;
pub use composite_tile::TileSignature;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
pub mod geometry;
mod layer;
pub use layer::Layer;
mod mask;
mod memory;
mod painting;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod pixels;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod polygon;
mod sampler;
pub use sampler::CompositeSampler;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod selection;
mod selection_api;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod shapes;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod stroke;
pub use memory::{MemoryReservation, configure_memory_budget, memory_budget, memory_usage};
pub use pixels::{PixelStore, TILE_SIZE};
pub use stroke::{BrushTip, Hardness, Pressure, Spacing, StrokeBlend, StrokeStyle, TipShape};
mod history;
mod history_store;
use active_edit::ActiveEdit;
use history::History;
pub use history::HistoryLabel;
use selection::Selection;
pub use selection_api::{SelectionArea, SelectionMode};
/// Defensive bound for project and history readers; the memory budget limits editing.
pub const MAX_LAYERS: usize = 65_535;

#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod line_curve;
mod lines;
pub use line_curve::{CurveKind, LineCap, LineCurve};
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
pub mod effects;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
pub mod rendering;
pub use rendering::{FillPattern, LineStyle, RenderOptions, Shape, ShapeKind, ShapeStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidDimensions,
    InvalidLayer,
    LastLayer,
    InvalidShape,
    ActiveShape,
    NoActiveShape,
    InvalidStroke,
    ActiveStroke,
    NoActiveStroke,
    /// A live pixel drag must be ended or cancelled first.
    ActivePixelDrag,
    /// The operation requires a live pixel drag.
    NoActivePixelDrag,
    LayerLimit,
    InvalidHistoryStep,
    MemoryLimit,
    HistoryIo,
    HistoryCorrupt,
}

/// Developer-facing description for logs and diagnostics. It is not user
/// copy: adapters map each variant to text in their locale catalogs.
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HistoryIo => f.write_str("history store I/O failed"),
            Self::HistoryCorrupt => f.write_str("history record is corrupt or missing"),
            Self::MemoryLimit => f.write_str("memory budget exceeded"),
            _ => write!(f, "{self:?}"),
        }
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    width: u32,
    height: u32,
    resolution: u32,
    layers: Vec<Layer>,
    selected: usize,
    selection: Option<Arc<Selection>>,
    floating: Option<Arc<floating::Floating>>,
}

/// A retained committed state in chronological undo/redo order. The first row
/// is the oldest state still available, not necessarily the original document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryStep {
    pub label: HistoryLabel,
    pub is_current: bool,
    pub is_redo: bool,
}

pub struct Document {
    state: State,
    active: Option<ActiveEdit>,
    history: History,
    pixel_resampling: Resampling,
}

impl Default for Document {
    fn default() -> Self {
        Self::with_validated_size(512, 512)
    }
}

impl Document {
    /// A transparent 96 PPI document with one layer. Its name is a developer
    /// default; applications name it with [`Document::with_layer_name`].
    pub fn new(width: u32, height: u32) -> Result<Self, Error> {
        Self::validate_image_size(width, height)?;
        Ok(Self::with_validated_size(width, height))
    }

    fn with_validated_size(width: u32, height: u32) -> Self {
        let pixels = PixelStore::new(width, height, Color::TRANSPARENT);
        Self {
            state: State {
                width,
                height,
                resolution: 96_000,
                layers: vec![Layer {
                    name: "Background".into(),
                    visible: true,
                    opacity: 255,
                    pixels: Arc::new(pixels),
                }],
                selected: 0,
                selection: None,
                floating: None,
            },
            active: None,
            history: History::default(),
            pixel_resampling: Resampling::Bicubic,
        }
    }

    /// Names the bottom layer of a document that is still being created.
    ///
    /// Layer names are document data, not UI text: the application passes
    /// the default in the user's language when it creates the document, as
    /// Paint.NET does, and the name then stays as created. Once the document
    /// has history this does nothing, so undo never sees an unrecorded rename.
    pub fn with_layer_name(mut self, name: impl Into<String>) -> Self {
        if self.undo_len() == 0
            && self.redo_len() == 0
            && let Some(layer) = self.state.layers.first_mut()
        {
            layer.name = name.into();
        }
        self
    }

    pub fn width(&self) -> u32 {
        self.state.width
    }
    pub fn height(&self) -> u32 {
        self.state.height
    }
    /// Layers are ordered bottom to top.
    pub fn layers(&self) -> &[Layer] {
        &self.state.layers
    }
    pub fn selected_layer(&self) -> usize {
        self.state.selected
    }
    pub fn active_shape(&self) -> Option<Shape> {
        self.active_shape_preview().map(|active| active.shape)
    }

    /// Returns the current uncommitted line, if any.
    pub fn active_line(&self) -> Option<LineCurve> {
        self.active_line_preview().map(|active| active.line)
    }
}

#[cfg(test)]
#[test]
fn default_document_uses_valid_dimensions() {
    let document = Document::default();
    assert_eq!((document.width(), document.height()), (512, 512));
    Document::validate_image_size(document.width(), document.height()).unwrap();
}

#[cfg(test)]
mod color_tests;

#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod canvas;
pub use canvas::{Anchor, ImageTransform, Resampling, ResizeOptions};
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod resampling;

#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "cast ratchet: fixed module by module (CLEAN-5 follow-ups)"
    )
)]
mod project;
pub use project::{DocumentSnapshot, ProjectError};
