use super::PreviewBuffer;
use crate::{Color, convert};
use hoshi_core::TILE_SIZE;

pub(super) type Axes = (Vec<Option<u32>>, Vec<Option<u32>>);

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
pub(super) fn thumbnail_with<B: PreviewBuffer>(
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

pub(super) fn thumbnail_axes(
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
) -> Axes {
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
pub(super) fn tile_runs(axis: &[Option<u32>]) -> Vec<TileRun> {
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

pub(super) fn bounded_preview_size(width: u32, height: u32, scale_factor: f64) -> (u32, u32) {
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
pub(super) fn preview_axis(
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
pub(super) fn sample_preview(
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
pub(super) fn preview_pixel(pixel: Color, x: u32, y: u32) -> [u8; 4] {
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
