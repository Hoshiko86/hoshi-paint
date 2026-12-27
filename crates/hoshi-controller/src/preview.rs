//! Bounded preview sampling. This module does not mutate document or gesture state.
use super::{Color, Controller, Tool, convert};
use hoshi_core::{TILE_SIZE, geometry::Point};

mod overlay;
mod sampling;

use overlay::{GridAxis, draw_selection_segment};
pub use sampling::PreviewImage;
pub(crate) use sampling::downsample;
use sampling::{
    Axes, bounded_preview_size, preview_axis, preview_pixel, sample_preview, thumbnail_axes,
    thumbnail_with, tile_runs,
};

/// A caller-owned RGBA8 target sized by the controller.
pub trait PreviewBuffer: Sized {
    /// Allocates a tightly packed, initially transparent target.
    fn with_size(width: u32, height: u32) -> Self;

    /// Borrows the row-major bytes. An incomplete trailing pixel is left alone.
    fn rgba_mut(&mut self) -> &mut [u8];
}

/// Independent layers of the viewport overlay. Absent layers are skipped.
#[derive(Clone, Copy, Default)]
pub struct OverlayOptions {
    /// Selection dash offset in device pixels, modulo eight.
    pub ants_phase: Option<u32>,
    /// Straight-alpha line color for the pixel grid at sufficient zoom.
    pub grid: Option<Color>,
    /// Show the Clone Stamp source and any active destination.
    pub clone_marks: bool,
}

impl Controller {
    /// Dense reference composite for tests and smoke examples.
    #[cfg(any(test, feature = "test-support"))]
    pub fn composite(&self) -> Vec<Color> {
        self.document.composite(true)
    }

    /// Bounded whole-image preview. Use `preview_size` to interpret its dimensions.
    /// Actual canvas display uses `render_viewport` for large images.
    pub fn preview_rgba(&self) -> Vec<u8> {
        let (width, height) = self.preview_size();
        self.thumbnail(width, height).rgba
    }

    pub fn preview_size(&self) -> (u32, u32) {
        let width = self.document.width();
        let height = self.document.height();
        if u64::from(width) * u64::from(height) <= 1_048_576 {
            return (width, height);
        }
        let scale = (1024. / f64::from(width)).min(1024. / f64::from(height));
        (
            convert::saturating_u32((f64::from(width) * scale).round().max(1.)),
            convert::saturating_u32((f64::from(height) * scale).round().max(1.)),
        )
    }

    /// Checkerboard-composited, aspect-preserving thumbnail with transparent margins.
    /// Cost is proportional to the requested preview, never the document dimensions.
    pub fn thumbnail(&self, width: u32, height: u32) -> PreviewImage {
        self.thumbnail_into(width, height)
    }

    /// Samples an aspect-preserving thumbnail into a caller-selected buffer.
    pub fn thumbnail_into<B: PreviewBuffer>(&self, width: u32, height: u32) -> B {
        let sampler = self.document.sampler(true);
        thumbnail_with(
            self.document.width(),
            self.document.height(),
            width,
            height,
            |x, y| sampler.pixel(x, y),
        )
    }

    /// Samples committed layer pixels, regardless of visibility or layer opacity.
    /// Returns `None` if the layer index is invalid.
    pub fn layer_thumbnail_into<B: PreviewBuffer>(
        &self,
        layer: usize,
        width: u32,
        height: u32,
    ) -> Option<B> {
        let pixels = self.document.layers().get(layer)?.pixels();
        Some(thumbnail_with(
            pixels.width(),
            pixels.height(),
            width,
            height,
            |x, y| pixels.get(x, y),
        ))
    }

    /// Rasterize only what is visible on screen, with a bounded HiDPI texture.
    /// Screen coordinates remain logical; sampling resolution follows the scale factor.
    pub fn render_viewport(
        &self,
        logical_width: u32,
        logical_height: u32,
        scale_factor: f64,
    ) -> PreviewImage {
        self.render_viewport_into(logical_width, logical_height, scale_factor)
    }

    /// Samples the visible viewport at the device scale into a caller-selected buffer.
    pub fn render_viewport_into<B: PreviewBuffer>(
        &self,
        logical_width: u32,
        logical_height: u32,
        scale_factor: f64,
    ) -> B {
        let (width, height) = bounded_preview_size(logical_width, logical_height, scale_factor);
        let z = self.viewport.zoom * scale_factor;
        if z < 1. {
            return sampling::minified(
                self,
                [width, height],
                [logical_width, logical_height],
                z,
                None,
            );
        }
        let mut buffer = B::with_size(width, height);
        let sampler = self.document.sampler(true);
        let (xs, ys) = self.viewport_axes(width, height, logical_width, logical_height);
        sample_preview(buffer.rgba_mut(), width, &xs, &ys, |x, y| {
            sampler.pixel(x, y)
        });
        buffer
    }

