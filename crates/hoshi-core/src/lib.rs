//! UI-independent raster operations with private temporary disk-backed history.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

use std::sync::Arc;

pub const MAX_DIMENSION: u32 = 262_144;
mod blend;
pub use blend::{BlendMode, blend_pixel};
mod clip;
mod color;
pub use color::Color;
pub mod geometry;
mod layer;
pub use layer::Layer;
mod mask;
mod memory;
mod painting;
mod pixels;
mod polygon;
mod selection;
mod selection_api;
mod stroke;
pub use memory::{MemoryReservation, configure_memory_budget, memory_budget, memory_usage};
pub use pixels::{PixelStore, TILE_SIZE};
pub use stroke::{BrushTip, Hardness, Spacing, StrokeBlend, StrokeStyle, TipShape};
mod history;
mod history_store;
use history::History;
pub use history::HistoryLabel;
use mask::MaskStore;
use selection::Selection;
pub use selection_api::{SelectionArea, SelectionMode};
/// Defensive bound for project and history readers; the memory budget limits editing.
pub const MAX_LAYERS: usize = 65_535;

pub mod rendering;
use rendering::RasterShape;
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
    active: Option<ActiveShape>,
    stroke: Option<painting::ActiveStroke>,
    history: History,
}

struct ActiveShape {
    shape: Shape,
    preview_clip: Option<MaskStore>,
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
            },
            active: None,
            stroke: None,
            history: History::default(),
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
        self.active.as_ref().map(|active| active.shape)
    }
    pub fn undo_len(&self) -> usize {
        self.history.position()
    }
    pub fn redo_len(&self) -> usize {
        self.history.redo_len()
    }
    pub fn history_position(&self) -> usize {
        self.history.position()
    }
    pub fn history_generation(&self) -> u64 {
        self.history.generation()
    }
    pub fn history_structure_generation(&self) -> u64 {
        self.history.structure_generation()
    }
    pub fn history_len(&self) -> usize {
        self.history.len()
    }
    pub fn history_cleanup_pending(&self) -> bool {
        self.history.cleanup_pending()
    }
    pub fn history_storage_bytes(&self) -> u64 {
        self.history.bytes()
    }
    /// Set a scratch directory before the first successful edit. The directory
    /// must already exist; an inaccessible path fails the edit without data loss.
    pub fn set_history_directory(
        &mut self,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), Error> {
        self.history.set_directory(path.as_ref())
    }
    pub fn history_step(&self, index: usize) -> Option<HistoryStep> {
        Some(HistoryStep {
            label: self.history.label(index)?,
            is_current: index == self.history.position(),
            is_redo: index > self.history.position(),
        })
    }
    pub fn history_steps(&self) -> Vec<HistoryStep> {
        (0..self.history_len())
            .filter_map(|i| self.history_step(i))
            .collect()
    }
    /// Restore the requested state directly; distant jumps do not deserialize
    /// every intervening edit or grow the redo stack by replaying operations.
    pub fn go_to_history_step(&mut self, index: usize) -> Result<bool, Error> {
        if index >= self.history_len() {
            return Err(Error::InvalidHistoryStep);
        }
        self.reject_active_stroke()?;
        if self.active.is_some() {
            return Err(Error::ActiveShape);
        }
        if let Some(state) = self.history.navigate(&self.state, index)? {
            self.state = state;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn checkpoint(&mut self, before: State, label: HistoryLabel) -> Result<(), Error> {
        if before == self.state {
            return Ok(());
        }
        if let Err(error) = self.history.checkpoint(&before, &self.state, label) {
            self.state = before;
            return Err(error);
        }
        Ok(())
    }

    /// Returns the committed selection, if any.
    pub(crate) fn selection(&self) -> Option<&Selection> {
        self.state.selection.as_deref()
    }

    /// Replaces the committed selection in one history step when it changes.
    pub(crate) fn set_selection(
        &mut self,
        next: Option<Selection>,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        self.editable(self.state.selected)?;
        if next
            .as_ref()
            .is_some_and(|selection| selection.canvas() != (self.width(), self.height()))
        {
            return Err(Error::InvalidShape);
        }
        if next.as_ref() == self.selection() {
            return Ok(());
        }
        let before = self.state.clone();
        self.state.selection = next.map(Arc::new);
        self.checkpoint(before, label)
    }

    fn editable(&self, layer: usize) -> Result<(), Error> {
        if layer >= self.state.layers.len() {
            return Err(Error::InvalidLayer);
        }
        self.reject_active_stroke()?;
        if self.active.is_some() {
            return Err(Error::ActiveShape);
        }
        Ok(())
    }

    /// Selecting a different layer first commits the active shape.
    pub fn select_layer(&mut self, layer: usize) -> Result<(), Error> {
        if layer >= self.state.layers.len() {
            return Err(Error::InvalidLayer);
        }
        self.reject_active_stroke()?;
        if layer != self.state.selected {
            self.commit_shape()?;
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

    pub fn begin_shape(&mut self, shape: Shape) -> Result<(), Error> {
        shape.validate()?;
        self.reject_active_stroke()?;
        let preview_clip = self.prepare_preview()?;
        self.active = Some(ActiveShape {
            shape,
            preview_clip,
        });
        Ok(())
    }

    pub fn adjust_shape(&mut self, shape: Shape) -> Result<(), Error> {
        shape.validate()?;
        let active = self.active.as_mut().ok_or(Error::NoActiveShape)?;
        active.shape = shape;
        Ok(())
    }

    pub fn cancel_shape(&mut self) {
        self.active = None;
    }

    // Replacing an active shape can reuse its mask because the selection
    // stays fixed throughout a live edit.
    fn prepare_preview(&mut self) -> Result<Option<MaskStore>, Error> {
        if self.active.is_none() {
            return self.build_preview_clip();
        }
        self.commit_shape_pixels()?;
        Ok(self.active.take().and_then(|active| active.preview_clip))
    }

    /// Returns whether layer pixels changed. A no-op never adds history.
    pub fn commit_shape(&mut self) -> Result<bool, Error> {
        let changed = self.commit_shape_pixels()?;
        self.cancel_shape();
        Ok(changed)
    }

    fn commit_shape_pixels(&mut self) -> Result<bool, Error> {
        let Some(active) = &self.active else {
            return Ok(false);
        };
        let mut shape = active.shape;
        shape.rendering = shape.rendering.for_style(shape.style);
        let before = self.state.clone();
        let label = match shape.kind {
            ShapeKind::Rectangle => HistoryLabel::Rectangle,
            ShapeKind::Ellipse => HistoryLabel::Ellipse,
        };
        let raster = RasterShape::new(shape);
        let source = &self.state.layers[self.state.selected].pixels;
        let background = source.background();
        let has_fill = !matches!(shape.style, ShapeStyle::Outline { .. });
        let patterned_fill = has_fill && shape.rendering.fill_pattern != FillPattern::Solid;
        let solid = match shape.style {
            ShapeStyle::Fill(c) if !patterned_fill => Some(c),
            ShapeStyle::Both { fill, outline, .. } if !patterned_fill && fill == outline => {
                Some(fill)
            }
            ShapeStyle::Outline { color, width }
                if shape.rendering.line_style == LineStyle::Solid
                    && width * 2. >= f64::from(shape.width.min(shape.height)) =>
            {
                Some(color)
            }
            _ => None,
        };
        let corners = [
            (0, 0),
            (self.width() - 1, 0),
            (0, self.height() - 1),
            (self.width() - 1, self.height() - 1),
        ];
        if let Some(color) = solid
            && (color.a == 255 || source.is_uniform())
            && corners
                .into_iter()
                .all(|(x, y)| raster.color_at(x, y) == Some(color))
        {
            let result = color.over(background, 255);
            let pixels = PixelStore::new(self.width(), self.height(), result);
            let pixels = self.clip_to_selection(source, pixels, active.preview_clip.as_ref())?;
            let changed = **source != pixels;
            if changed {
                self.state.layers[self.state.selected].pixels = Arc::new(pixels);
            }
            self.checkpoint(before, label)?;
            return Ok(changed);
        }
        let unchanged_background = (!patterned_fill
            || shape.rendering.pattern_color.over(background, 255) == background)
            && match shape.style {
                ShapeStyle::Fill(c) | ShapeStyle::Outline { color: c, .. } => {
                    c.over(background, 255) == background
                }
                ShapeStyle::Both { fill, outline, .. } => {
                    fill.over(background, 255) == background
                        && outline.over(background, 255) == background
                }
            };
        let mut pixels = (*self.state.layers[self.state.selected].pixels).clone();
        let angle = f64::from(shape.rotation_degrees).to_radians();
        let halfw = f64::from(shape.width) / 2.;
        let halfh = f64::from(shape.height) / 2.;
        let rx = halfw * angle.cos().abs() + halfh * angle.sin().abs();
        let ry = halfw * angle.sin().abs() + halfh * angle.cos().abs();
        let cx = f64::from(shape.x) + halfw;
        let cy = f64::from(shape.y) + halfh;
        let left = (cx - rx - 1.).max(0.).min(f64::from(self.width())) as u32;
        let right = (cx + rx + 1.).ceil().max(0.).min(f64::from(self.width())) as u32;
        let top = (cy - ry - 1.).max(0.).min(f64::from(self.height())) as u32;
        let bottom = (cy + ry + 1.).ceil().max(0.).min(f64::from(self.height())) as u32;
        let mut paint_rects = vec![(left, top, right, bottom)];
        if shape.kind == ShapeKind::Rectangle
            && shape.rotation_degrees.rem_euclid(90) == 0
            && let ShapeStyle::Outline { width, .. } = shape.style
            && width < halfw.min(halfh)
        {
            // Quarter-turn rectangle outlines are four strips. Visiting their
            // bounding-box interior would make a thin large outline quadratic.
            let iw = halfw - width;
            let ih = halfh - width;
            let irx = iw * angle.cos().abs() + ih * angle.sin().abs();
            let iry = iw * angle.sin().abs() + ih * angle.cos().abs();
            let il = (cx - irx).ceil().max(f64::from(left)).min(f64::from(right)) as u32;
            let ir = (cx + irx).floor().max(f64::from(il)).min(f64::from(right)) as u32;
            let it = (cy - iry).ceil().max(f64::from(top)).min(f64::from(bottom)) as u32;
            let ib = (cy + iry).floor().max(f64::from(it)).min(f64::from(bottom)) as u32;
            paint_rects = vec![
                (left, top, right, it),
                (left, ib, right, bottom),
                (left, it, il, ib),
                (ir, it, right, ib),
            ];
        }
        let rects: Vec<_> = if unchanged_background {
            pixels
                .allocated_rects()
                .flat_map(|(l, t, r, b)| {
                    paint_rects
                        .iter()
                        .map(move |&(pl, pt, pr, pb)| (l.max(pl), t.max(pt), r.min(pr), b.min(pb)))
                })
                .collect()
        } else {
            let mut bytes = 0u64;
            for &(l, t, r, b) in &paint_rects {
                if l < r && t < b {
                    let l = l / TILE_SIZE * TILE_SIZE;
                    let t = t / TILE_SIZE * TILE_SIZE;
                    let r = (r.div_ceil(TILE_SIZE) * TILE_SIZE).min(self.width());
                    let b = (b.div_ceil(TILE_SIZE) * TILE_SIZE).min(self.height());
                    bytes = bytes
                        .checked_add(u64::from(r - l) * u64::from(b - t) * 4)
                        .ok_or(Error::MemoryLimit)?;
                }
            }
            {
                let _check = MemoryReservation::new(bytes)?;
            }
            paint_rects
        };
        let mut changed = false;
        for (l, t, r, b) in rects {
            for y in t..b {
                for x in l..r {
                    if let Some(color) = raster.color_at(x, y) {
                        let previous = pixels.get(x, y);
                        let result = color.over(previous, 255);
                        if result != previous {
                            pixels.set(x, y, result)?;
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            let pixels = self.clip_to_selection(source, pixels, active.preview_clip.as_ref())?;
            changed = **source != pixels;
            if changed {
                self.state.layers[self.state.selected].pixels = Arc::new(pixels);
            }
        }
        self.checkpoint(before, label)?;
        Ok(changed)
    }
    pub fn sampler(&self, include_preview: bool) -> CompositeSampler<'_> {
        let sampler = CompositeSampler::new(
            &self.state,
            if include_preview {
                self.active_shape()
            } else {
                None
            },
        );
        if include_preview {
            CompositeSampler {
                stroke: self.stroke.as_ref(),
                clip: self
                    .active
                    .as_ref()
                    .and_then(|active| active.preview_clip.as_ref())
                    .or_else(|| {
                        self.stroke
                            .as_ref()
                            .and_then(painting::ActiveStroke::preview_clip)
                    }),
                ..sampler
            }
        } else {
            sampler
        }
    }
    pub fn composite_pixel(&self, x: u32, y: u32, include_preview: bool) -> Color {
        self.sampler(include_preview).pixel(x, y)
    }
    pub fn try_composite(&self, include_preview: bool) -> Result<Vec<Color>, Error> {
        let size = self.width() as usize * self.height() as usize;
        let _memory = MemoryReservation::new(size as u64 * 4)?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(size)
            .map_err(|_| Error::MemoryLimit)?;
        let sampler = self.sampler(include_preview);
        for y in 0..self.height() {
            for x in 0..self.width() {
                output.push(sampler.pixel(x, y));
            }
        }
        Ok(output)
    }
    /// Small-buffer reference helper. Production large-image paths stream/sample.
    #[cfg(any(test, feature = "test-support"))]
    #[cfg_attr(not(test), expect(clippy::expect_used, reason = "test helper"))]
    pub fn composite(&self, include_preview: bool) -> Vec<Color> {
        self.try_composite(include_preview)
            .expect("dense composite exceeds memory budget; use sampler or try_composite")
    }
    pub fn has_transparency_fast(&self) -> bool {
        let sampler = self.sampler(true);
        let corners = [
            (0, 0),
            (self.width() - 1, 0),
            (0, self.height() - 1),
            (self.width() - 1, self.height() - 1),
        ];
        if corners
            .into_iter()
            .any(|(x, y)| sampler.pixel(x, y).a < 255)
        {
            return true;
        }
        if let Some(active) = &self.active
            && active.preview_clip.is_none()
        {
            let mut shape = active.shape;
            shape.rendering = shape.rendering.for_style(shape.style);
            let opaque = match shape.style {
                ShapeStyle::Fill(color) => color.a == 255,
                ShapeStyle::Outline { color, width } => {
                    color.a == 255
                        && shape.rendering.line_style == LineStyle::Solid
                        && width * 2. >= f64::from(shape.width.min(shape.height))
                }
                ShapeStyle::Both { fill, outline, .. } => fill.a == 255 && outline.a == 255,
            };
            let layer = &self.state.layers[self.state.selected];
            // A filled rectangle/ellipse is convex. Opaque global corners imply
            // coverage of the entire canvas, including rotated shapes.
            if opaque
                && (matches!(shape.style, ShapeStyle::Outline { .. })
                    || shape.rendering.fill_pattern == FillPattern::Solid
                    || shape.rendering.pattern_color.a == 255)
                && layer.visible
                && layer.opacity == 255
            {
                let raster = RasterShape::new(shape);
                if corners
                    .into_iter()
                    .all(|(x, y)| raster.color_at(x, y).is_some_and(|c| c.a == 255))
                {
                    return false;
                }
            }
        }
        let mut background = Color::TRANSPARENT;
        let mut tiles = std::collections::HashSet::new();
        for layer in &self.state.layers {
            if layer.visible {
                background = layer.pixels.background().over(background, layer.opacity);
                tiles.extend(layer.pixels.tile_positions());
            }
        }
        if background.a == 255 {
            for (tx, ty) in tiles {
                for y in ty * TILE_SIZE..((ty + 1) * TILE_SIZE).min(self.height()) {
                    for x in tx * TILE_SIZE..((tx + 1) * TILE_SIZE).min(self.width()) {
                        if sampler.pixel(x, y).a < 255 {
                            return true;
                        }
                    }
                }
            }
            return false;
        }
        // Stop at the first transparent sample; empty huge canvases take O(1).
        for ty in 0..self.height().div_ceil(TILE_SIZE) {
            for tx in 0..self.width().div_ceil(TILE_SIZE) {
                if !tiles.contains(&(tx, ty)) && self.active.is_none() {
                    return true;
                }
                for y in ty * TILE_SIZE..((ty + 1) * TILE_SIZE).min(self.height()) {
                    for x in tx * TILE_SIZE..((tx + 1) * TILE_SIZE).min(self.width()) {
                        if sampler.pixel(x, y).a < 255 {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
    pub fn flattened_pixels(&self, matte: Option<Color>) -> Result<PixelStore, Error> {
        let mut background = Color::TRANSPARENT;
        let mut tiles = std::collections::HashSet::new();
        for layer in &self.state.layers {
            if layer.visible {
                background = layer.pixels.background().over(background, layer.opacity);
                tiles.extend(layer.pixels.tile_positions());
            }
        }
        if let Some(matte) = matte {
            background = background.over(matte, 255)
        }
        let mut pixels = PixelStore::new(self.width(), self.height(), background);
        let sampler = self.sampler(false);
        for (tx, ty) in tiles {
            for y in ty * TILE_SIZE..((ty + 1) * TILE_SIZE).min(self.height()) {
                for x in tx * TILE_SIZE..((tx + 1) * TILE_SIZE).min(self.width()) {
                    let mut color = sampler.pixel(x, y);
                    if let Some(matte) = matte {
                        color = color.over(matte, 255)
                    }
                    if color != background {
                        pixels.set(x, y, color)?;
                    }
                }
            }
        }
        Ok(pixels)
    }
    pub fn undo(&mut self) -> Result<bool, Error> {
        self.reject_active_stroke()?;
        self.commit_shape()?;
        let Some(target) = self.history_position().checked_sub(1) else {
            return Ok(false);
        };
        self.go_to_history_step(target)
    }
    pub fn redo(&mut self) -> Result<bool, Error> {
        self.reject_active_stroke()?;
        if self.active.is_some() {
            return Err(Error::ActiveShape);
        }
        if self.redo_len() == 0 {
            return Ok(false);
        }
        self.go_to_history_step(self.history_position() + 1)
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
mod duplicate_layer_tests {
    use super::*;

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

#[cfg(test)]
mod color_tests;

mod canvas;
pub use canvas::{Anchor, ImageTransform, Resampling, ResizeOptions};
mod resampling;

mod project;
pub use project::{DocumentSnapshot, ProjectError};

/// Prepared shape geometry and sparse layer sampling, independent of image area.
pub struct CompositeSampler<'a> {
    state: &'a State,
    active: Option<RasterShape>,
    stroke: Option<&'a painting::ActiveStroke>,
    clip: Option<&'a MaskStore>,
}
impl<'a> CompositeSampler<'a> {
    fn new(state: &'a State, preview: Option<Shape>) -> Self {
        Self {
            state,
            active: preview.map(RasterShape::new),
            stroke: None,
            clip: None,
        }
    }
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        if x >= self.state.width || y >= self.state.height {
            return Color::TRANSPARENT;
        }
        let mut output = Color::TRANSPARENT;
        for (index, layer) in self.state.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            let original = layer.pixels.get(x, y);
            let stroke = self.stroke.filter(|stroke| index == stroke.layer());
            let shape = self
                .active
                .as_ref()
                .filter(|_| index == self.state.selected);
            let mut color = original;
            if shape.is_some() || stroke.is_some() {
                let coverage = self.clip.map_or(255, |mask| mask.get(x, y));
                if coverage != 0 {
                    if let Some(preview) = shape.and_then(|shape| shape.color_at(x, y)) {
                        color = preview.over(color, 255);
                    }
                    if let Some(stroke) = stroke {
                        color = stroke.apply(x, y, color);
                    }
                    if color != original {
                        color = clip::clip_color(original, color, coverage);
                    }
                }
            }
            output = color.over(output, layer.opacity);
        }
        output
    }
}

#[cfg(test)]
mod selection_history_tests {
    use super::*;
    use crate::geometry::{Frame, Point};
    use crate::selection::{CombineMode, SelectionShape};

    fn rectangle() -> SelectionShape<'static> {
        SelectionShape::Rect {
            x: 2.,
            y: 1.,
            width: 8.,
            height: 5.,
        }
    }

    fn selection(document: &Document, shape: SelectionShape<'_>) -> Selection {
        Selection::combine(
            None,
            shape,
            CombineMode::Replace,
            (document.width(), document.height()),
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn undo_redo_and_history_jump_restore_exact_contours() {
        let mut document = Document::new(24, 20).unwrap();
        let ellipse = SelectionShape::Ellipse(Frame {
            center: Point::new(10., 8.),
            width: 13.,
            height: 4.,
            angle_degrees: 42.,
            flip_horizontal: false,
            flip_vertical: false,
        });
        for shape in [rectangle(), ellipse, ellipse] {
            document
                .set_selection(Some(selection(&document, shape)), HistoryLabel::Rectangle)
                .unwrap();
        }
        assert_eq!(document.undo_len(), 2);
        assert!(document.undo().unwrap());
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
        assert!(document.undo().unwrap());
        assert_eq!(document.selection(), None);
        assert!(document.redo().unwrap());
        assert!(document.redo().unwrap());
        assert_eq!(document.selection(), Some(&selection(&document, ellipse)));
        assert!(document.go_to_history_step(1).unwrap());
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
    }

    #[test]
    fn geometry_edits_clear_selection_and_undo_brings_it_back() {
        let mut document = Document::new(24, 20).unwrap();
        document
            .set_selection(
                Some(selection(&document, rectangle())),
                HistoryLabel::Rectangle,
            )
            .unwrap();
        let anchor = Anchor { column: 1, row: 1 };
        type GeometryEdit = fn(&mut Document) -> Result<(), Error>;
        let edits: [GeometryEdit; 7] = [
            |doc: &mut Document| doc.resize_image(28, 16, 96., Resampling::Nearest),
            |doc| doc.resize_canvas(28, 16, Anchor { column: 1, row: 1 }, Color::TRANSPARENT),
            |doc| doc.transform_image(ImageTransform::FlipHorizontal),
            |doc| doc.transform_image(ImageTransform::FlipVertical),
            |doc| doc.transform_image(ImageTransform::RotateClockwise),
            |doc| doc.transform_image(ImageTransform::RotateCounterClockwise),
            |doc| doc.transform_image(ImageTransform::Rotate180),
        ];
        for edit in edits {
            edit(&mut document).unwrap();
            assert_eq!(document.selection(), None);
            assert!(document.undo().unwrap());
            assert_eq!(
                document.selection(),
                Some(&selection(&document, rectangle()))
            );
            assert_eq!((document.width(), document.height()), (24, 20));
        }
        document
            .resize_canvas(24, 20, anchor, Color::TRANSPARENT)
            .unwrap();
        assert_eq!(document.selection(), None);
    }

    #[test]
    fn live_shape_and_stroke_reject_selection_changes() {
        let mut document = Document::new(24, 20).unwrap();
        document
            .set_selection(
                Some(selection(&document, rectangle())),
                HistoryLabel::Rectangle,
            )
            .unwrap();
        document
            .begin_shape(Shape::new(
                ShapeKind::Rectangle,
                0,
                0,
                2,
                2,
                ShapeStyle::Fill(Color::rgba(0, 0, 0, 255)),
            ))
            .unwrap();
        assert_eq!(
            document.set_selection(None, HistoryLabel::Rectangle),
            Err(Error::ActiveShape)
        );
        document.cancel_shape();
        document
            .begin_stroke(
                StrokeStyle {
                    tip: BrushTip::DEFAULT,
                    blend: StrokeBlend::Erase,
                },
                Point::new(2., 2.),
            )
            .unwrap();
        assert_eq!(
            document.set_selection(None, HistoryLabel::Rectangle),
            Err(Error::ActiveStroke)
        );
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
        assert_eq!(document.undo_len(), 1);
    }

    #[test]
    fn selection_manifest_budget_failure_rolls_back_the_edit() {
        const CHILD: &str = "HOSHI_SELECTION_MANIFEST_BUDGET_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "selection_history_tests::selection_manifest_budget_failure_rolls_back_the_edit"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return;
        }
        let mut document = Document::new(24, 20).unwrap();
        let next = selection(&document, rectangle());
        configure_memory_budget(memory_usage() + 16).unwrap();
        assert_eq!(
            document.set_selection(Some(next), HistoryLabel::Rectangle),
            Err(Error::MemoryLimit)
        );
        assert_eq!(document.selection(), None);
        assert_eq!(document.undo_len(), 0);
    }
}
