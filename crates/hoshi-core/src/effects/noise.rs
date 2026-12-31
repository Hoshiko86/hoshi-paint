use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
    local_histogram,
};
use crate::{
    Color, HistoryLabel,
    convert::{channel_u8, saturating_u8, saturating_usize},
};
use std::sync::LazyLock;

/// Follows Paint.NET's distribution and parameters via Pinta. The generator
/// differs, so individual pixels will not match Paint.NET.
pub(super) struct AddNoise;

impl Effect for AddNoise {
    fn id(&self) -> EffectId {
        EffectId("noise.add")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::AddNoise
    }

    fn category(&self) -> Category {
        Category::Noise
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "intensity",
                kind: ParamKind::Int {
                    min: 0,
                    max: 100,
                    default: 64,
                },
            },
            ParamSpec {
                id: "color_saturation",
                kind: ParamKind::Int {
                    min: 0,
                    max: 400,
                    default: 100,
                },
            },
            ParamSpec {
                id: "coverage",
                kind: ParamKind::Float {
                    min: 0.,
                    max: 100.,
                    default: 100.,
                    step: 1.,
                },
            },
            ParamSpec {
                id: "seed",
                kind: ParamKind::Int {
                    min: 0,
                    max: 16_777_216, // Every integer through 2^24 is exact in the dialog's f32.
                    default: 0,
                },
            },
        ]
    }

    /// Nonzero only to opt out of the sparse background shortcut. Noise
    /// depends on absolute coordinates and never reads neighboring pixels.
    fn halo(&self, params: &Params) -> u32 {
        if params.int(0) == Some(0) || params.float(2) == Some(0.) {
            0
        } else {
            1
        }
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let dev = i64::from(params.int(0).unwrap_or(64)).pow(2) / 4;
        let sat = i64::from(params.int(1).unwrap_or(100)) * 4096 / 100;
        let coverage = params.float(2).unwrap_or(100.) / 100.;
        let seed = u64::from(params.int(3).unwrap_or_default().unsigned_abs());
        // Mix once per tile so adjacent seeds don't just swap neighboring pixels.
        let mixed_seed = SplitMix64(seed).next();
        let table = &*TABLE;
        for (x, y, pixel) in out.pixels_mut() {
            *pixel = src.get(x.into(), y.into());
            let mut rng = SplitMix64::at(mixed_seed, x, y);
            // Fill the mantissa of a number in [1, 2), then shift to [0, 1).
            let uniform = f64::from_bits(1.0_f64.to_bits() | (rng.next() >> 12)) - 1.;
            if coverage == 0. || uniform > coverage {
                continue;
            }
            let mut sample = || {
                let index = usize::try_from(rng.next() >> 50).unwrap_or_default();
                i64::from(table.get(index).copied().unwrap_or_default())
            };
            let (r, g, b) = (sample(), sample(), sample());
            let i = (4899 * r + 9618 * g + 1867 * b) >> 14;
            let channel = |original: u8, noise: i64| {
                let d = i + (((noise - i) * sat) >> 12);
                channel_u8(i64::from(original) + ((d * dev + 32768) >> 16))
            };
            pixel.r = channel(pixel.r, r);
            pixel.g = channel(pixel.g, g);
            pixel.b = channel(pixel.b, b);
        }
        Ok(())
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    /// Combine the mixed seed with absolute coordinates independently of tile order.
    fn at(mixed_seed: u64, x: u32, y: u32) -> Self {
        Self(mixed_seed ^ (u64::from(y) << 32 | u64::from(x)))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn normal(offset: i32, scale: f64) -> f64 {
    let x = f64::from(offset) / 1024.;
    scale * (-x * x / 2.).exp()
}

fn normal_scale() -> f64 {
    let (mut left, mut right) = (5., 10.);
    let mut scale = 0.;
    while right - left > 1e-7 {
        scale = (left + right) / 2.;
        let mut sum = 0.;
        for offset in -8192..8192 {
            sum += normal(offset, scale);
            if sum > 1_000_000. {
                break;
            }
        }
        if sum > 16384. {
            right = scale;
        } else if sum < 16384. {
            left = scale;
        } else {
            break;
        }
    }
    scale
}

static TABLE: LazyLock<[i32; 16384]> = LazyLock::new(|| {
    let scale = normal_scale();
    let mut table = [0; 16384];
    let mut entries = table.iter_mut();
    let mut sum = 0.;
    let mut last = 0;
    for offset in -8192..8192 {
        sum += normal(offset, scale);
        let rounded = saturating_usize(sum);
        for entry in entries.by_ref().take(rounded - last) {
            *entry = offset * 4;
        }
        last = rounded;
    }
    table
});

#[cfg(test)]
#[test]
fn noise_table_is_ordered_and_spans_zero() {
    assert!(TABLE.is_sorted());
    assert!(TABLE.first().unwrap() < &0);
    assert!(TABLE.last().unwrap() > &0);
}

/// Paint.NET 3.36 maps strict ranks to the full byte range, lightening
/// flat areas. Hoshi maps tied midranks to the local range in f64 so
/// uniform colors stay unchanged (owner decision 2026-12-27, ADR 0002 §2b).
pub(super) struct ReduceNoise;

impl Effect for ReduceNoise {
    fn id(&self) -> EffectId {
        EffectId("noise.reduce_noise")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::ReduceNoise
    }

    fn category(&self) -> Category {
        Category::Noise
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "radius",
                kind: ParamKind::Int {
                    min: 1,
                    max: 200,
                    default: 6,
                },
            },
            ParamSpec {
                id: "strength",
                kind: ParamKind::Float {
                    min: 0.,
                    max: 1.,
                    default: 0.4,
                    step: 0.01,
                },
            },
        ]
    }

    fn halo(&self, params: &Params) -> u32 {
        if params.float(1) == Some(0.) {
            return 0;
        }
        params.int(0).and_then(|r| r.try_into().ok()).unwrap_or(6)
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let radius = self.halo(params);
        if radius == 0 {
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = src.get(x.into(), y.into());
            }
            return Ok(());
        }
        let strength = params.float(1).unwrap_or(0.4);
        local_histogram::render_alpha_weighted_at(
            src,
            out,
            radius,
            |x, y, total_weight, [r, g, b, _]| {
                let c = src.get(x, y);
                if c.a == 0 || total_weight == 0 {
                    return c;
                }
                let luma = 0.114 * f64::from(c.b) + 0.587 * f64::from(c.g) + 0.299 * f64::from(c.r);
                let frac = -0.2 * strength * (1. - 0.75 * (luma / 255.));
                let adjust = |channel: &[u32; 256], value: u8| {
                    let below = f64::from(local_histogram::count_below(channel, value));
                    let equal = f64::from(local_histogram::count_equal(channel, value));
                    let f = (below + equal / 2.) / f64::from(total_weight);
                    let lo = f64::from(local_histogram::lowest(channel));
                    let hi = f64::from(local_histogram::highest(channel));
                    let n = lo + (hi - lo) * f;
                    let v = f64::from(value);
                    saturating_u8((v + (n - v) * frac).round())
                };
                Color::rgba(adjust(r, c.r), adjust(g, c.g), adjust(b, c.b), c.a)
            },
        )
    }
}
