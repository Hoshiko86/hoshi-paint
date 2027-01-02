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
mod active_edit;
mod blend;
pub use blend::{BlendMode, blend_pixel};
mod bucket;
mod clip;
mod color;
mod color_profile;
pub use color_profile::{ColorProfile, DisplayTransform, ProfileError};
pub mod convert;
mod copy;
pub use copy::CopySource;
mod document_history;
mod document_layers;
mod floating;
mod flood;
mod paste;
pub use color::Color;
pub use flood::{Error as FloodError, FloodMode, Tolerance, ToleranceAlpha};
mod composite;
mod composite_tile;
pub use composite_tile::TileSignature;
pub mod geometry;
pub mod gradient;
mod gradient_noise;
mod gradients;
pub use gradient::{Gradient, GradientKind, GradientMode, GradientRepeat};
mod layer;
pub use layer::{Layer, LayerProperties};
mod mask;
mod memory;
mod painting;
mod pixels;
mod polygon;
mod sampler;
pub use sampler::CompositeSampler;
mod selection;
mod selection_api;
mod selection_drag;
mod selection_edit;
mod shape_outline;
mod shapes;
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
pub use selection_api::{FloodSampling, SelectionArea, SelectionMode};
/// Defensive bound for project and history readers; the memory budget limits editing.
pub const MAX_LAYERS: usize = 65_535;

mod line_curve;
mod lines;
pub use line_curve::{CurveKind, LineCap, LineCurve};
mod effect_edit;
pub mod effects;
pub use effects::{EffectRenderer, SerialRenderer, effect_tile_positions, render_tiles};
pub mod rendering;
pub use rendering::{FillPattern, LineStyle, RenderOptions, Shape, ShapeKind, ShapeStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidDimensions,
    /// The pasted image exceeds at least one canvas dimension.
    PasteTooLarge {
        width: u32,
        height: u32,
    },
    InvalidLayer,
    /// The layer name is blank or longer than the project format allows.
    InvalidLayerName,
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
    /// A live selection drag must be ended or cancelled first.
    ActiveSelectionDrag,
    /// The operation requires a live selection drag.
    NoActiveSelectionDrag,
    /// Floating pixels must be finished before moving the outline.
    FloatingPixels,
    /// The operation requires a nonempty selection.
    NoSelection,
    /// An effect preview must be committed or cancelled first.
    ActiveEffect,
    /// The operation requires an effect preview.
    NoActiveEffect,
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
            Self::InvalidLayerName => f.write_str("invalid layer name"),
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
    profile: Option<Arc<ColorProfile>>,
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

    /// Assigned document profile, or implicit sRGB when absent.
    pub fn profile(&self) -> Option<&ColorProfile> {
        self.state.profile.as_deref()
    }

    /// Assigns a newly opened document's profile without changing pixels or history.
    /// Leaves the document unchanged if undo or redo history exists.
    pub fn with_profile(mut self, profile: Option<ColorProfile>) -> Self {
        if self.undo_len() == 0 && self.redo_len() == 0 {
            self.state.profile = profile.filter(|p| !p.is_srgb()).map(Arc::new);
        }
        self
    }

    fn with_validated_size(width: u32, height: u32) -> Self {
        let pixels = PixelStore::new(width, height, Color::TRANSPARENT);
        Self {
            state: State {
                profile: None,
                width,
                height,
                resolution: 96_000,
                layers: vec![Layer {
                    name: "Background".into(),
                    visible: true,
                    opacity: 255,
                    blend_mode: BlendMode::Normal,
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

    /// Returns the current uncommitted gradient, if any.
    pub fn active_gradient(&self) -> Option<Gradient> {
        match &self.active {
            Some(ActiveEdit::Gradient(active)) => Some(active.gradient),
            _ => None,
        }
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

mod canvas;
pub use canvas::{Anchor, ImageTransform, LayerTransform, Resampling, ResizeOptions};
mod resampling;

mod project;
pub use project::{DocumentSnapshot, ProjectError};
