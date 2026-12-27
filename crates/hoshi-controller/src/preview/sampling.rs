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

static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = convert::unit_f32(convert::index_f64(i) / 255.);
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
});

#[derive(Default)]
struct Average {
    rgb: [f32; 3],
    alpha: f32,
    weight: f32,
}

impl Average {
    fn add(&mut self, color: Color, weight: f32) {
        let alpha = f32::from(color.a) * weight;
        self.weight += weight;
        self.alpha += alpha;
        for (sum, byte) in self.rgb.iter_mut().zip([color.r, color.g, color.b]) {
            *sum += LINEAR[usize::from(byte)] * alpha;
        }
    }

    fn color(self) -> Color {
        if self.alpha == 0. {
            return Color::TRANSPARENT;
        }
        let byte = |v: f32| convert::saturating_u8(f64::from(v.round()));
        let [r, g, b] = self.rgb.map(|sum| {
            let v = sum / self.alpha;
            byte(
                255. * if v <= 0.0031308 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                },
            )
        });
        Color::rgba(r, g, b, byte(self.alpha / self.weight))
    }
}

/// Halves a tightly packed tile, counting only existing samples at odd edges.
pub(crate) fn downsample(
    source: &[Color],
    w: u32,
    h: u32,
) -> Result<Vec<Color>, hoshi_core::Error> {
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact((w.div_ceil(2) * h.div_ceil(2)) as usize)
        .map_err(|_| hoshi_core::Error::MemoryLimit)?;
    for rows in source.chunks(2 * w as usize) {
        for x in (0..w as usize).step_by(2) {
            let mut average = Average::default();
            for row in rows.chunks(w as usize) {
                for &pixel in row.iter().skip(x).take(2) {
                    average.add(pixel, 1.);
                }
            }
            pixels.push(average.color());
        }
    }
    Ok(pixels)
}

struct Sample {
    screen: u32,
    point: u32,
    grid: [u32; 4],
    tiles: [u32; 2],
    local: [u32; 2],
    fraction: f32,
}

impl Sample {
    fn source_start(&self, index: usize, divisor: u32) -> Option<u32> {
        Some(self.tiles.get(index)? * TILE_SIZE + self.local.get(index)? * divisor)
    }
}

fn samples(
    pixels: u32,
    logical: u32,
    offset: f64,
    extent: u32,
    zoom: f64,
    divisor: u32,
) -> Vec<Sample> {
    let step = f64::from(logical) / f64::from(pixels) / zoom;
    let level_extent = extent.div_ceil(divisor);
    let side = TILE_SIZE / divisor;
    let clamp = |x| convert::saturating_u32(x).min(extent - 1);
    (0..pixels)
        .filter_map(|screen| {
            let left = f64::from(screen) * step - offset / zoom;
            if left + step <= 0. || left >= f64::from(extent) {
                return None;
            }
            let center = left + step * 0.5;
            let pos = (center / f64::from(divisor) - 0.5).clamp(0., f64::from(level_extent - 1));
            let lo = convert::saturating_u32(pos);
            let pair = [lo, convert::saturating_u32(pos.ceil())];
            Some(Sample {
                screen,
                point: clamp(center),
                grid: [0.125, 0.375, 0.625, 0.875].map(|t| clamp(left + t * step)),
                tiles: pair.map(|p| p / side),
                local: pair.map(|p| p % side),
                fraction: convert::unit_f32(pos.fract()),
            })
        })
        .collect()
}

// Each run uses a single pair of tile indices, usually both the same.
fn runs(axis: &[Sample]) -> impl Iterator<Item = ([u32; 2], &[Sample])> {
    axis.chunk_by(|a, b| a.tiles == b.tiles)
        .filter_map(|run| Some((run.first()?.tiles, run)))
}

fn bilinear(x: &Sample, y: &Sample, get: impl Fn(usize, usize) -> Option<Color>) -> Option<Color> {
    let first = get(0, 0)?;
    if x.fraction == 0. && y.fraction == 0. {
        return Some(first);
    }
    let mut average = Average::default();
    let (u, v) = (x.fraction, y.fraction);
    average.add(first, (1. - u) * (1. - v));
    average.add(get(1, 0)?, u * (1. - v));
    average.add(get(0, 1)?, (1. - u) * v);
    average.add(get(1, 1)?, u * v);
    Some(average.color())
}

