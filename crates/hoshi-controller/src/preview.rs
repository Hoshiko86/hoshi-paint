//! Bounded preview sampling. This module does not mutate document or gesture state.
use super::{Color, Controller, convert};
use hoshi_core::{TILE_SIZE, geometry::Point};

type Axes = (Vec<Option<u32>>, Vec<Option<u32>>);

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

    /// Renders the same grid as render_viewport_into, reusing committed tiles.
    pub fn cached_viewport_into<B: PreviewBuffer>(
        &self,
        logical_width: u32,
        logical_height: u32,
        scale_factor: f64,
    ) -> B {
        let (width, height) = bounded_preview_size(logical_width, logical_height, scale_factor);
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
        let live = doc.live_edit_bounds();
        let columns = tile_runs(&xs);
        for (ty, rows) in tile_runs(&ys) {
            for (tx, cols) in &columns {
                let stride = TILE_SIZE.min(doc.width() - tx * TILE_SIZE);
                // At extreme zoom-out avoid building a whole tile for a few samples.
                let tile = if rows.len() * cols.len() * 64
                    < (stride * TILE_SIZE.min(doc.height() - ty * TILE_SIZE)) as usize
                {
                    None
                } else {
                    cache.tile(doc, *tx, ty).ok()
                };
                for &(row, y) in &rows {
                    for &(col, x) in cols {
                        let Some(out) = pixels.get_mut(row * width as usize + col) else {
                            break;
                        };
                        let inside = live.is_some_and(|(left, top, w, h)| {
                            x >= left && x < left + w && y >= top && y < top + h
                        });
                        let offset = ((y % TILE_SIZE) * stride + x % TILE_SIZE) as usize;
                        let color = if inside {
                            sampler.pixel(x, y)
                        } else {
                            tile.and_then(|t| t.get(offset))
                                .copied()
                                .unwrap_or_else(|| sampler.pixel(x, y))
                        };
                        *out = preview_pixel(color, x, y);
                    }
                }
            }
        }
        buffer
    }

    /// Draws selection contours over the grid, returning 0×0 if both are inactive.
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
        if ants.is_none() && grid.is_none() {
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
        let Some(phase) = ants else { return buffer };
        let project = |point: Point| {
            let (x, y) = self.viewport.to_logical(point.x, point.y);
            [
                convert::saturating_i64((x * scale_x).round()),
                convert::saturating_i64((y * scale_y).round()),
            ]
        };

        for contour in self.selection_contours() {
            let mut dash_offset = i64::from(phase % 8);
            let points = contour.iter().copied().map(project);
            let next = points.clone().cycle().skip(1);
            for (start, end) in points.zip(next) {
                let length =
                    draw_selection_segment(pixels, [width, height], start, end, dash_offset);
                dash_offset = (dash_offset + length) % 8;
            }
        }
        buffer
    }
}

// Clip in image coordinates before iterating so offscreen boundaries cost nothing.
struct GridAxis {
    span: std::ops::Range<usize>,
    origin: f64,
    step: f64,
    extent: u32,
}

impl GridAxis {
    fn new(offset: f64, zoom: f64, scale: f64, extent: u32, limit: u32) -> Self {
        let origin = offset * scale;
        let step = zoom * scale;
        let clip =
            |value: f64| convert::saturating_usize(value.round().clamp(0., f64::from(limit)));
        Self {
            span: clip(origin)..clip(origin + step * f64::from(extent)),
            origin,
            step,
            extent,
        }
    }

    fn lines(&self) -> impl Iterator<Item = usize> {
        let first = convert::saturating_u32((-self.origin / self.step).floor()).max(1);
        let end = convert::saturating_u32(
            ((convert::index_f64(self.span.end) - self.origin) / self.step).ceil(),
        )
        .min(self.extent);
        (first..end)
            .map(|i| (self.origin + f64::from(i) * self.step).round())
            .filter(|&position| position >= 0.)
            .map(convert::saturating_usize)
            .filter(|position| self.span.contains(position))
    }
}

// Walk the dominant axis so diagonals stay one pixel wide. Keep offsets from
// the original start so clipping does not start a new dash at the viewport edge.
fn draw_selection_segment(
    pixels: &mut [[u8; 4]],
    size: [u32; 2],
    start: [i64; 2],
    end: [i64; 2],
    dash_offset: i64,
) -> i64 {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let [width, height] = size.map(i64::from);
    let steep = dy.abs() > dx.abs();
    let (major, minor, delta, rise, limit, cross_limit) = if steep {
        (start[1], start[0], dy, dx, height, width)
    } else {
        (start[0], start[1], dx, dy, width, height)
    };
    let length = delta.abs();
    // A segment that projects to one point can still make a tiny selection visible.
    let last_step = (length - 1).max(0);
    if minor.min(minor + rise) >= cross_limit || minor.max(minor + rise) < 0 {
        return length;
    }
    let (first, last) = if delta < 0 {
        ((major - limit + 1).max(0), major.min(last_step))
    } else {
        ((-major).max(0), (limit - 1 - major).min(last_step))
    };
    let slope = convert::signed_f64(rise) / convert::signed_f64(length.max(1));
    for step in first..=last {
        let along = major + delta.signum() * step;
        let across = minor + convert::saturating_i64((slope * convert::signed_f64(step)).round());
        if !(0..cross_limit).contains(&across) {
            continue;
        }
        let (x, y) = if steep {
            (across, along)
        } else {
            (along, across)
        };
        if let Ok(index) = usize::try_from(y * width + x)
            && let Some(pixel) = pixels.get_mut(index)
        {
            let value = if (dash_offset + step) % 8 < 4 { 0 } else { 255 };
            *pixel = [value, value, value, 255];
        }
    }
    length
}

