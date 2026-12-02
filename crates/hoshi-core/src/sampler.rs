use crate::mask::MaskStore;
use crate::rendering::RasterShape;
use crate::{
    Color, Document, Error, FillPattern, LineStyle, MemoryReservation, PixelStore, Shape,
    ShapeStyle, State, TILE_SIZE, clip, painting,
};

impl Document {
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
}

/// Prepared shape geometry and sparse layer sampling, independent of image area.
pub struct CompositeSampler<'a> {
    state: &'a State,
    active: Option<RasterShape>,
    stroke: Option<&'a painting::ActiveStroke>,
    clip: Option<&'a MaskStore>,
}
impl<'a> CompositeSampler<'a> {
    pub(crate) fn new(state: &'a State, preview: Option<Shape>) -> Self {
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
