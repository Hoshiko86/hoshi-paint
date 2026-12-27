use std::sync::OnceLock;

use super::{Bounds, Floating};
use crate::MemoryReservation;
use crate::clip::clip_color;
use crate::convert::{pixel_index, saturating_i64, saturating_u8};
use crate::geometry::{Affine, Point};
use crate::resampling::cubic;
use crate::{Color, Resampling};

const MAX_LEVELS: usize = 8;

/// Shared by all placements of one immutable source and mask. A failed
/// reservation is cached too, so finishing uses the same fallback as preview.
pub(super) type Mips = [OnceLock<Option<Mip>>; MAX_LEVELS];

pub(super) struct Mip {
    bounds: Bounds,
    pixels: Vec<(Color, u8)>,
    _memory: MemoryReservation,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Footprint {
    level: usize,
    blend: f64,
}

impl Footprint {
    /// The longer inverse column determines the source pixels per output pixel.
    pub(super) fn new(inverse: Affine) -> Self {
        let [a, b, c, d, ..] = inverse.coefficients();
        let mut ratio = a.hypot(b).max(c.hypot(d));
        let mut level = 0;
        while ratio >= 2. && level < MAX_LEVELS {
            ratio *= 0.5;
            level += 1;
        }
        let blend = if ratio > 1.5 && level < MAX_LEVELS {
            ratio - 1.
        } else {
            0.
        };
        Self { level, blend }
    }

    /// Include the coarsest kernel and its box filter in sparse tile writes.
    pub(super) fn padding(self) -> f64 {
        let level = self.level + usize::from(self.blend > 0.);
        if level == 0 {
            2.
        } else {
            2.5 * f64::from(1_u32 << level)
        }
    }
}

impl Mip {
    fn build(source: &Floating, previous: Option<&Mip>) -> Option<Self> {
        // Keep the grid anchored at the canvas origin, even for small selections.
        let (l, t, r, b) = previous.map_or_else(|| source.origin.bounds(), |m| m.bounds);
        let bounds = (l / 2, t / 2, r.div_ceil(2), b.div_ceil(2));
        let (left, top, right, bottom) = bounds;
        let count = u64::from(right - left) * u64::from(bottom - top);
        let memory = MemoryReservation::new(count * 5).ok()?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(usize::try_from(count).ok()?)
            .ok()?;
        // Same sRGB transfer as Resize. Decode only once per channel value.
        let mut linear = [0.; 256];
        for (entry, value) in linear.iter_mut().zip(0..=u8::MAX) {
            let x = f64::from(value) / 255.;
            *entry = if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            };
        }
        for y in top..bottom {
            for x in left..right {
                let sample = |dx, dy| source.sample(previous, 2 * x + dx, 2 * y + dy);
                pixels.push(average(
                    [sample(0, 0), sample(1, 0), sample(0, 1), sample(1, 1)],
                    &linear,
                ));
            }
        }
        Some(Self {
            bounds,
            pixels,
            _memory: memory,
        })
    }

    fn get(&self, x: u32, y: u32) -> Option<(Color, u8)> {
        let (left, top, right, bottom) = self.bounds;
        if !(left..right).contains(&x) || !(top..bottom).contains(&y) {
            return None;
        }
        let row = pixel_index(y - top).ok()? * pixel_index(right - left).ok()?;
        self.pixels.get(row + pixel_index(x - left).ok()?).copied()
    }
}