    fn viewport_axes(
        &self,
        width: u32,
        height: u32,
        logical_width: u32,
        logical_height: u32,
    ) -> Axes {
        let xs = preview_axis(
            width,
            f64::from(logical_width),
            self.viewport.offset_x,
            self.document.width(),
            self.viewport.zoom,
        );
        let ys = preview_axis(
            height,
            f64::from(logical_height),
            self.viewport.offset_y,
            self.document.height(),
            self.viewport.zoom,
        );
        (xs, ys)
    }

    /// Renders the document at thumbnail_into(canvas_width, canvas_height) resolution.
    pub fn cached_document_into<B: PreviewBuffer>(&self) -> B {
        let (w, h) = (self.document.width(), self.document.height());
        let (width, height) = bounded_preview_size(w, h, 1.);
        self.cached_preview(width, height, thumbnail_axes(w, h, width, height))
    }

    /// Renders the same grid as render_viewport_into, reusing committed and live tiles.
    pub fn cached_viewport_into<B: PreviewBuffer>(
        &self,
        logical_width: u32,
        logical_height: u32,
        scale_factor: f64,
    ) -> B {
        let (width, height) = bounded_preview_size(logical_width, logical_height, scale_factor);
        let z = self.viewport.zoom * scale_factor;
        if z < 1. {
            return sampling::minified(
                self,
                [width, height],
                [logical_width, logical_height],
                z,
                self.composite_cache.try_borrow_mut().ok().as_deref_mut(),
            );
        }
        self.cached_preview(
            width,
            height,
            self.viewport_axes(width, height, logical_width, logical_height),
        )
    }

    fn cached_preview<B: PreviewBuffer>(&self, width: u32, height: u32, (xs, ys): Axes) -> B {
        let mut buffer = B::with_size(width, height);
        let rgba = buffer.rgba_mut();
        let doc = &self.document;
        let sampler = doc.sampler(true);
        let Ok(mut cache) = self.composite_cache.try_borrow_mut() else {
            sample_preview(rgba, width, &xs, &ys, |x, y| sampler.pixel(x, y));
            return buffer;
        };
        cache.sync_size(doc);
        let pixels = rgba.as_chunks_mut::<4>().0;
        let columns = tile_runs(&xs);
        let row_runs = tile_runs(&ys);
        let mut visible = Vec::new();
        // At extreme zoom-out avoid building a whole tile for a few samples.
        let worthwhile = |tx, ty, count: usize| {
            let w = TILE_SIZE.min(doc.width() - tx * TILE_SIZE);
            let h = TILE_SIZE.min(doc.height() - ty * TILE_SIZE);
            count * 64 >= (w * h) as usize
        };
        for (ty, rows) in &row_runs {
            for (tx, cols) in &columns {
                if worthwhile(*tx, *ty, rows.len() * cols.len()) {
                    visible.push((*tx, *ty));
                }
            }
        }
        cache.prefetch(doc, &visible);
        for (ty, rows) in row_runs {
            for (tx, cols) in &columns {
                let stride = TILE_SIZE.min(doc.width() - tx * TILE_SIZE);
                let tile = worthwhile(*tx, ty, rows.len() * cols.len())
                    .then(|| cache.tile(doc, *tx, ty).ok())
                    .flatten();
                for &(row, y) in &rows {
                    for &(col, x) in cols {
                        let Some(out) = pixels.get_mut(row * width as usize + col) else {
                            break;
                        };
                        let offset = ((y % TILE_SIZE) * stride + x % TILE_SIZE) as usize;
                        let color = tile
                            .and_then(|t| t.get(offset))
                            .copied()
                            .unwrap_or_else(|| sampler.pixel(x, y));
                        *out = preview_pixel(color, x, y);
                    }
                }
            }
        }
        buffer
    }

