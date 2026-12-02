//! Bounded preview sampling. This module does not mutate document or gesture state.
use super::{Color, Controller};

/// A caller-owned RGBA8 target sized by the controller.
pub trait PreviewBuffer: Sized {
    /// Allocates a tightly packed, initially transparent target.
    fn with_size(width: u32, height: u32) -> Self;

    /// Borrows the row-major bytes. An incomplete trailing pixel is left alone.
    fn rgba_mut(&mut self) -> &mut [u8];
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
            (f64::from(width) * scale).round().max(1.) as u32,
            (f64::from(height) * scale).round().max(1.) as u32,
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
        sample_preview(buffer.rgba_mut(), width, &xs, &ys, |x, y| {
            sampler.pixel(x, y)
        });
        buffer
    }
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
    sample_preview(buffer.rgba_mut(), width, &xs, &ys, pixel);
    buffer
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
        (f64::from(width) * scale).floor().max(1.) as u32,
        (f64::from(height) * scale).floor().max(1.) as u32,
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
                Some(
                    (((left + right) * 0.5 - offset) / zoom)
                        .floor()
                        .clamp(0., f64::from(image_extent - 1)) as u32,
                )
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
        ((u32::from(value) * u32::from(pixel.a) + background * (255 - u32::from(pixel.a)) + 127)
            / 255) as u8
    };
    [channel(pixel.r), channel(pixel.g), channel(pixel.b), 255]
}
