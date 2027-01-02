use crate::active_edit::ActiveEdit;
use crate::composite::Accumulator;
use crate::floating::Floating;
use crate::mask::MaskStore;
use crate::rendering::RasterShape;
use crate::{
    Color, Document, Error, FillPattern, LineStyle, MemoryReservation, PixelStore, Resampling,
    Shape, ShapeStyle, State, TILE_SIZE, clip, painting,
};

impl Document {
    pub fn sampler(&self, include_preview: bool) -> CompositeSampler<'_> {
        let preview = if include_preview {
            self.active.as_ref()
        } else {
            None
        };
        let mut sampler = match preview {
            Some(ActiveEdit::Effect(active)) => CompositeSampler {
                effect: Some(active),
                clip: active.preview_clip.as_ref(),
                ..CompositeSampler::new(active.finished.as_deref().unwrap_or(&self.state), None)
            },
            Some(ActiveEdit::Shape(shape)) => CompositeSampler {
                clip: shape.preview_clip.as_ref(),
                ..CompositeSampler::new(&self.state, Some(shape.shape))
            },
            Some(ActiveEdit::Gradient(active)) => CompositeSampler {
                gradient: Some(active),
                ..CompositeSampler::new(&self.state, None)
            },
            Some(ActiveEdit::Line(active)) => CompositeSampler {
                line: active.line.prepare(),
                clip: active.preview_clip.as_ref(),
                ..CompositeSampler::new(&self.state, None)
            },
            Some(ActiveEdit::Stroke(stroke)) => CompositeSampler {
                stroke: Some(stroke),
                clip: stroke.preview_clip(),
                ..CompositeSampler::new(&self.state, None)
            },
            Some(ActiveEdit::MovePixels { preview, .. }) => CompositeSampler {
                floating: Some(preview),
                ..CompositeSampler::new(&self.state, None)
            },
            Some(ActiveEdit::MoveSelection { .. }) | None => {
                CompositeSampler::new(&self.state, None)
            }
        };
        sampler.pixel_resampling = self.pixel_resampling;
        sampler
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
        if let Some(active) = self.active_shape_preview()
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
                ShapeStyle::Both { fill, outline, .. } => {
                    fill.a == 255
                        && outline.a == 255
                        && shape.rendering.line_style == LineStyle::Solid
                }
            };
            let layer = &self.state.layers[self.state.selected];
            // For convex shapes, opaque global corners imply
            // coverage of the entire canvas, including rotated shapes.
            if opaque
                && shape.kind.is_convex()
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
        if let Some(floating) = sampler.floating {
            for (left, top, right, bottom) in floating.affected_bounds() {
                for y in top..bottom {
                    for x in left..right {
                        if sampler.pixel(x, y).a < 255 {
                            return true;
                        }
                    }
                }
            }
        }
        let mut background = Accumulator::default();
        let mut tiles = std::collections::HashSet::new();
        for (index, layer) in sampler.state.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            let mut pixels = layer.pixels();
            if let Some(effect) = sampler.effect.filter(|effect| effect.layer == index) {
                if let Some(mask) = sampler.clip {
                    // Outside the mask the source background still applies.
                    tiles.extend(effect.rendered.tile_positions());
                    if pixels.background().a != effect.rendered.background().a {
                        tiles.extend(mask.stored_tiles().map(|(position, _)| position));
                    }
                } else {
                    pixels = &effect.rendered;
                }
            }
            background.push(pixels.background(), layer.opacity);
            tiles.extend(pixels.tile_positions());
        }
        let gradient_clip = sampler
            .gradient
            .and_then(|active| active.preview_clip.as_ref());
        if background.to_color().a == 255 && (sampler.gradient.is_none() || gradient_clip.is_some())
        {
            // A clipped gradient can lower implicit background alpha only inside its mask.
            if let Some(mask) = gradient_clip {
                tiles.extend(mask.stored_tiles().map(|(position, _)| position));
            }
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
                if !tiles.contains(&(tx, ty))
                    && sampler.active.is_none()
                    && sampler.line.is_none()
                    && sampler.gradient.is_none()
                    && sampler.floating.is_none()
                {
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
        let mut background = Accumulator::default();
        let mut tiles = std::collections::HashSet::new();
        for (index, layer) in self.state.layers.iter().enumerate() {
            if layer.visible {
                let finished = self
                    .state
                    .floating
                    .as_deref()
                    .filter(|floating| floating.layer == index)
                    .map(|floating| floating.finished_layer(&layer.pixels, self.pixel_resampling))
                    .transpose()?;
                let pixels = finished.as_ref().unwrap_or(&layer.pixels);
                background.push(pixels.background(), layer.opacity);
                tiles.extend(pixels.tile_positions());
            }
        }
        let mut background = background.to_color();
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
}

/// Prepared shape geometry and sparse layer sampling, independent of image area.
pub struct CompositeSampler<'a> {
    state: &'a State,
    floating: Option<&'a Floating>,
    pixel_resampling: Resampling,
    active: Option<RasterShape>,
    gradient: Option<&'a crate::active_edit::ActiveGradient>,
    line: Option<crate::line_curve::PreparedLine<'a>>,
    effect: Option<&'a crate::active_edit::EffectPreview>,
    stroke: Option<&'a painting::ActiveStroke>,
    clip: Option<&'a MaskStore>,
}
impl<'a> CompositeSampler<'a> {
    pub(crate) fn new(state: &'a State, preview: Option<Shape>) -> Self {
        Self {
            state,
            floating: state.floating.as_deref(),
            pixel_resampling: Resampling::Bicubic,
            active: preview.map(RasterShape::new),
            line: None,
            gradient: None,
            effect: None,
            stroke: None,
            clip: None,
        }
    }
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        if x >= self.state.width || y >= self.state.height {
            return Color::TRANSPARENT;
        }
        let mut output = Accumulator::default();
        for (index, layer) in self.state.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            let color = self.layer_pixel(index, layer.pixels.get(x, y), x, y);
            output.push(color, layer.opacity);
        }
        output.to_color()
    }

    /// Uses the prepared state, including a finished floating layer during effects.
    pub(crate) fn layers(&self) -> &[crate::Layer] {
        &self.state.layers
    }

    /// Identifies layers whose source pixels need the preview or floating transform.
    pub(crate) fn needs_sampling(
        &self,
        index: usize,
        x: &std::ops::Range<u32>,
        y: &std::ops::Range<u32>,
    ) -> bool {
        self.floating
            .is_some_and(|f| f.layer == index && f.affects_tile(x, y))
            || self.stroke.is_some_and(|s| s.layer() == index)
            || self.effect.is_some_and(|e| e.layer == index)
            || (index == self.state.selected
                && (self.active.is_some() || self.line.is_some() || self.gradient.is_some()))
    }

    /// Applies floating pixels and live edits before layer opacity.
    pub(crate) fn layer_pixel(&self, index: usize, stored: Color, x: u32, y: u32) -> Color {
        let original = self
            .floating
            .filter(|floating| floating.layer == index)
            .map_or(stored, |floating| {
                floating.pixel(stored, x, y, self.pixel_resampling)
            });
        if index == self.state.selected
            && let Some(active) = self.gradient
        {
            return active.render_pixel(x, y, original);
        }
        let stroke = self.stroke.filter(|stroke| index == stroke.layer());
        let shape = self
            .active
            .as_ref()
            .filter(|_| index == self.state.selected);
        let line = self.line.as_ref().filter(|_| index == self.state.selected);
        let effect = self.effect.filter(|active| active.layer == index);
        let mut color = original;
        if shape.is_some() || line.is_some() || stroke.is_some() || effect.is_some() {
            let coverage = self.clip.map_or(255, |mask| mask.get(x, y));
            if coverage != 0 {
                if let Some(preview) = shape
                    .and_then(|shape| shape.color_at(x, y))
                    .or_else(|| line.and_then(|line| line.color_at(i64::from(x), i64::from(y))))
                {
                    color = preview.over(color, 255);
                }
                if let Some(stroke) = stroke {
                    color = stroke.apply(x, y, color);
                }
                if let Some(active) = effect {
                    color = active.rendered.get(x, y);
                }
                if color != original {
                    color = clip::clip_color(original, color, coverage);
                }
            }
        }
        color
    }
}

#[cfg(test)]
mod tests {
    use crate::{Color, Document, LineStyle, Shape, ShapeKind, ShapeStyle};

    #[test]
    fn dashed_outline_exposes_transparency_despite_opaque_fill_and_corners() {
        let mut doc = Document::new(16, 16).unwrap();
        let style = ShapeStyle::Both {
            fill: Color::rgba(255, 0, 0, 255),
            outline: Color::rgba(0, 0, 255, 255),
            width: 2.,
        };
        let mut shape = Shape::new(ShapeKind::Rectangle, -2, 0, 20, 20, style);
        shape.rendering.line_style = LineStyle::Dash;
        doc.begin_shape(shape).unwrap();
        for (x, y) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
            assert_eq!(doc.composite_pixel(x, y, true).a, 255);
        }
        assert!(doc.has_transparency_fast());

        shape.rendering.line_style = LineStyle::Solid;
        doc.adjust_shape(shape).unwrap();
        assert!(!doc.has_transparency_fast());
    }
}