// Match the rounding at each mip level without consulting the tile cache.
fn direct_mip(
    sampler: &hoshi_core::CompositeSampler<'_>,
    size: [u32; 2],
    x: u32,
    y: u32,
    divisor: u32,
) -> Color {
    if divisor == 1 {
        return sampler.pixel(x, y);
    }
    let half = divisor / 2;
    let mut average = Average::default();
    for sy in [y, y + half] {
        for sx in [x, x + half] {
            if sx < size[0] && sy < size[1] {
                average.add(direct_mip(sampler, size, sx, sy, half), 1.);
            }
        }
    }
    average.color()
}

fn grid_sample(sampler: &hoshi_core::CompositeSampler<'_>, x: &Sample, y: &Sample) -> Color {
    let mut average = Average::default();
    for sy in y.grid {
        for sx in x.grid {
            average.add(sampler.pixel(sx, sy), 1.);
        }
    }
    average.color()
}

pub(super) fn minified<B: PreviewBuffer>(
    controller: &crate::Controller,
    [width, height]: [u32; 2],
    [logical_width, logical_height]: [u32; 2],
    z: f64,
    mut cache: Option<&mut crate::composite_cache::CompositeCache>,
) -> B {
    let doc = controller.document();
    let view = controller.viewport();
    // floor(log2(1/z)), with exact transitions at powers of two.
    let level = [0.5, 0.25, 0.125]
        .into_iter()
        .filter(|&limit| z <= limit)
        .count();
    let divisor = 1 << level;
    let axis = |pixels, logical, offset, extent| {
        samples(pixels, logical, offset, extent, view.zoom, divisor)
    };
    let xs = axis(width, logical_width, view.offset_x, doc.width());
    let ys = axis(height, logical_height, view.offset_y, doc.height());
    let mut buffer = B::with_size(width, height);
    let pixels = buffer.rgba_mut().as_chunks_mut::<4>().0;
    let sampler = doc.sampler(true);
    let direct = cache.is_none();
    if let Some(cache) = cache.as_mut() {
        cache.sync_size(doc);
        if z >= 0.125 {
            let axis_tiles = |axis: &[Sample]| {
                let mut tiles: Vec<_> = runs(axis).flat_map(|(pair, _)| pair).collect();
                tiles.dedup();
                tiles
            };
            let columns = axis_tiles(&xs);
            let visible: Vec<_> = axis_tiles(&ys)
                .into_iter()
                .flat_map(|ty| columns.iter().map(move |&tx| (tx, ty)))
                .collect();
            cache.prefetch(doc, &visible);
        }
    }
    for (ty, rows) in runs(&ys) {
        for (tx, cols) in runs(&xs) {
            let strides = tx.map(|t| {
                (doc.width() - t * TILE_SIZE)
                    .min(TILE_SIZE)
                    .div_ceil(divisor)
            });
            let tiles = if z < 0.125 {
                None
            } else {
                cache
                    .as_mut()
                    .and_then(|c| c.neighborhood(doc, tx, ty, level))
            };
            for y in rows {
                for x in cols {
                    let Some(out) = pixels.get_mut((y.screen * width + x.screen) as usize) else {
                        break;
                    };
                    let color = if z < 0.125 {
                        grid_sample(&sampler, x, y)
                    } else {
                        bilinear(x, y, |i, j| {
                            if direct {
                                return Some(direct_mip(
                                    &sampler,
                                    [doc.width(), doc.height()],
                                    x.source_start(i, divisor)?,
                                    y.source_start(j, divisor)?,
                                    divisor,
                                ));
                            }
                            let offset = y.local.get(j)? * strides.get(i)? + x.local.get(i)?;
                            let tile = tiles.as_ref()?.get(j)?.get(i)?;
                            tile.get(offset as usize).copied()
                        })
                        .unwrap_or_else(|| sampler.pixel(x.point, y.point))
                    };
                    *out = preview_pixel(color, x.screen, y.screen);
                }
            }
        }
    }
    buffer
}