fn average(samples: [(Color, u8); 4], linear: &[f64; 256]) -> (Color, u8) {
    let mut total = 0.;
    let mut alpha = 0.;
    let (mut red, mut green, mut blue) = (0., 0., 0.);
    for (color, coverage) in samples {
        total += f64::from(coverage);
        let weight = f64::from(coverage) * f64::from(color.a);
        alpha += weight;
        red += weight * linear[usize::from(color.r)];
        green += weight * linear[usize::from(color.g)];
        blue += weight * linear[usize::from(color.b)];
    }
    let coverage = saturating_u8((total / 4.).round());
    if alpha == 0. {
        return (Color::TRANSPARENT, coverage);
    }
    let encode = |sum: f64| {
        let x = sum / alpha;
        let value = if x <= 0.0031308 {
            x * 12.92
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        saturating_u8((value * 255.).round())
    };
    (
        Color::rgba(
            encode(red),
            encode(green),
            encode(blue),
            saturating_u8((alpha / total).round()),
        ),
        coverage,
    )
}

impl Floating {
    fn sample_source(&self, mip: Option<&Mip>, x: i64, y: i64) -> (Color, u8) {
        let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
            return (Color::TRANSPARENT, 0);
        };
        self.sample(mip, x, y)
    }

    fn sample(&self, mip: Option<&Mip>, x: u32, y: u32) -> (Color, u8) {
        if let Some(level) = mip {
            return level.get(x, y).unwrap_or((Color::TRANSPARENT, 0));
        }
        let coverage = self.mask.get(x, y);
        if coverage == 0 {
            (Color::TRANSPARENT, 0)
        } else {
            (self.source.get(x, y), coverage)
        }
    }

    fn placed_pixel(&self, x: u32, y: u32, resampling: Resampling) -> Color {
        let coverage = if self.transform == Affine::IDENTITY {
            self.mask.get(x, y)
        } else {
            self.moved_mask.as_ref().map_or(0, |mask| mask.get(x, y))
        };
        if coverage == 0 {
            return Color::TRANSPARENT;
        }
        let source = self
            .inverse
            .apply(Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5));
        let color = if self.integer_translation || resampling == Resampling::Nearest {
            self.sample_source(
                None,
                saturating_i64(source.x.floor()),
                saturating_i64(source.y.floor()),
            )
            .0
        } else {
            self.filtered(source, resampling)
        };
        clip_color(Color::TRANSPARENT, color, coverage)
    }

    fn filtered(&self, source: Point, resampling: Resampling) -> Color {
        // Prefilter by powers of two, then reconstruct in level coordinates.
        let mut mip = None;
        let mut scale = 1.;
        let mut levels = self.mips.iter();
        for slot in levels.by_ref().take(self.footprint.level) {
            let Some(next) = slot.get_or_init(|| Mip::build(self, mip)) else {
                return self.interpolate(mip, source, scale, resampling);
            };
            mip = Some(next);
            scale *= 2.;
        }
        let color = self.interpolate(mip, source, scale, resampling);
        let t = self.footprint.blend;
        if t > 0.
            && let Some(Some(next)) = levels
                .next()
                .map(|slot| slot.get_or_init(|| Mip::build(self, mip)))
        {
            let coarse = self.interpolate(Some(next), source, scale * 2., resampling);
            let a = (1. - t) * f64::from(color.a);
            let b = t * f64::from(coarse.a);
            if a + b > 0. {
                let mix = |x: u8, y: u8| {
                    saturating_u8(((a * f64::from(x) + b * f64::from(y)) / (a + b)).round())
                };
                return Color::rgba(
                    mix(color.r, coarse.r),
                    mix(color.g, coarse.g),
                    mix(color.b, coarse.b),
                    saturating_u8((a + b).round()),
                );
            }
        }
        color
    }

    fn interpolate(
        &self,
        mip: Option<&Mip>,
        source: Point,
        scale: f64,
        resampling: Resampling,
    ) -> Color {
        let (sx, sy) = (source.x / scale - 0.5, source.y / scale - 0.5);
        let (ix, iy) = (sx.floor(), sy.floor());
        let weights = |f| match resampling {
            Resampling::Bilinear => [0., 1. - f, f, 0.],
            _ => [
                cubic(1. + f, 0., 0.5),
                cubic(f, 0., 0.5),
                cubic(1. - f, 0., 0.5),
                cubic(2. - f, 0., 0.5),
            ],
        };
        let (x, y) = (saturating_i64(ix), saturating_i64(iy));
        let (wx, wy) = (weights(sx - ix), weights(sy - iy));
        let mut total = 0.;
        let mut alpha = 0.;
        let (mut red, mut green, mut blue) = (0., 0., 0.);
        for (ox, wx) in (-1_i64..=2).zip(wx).filter(|&(_, weight)| weight != 0.) {
            for (oy, wy) in (-1_i64..=2).zip(wy).filter(|&(_, weight)| weight != 0.) {
                let (color, coverage) =
                    self.sample_source(mip, x.saturating_add(ox), y.saturating_add(oy));
                let weight = wx * wy * f64::from(coverage);
                total += weight;
                let contribution = weight * f64::from(color.a);
                alpha += contribution;
                red += contribution * f64::from(color.r);
                green += contribution * f64::from(color.g);
                blue += contribution * f64::from(color.b);
            }
        }
        if alpha <= 0. || total <= 0. {
            return Color::TRANSPARENT;
        }
        Color::rgba(
            saturating_u8((red / alpha).round()),
            saturating_u8((green / alpha).round()),
            saturating_u8((blue / alpha).round()),
            saturating_u8((alpha / total).round()),
        )
    }

    /// Samples the layer with the hole and transformed source applied.
    pub(crate) fn pixel(&self, original: Color, x: u32, y: u32, resampling: Resampling) -> Color {
        if !self.pasted && self.transform == Affine::IDENTITY {
            return original;
        }
        let base = if self.keep_original {
            original
        } else {
            clip_color(original, Color::TRANSPARENT, self.mask.get(x, y))
        };
        let placed = self.placed_pixel(x, y, resampling);
        if placed.a == 0 {
            base
        } else {
            placed.over(base, 255)
        }
    }
}