/// A small CPU upload texture, independent of canvas storage size.
#[derive(Debug)]
pub struct PreviewImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl PreviewBuffer for PreviewImage {
    fn with_size(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width as usize * height as usize * 4],
        }
    }

    fn rgba_mut(&mut self) -> &mut [u8] {
        &mut self.rgba
    }
}
fn thumbnail_with<B: PreviewBuffer>(
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
    pixel: impl FnMut(u32, u32) -> Color,
) -> B {
    let (width, height) = bounded_preview_size(width, height, 1.);
    let mut buffer = B::with_size(width, height);
    let (xs, ys) = thumbnail_axes(source_width, source_height, width, height);
    sample_preview(buffer.rgba_mut(), width, &xs, &ys, pixel);
    buffer
}

fn thumbnail_axes(source_width: u32, source_height: u32, width: u32, height: u32) -> Axes {
    let fit = (f64::from(width) / f64::from(source_width))
        .min(f64::from(height) / f64::from(source_height));
    let fitted_width = (f64::from(source_width) * fit).max(1.);
    let fitted_height = (f64::from(source_height) * fit).max(1.);
    let left = (f64::from(width) - fitted_width) / 2.;
    let top = (f64::from(height) - fitted_height) / 2.;
    let xs = preview_axis(
        width,
        f64::from(width),
        left,
        source_width,
        fitted_width / f64::from(source_width),
    );
    let ys = preview_axis(
        height,
        f64::from(height),
        top,
        source_height,
        fitted_height / f64::from(source_height),
    );
    (xs, ys)
}

// Each axis is monotone. Group output indices and source coordinates by tile.
type TileRun = (u32, Vec<(usize, u32)>);
fn tile_runs(axis: &[Option<u32>]) -> Vec<TileRun> {
    let mut runs: Vec<TileRun> = Vec::new();
    for (index, &sample) in axis.iter().enumerate() {
        if let Some(coord) = sample {
            let key = coord / TILE_SIZE;
            if let Some((last, points)) = runs.last_mut()
                && *last == key
            {
                points.push((index, coord));
            } else {
                runs.push((key, vec![(index, coord)]));
            }
        }
    }
    runs
}

fn bounded_preview_size(width: u32, height: u32, scale_factor: f64) -> (u32, u32) {
    let width = width.max(1);
    let height = height.max(1);
    let scale_factor = if scale_factor.is_finite() {
        scale_factor.clamp(0.25, 4.)
    } else {
        1.
    };
    let scale = scale_factor
        .min(4096. / f64::from(width))
        .min(4096. / f64::from(height))
        .min((4_194_304. / (f64::from(width) * f64::from(height))).sqrt());
    (
        convert::saturating_u32((f64::from(width) * scale).floor().max(1.)),
        convert::saturating_u32((f64::from(height) * scale).floor().max(1.)),
    )
}
/// A screen pixel that intersects a very thin image still samples that image.
/// This keeps one-pixel-wide panoramas visible when fitting a huge canvas.
fn preview_axis(
    pixels: u32,
    logical_extent: f64,
    offset: f64,
    image_extent: u32,
    zoom: f64,
) -> Vec<Option<u32>> {
    let end = offset + f64::from(image_extent) * zoom;
    (0..pixels)
        .map(|p| {
            let left = f64::from(p) * logical_extent / f64::from(pixels);
            let right = f64::from(p + 1) * logical_extent / f64::from(pixels);
            if right > offset && left < end {
                Some(convert::saturating_u32(
                    (((left + right) * 0.5 - offset) / zoom)
                        .floor()
                        .clamp(0., f64::from(image_extent - 1)),
                ))
            } else {
                None
            }
        })
        .collect()
}
fn sample_preview(
    rgba: &mut [u8],
    width: u32,
    xs: &[Option<u32>],
    ys: &[Option<u32>],
    mut pixel: impl FnMut(u32, u32) -> Color,
) {
    for (row, &sy) in rgba.chunks_mut(width as usize * 4).zip(ys) {
        let Some(sy) = sy else { continue };
        for (rgba, &sx) in row.as_chunks_mut::<4>().0.iter_mut().zip(xs) {
            if let Some(sx) = sx {
                *rgba = preview_pixel(pixel(sx, sy), sx, sy);
            }
        }
    }
}
fn preview_pixel(pixel: Color, x: u32, y: u32) -> [u8; 4] {
    if pixel.a == 255 {
        return [pixel.r, pixel.g, pixel.b, 255];
    }
    let background = if (x / 8 + y / 8).is_multiple_of(2) {
        224
    } else {
        192
    };
    let channel = |value: u8| {
        convert::channel_u8(
            (u32::from(value) * u32::from(pixel.a) + background * (255 - u32::from(pixel.a)) + 127)
                / 255,
        )
    };
    [channel(pixel.r), channel(pixel.g), channel(pixel.b), 255]
}