    /// Draws the grid, selection contours and clone marks, returning 0×0 if all are inactive.
    pub fn canvas_overlay_into<B: PreviewBuffer>(
        &self,
        logical_width: u32,
        logical_height: u32,
        scale_factor: f64,
        options: OverlayOptions,
    ) -> B {
        let ants = options.ants_phase.filter(|_| self.has_selection());
        let grid = options
            .grid
            .filter(|_| self.viewport.zoom * scale_factor >= 4.);
        let source = self
            .clone_source()
            .filter(|_| options.clone_marks && self.tool() == Tool::CloneStamp);
        if ants.is_none() && grid.is_none() && source.is_none() {
            return B::with_size(0, 0);
        }

        let (width, height) = bounded_preview_size(logical_width, logical_height, scale_factor);
        let mut buffer = B::with_size(width, height);
        let pixels = buffer.rgba_mut().as_chunks_mut::<4>().0;
        let scale_x = f64::from(width) / f64::from(logical_width.max(1));
        let scale_y = f64::from(height) / f64::from(logical_height.max(1));
        if let Some(color) = grid {
            let x = GridAxis::new(
                self.viewport.offset_x,
                self.viewport.zoom,
                scale_x,
                self.document.width(),
                width,
            );
            let y = GridAxis::new(
                self.viewport.offset_y,
                self.viewport.zoom,
                scale_y,
                self.document.height(),
                height,
            );
            let rgba = [color.r, color.g, color.b, color.a];
            let stride = width as usize;
            for column in x.lines() {
                for row in y.span.clone() {
                    if let Some(pixel) = pixels.get_mut(row * stride + column) {
                        *pixel = rgba;
                    }
                }
            }
            for row in y.lines() {
                let base = row * stride;
                if let Some(line) = pixels.get_mut(base + x.span.start..base + x.span.end) {
                    line.fill(rgba);
                }
            }
        }
        let project = |point: Point| {
            let (x, y) = self.viewport.to_logical(point.x, point.y);
            [
                convert::saturating_i64((x * scale_x).round()),
                convert::saturating_i64((y * scale_y).round()),
            ]
        };

        if let Some(phase) = ants {
            self.draw_ants(pixels, [width, height], phase, project);
        }
        if let Some(source) = source {
            let radius = self.brush_width() * self.viewport.zoom * scale_x / 2.;
            let mut mark =
                |point| draw_clone_circle(pixels, [width, height], project(point), radius);
            if let Some((dest, (dx, dy))) = self.clone_destination().zip(self.clone_offset()) {
                mark(dest);
                mark(Point::new(
                    dest.x + convert::signed_f64(dx),
                    dest.y + convert::signed_f64(dy),
                ));
            } else {
                mark(source);
            }
        }
        buffer
    }

    fn draw_ants(
        &self,
        pixels: &mut [[u8; 4]],
        size: [u32; 2],
        phase: u32,
        project: impl Fn(Point) -> [i64; 2] + Copy,
    ) {
        for contour in self.selection_contours() {
            let mut dash_offset = i64::from(phase % 8);
            let points = contour.iter().copied().map(project);
            let next = points.clone().cycle().skip(1);
            for (start, end) in points.zip(next) {
                let length = draw_selection_segment(pixels, size, start, end, dash_offset);
                dash_offset = (dash_offset + length) % 8;
            }
        }
    }
}

// Walk the shallow arcs by column and the steep arcs by row. Clipping the
// dominant axis bounds the work even when the brush dwarfs the viewport.
fn draw_clone_circle(
    pixels: &mut [[u8; 4]],
    [width, height]: [u32; 2],
    [cx, cy]: [i64; 2],
    radius: f64,
) {
    let span = convert::saturating_i64((radius * std::f64::consts::FRAC_1_SQRT_2).floor());
    let (width, height) = (i64::from(width), i64::from(height));
    for (vertical, center, limit) in [(false, cx, width), (true, cy, height)] {
        let first = center.saturating_sub(span).max(0);
        let last = center.saturating_add(span).min(limit - 1);
        for along in first..=last {
            let delta = along - center;
            let distance = convert::signed_f64(delta);
            let across =
                convert::saturating_i64((radius * radius - distance * distance).sqrt().round());
            for other in [-across, across] {
                let (dx, dy) = if vertical {
                    (other, delta)
                } else {
                    (delta, other)
                };
                let x = cx.saturating_add(dx);
                let y = cy.saturating_add(dy);
                if !(0..width).contains(&x) || !(0..height).contains(&y) {
                    continue;
                }
                // Arc length keeps the four-pixel dash phase fixed when clipped.
                let angle = convert::signed_f64(dy)
                    .atan2(convert::signed_f64(dx))
                    .rem_euclid(std::f64::consts::TAU);
                let value = if (angle * radius) % 8. < 4. { 0 } else { 255 };
                if let Ok(index) = usize::try_from(y * width + x)
                    && let Some(pixel) = pixels.get_mut(index)
                {
                    *pixel = [value, value, value, 255];
                }
            }
        }
    }
}
