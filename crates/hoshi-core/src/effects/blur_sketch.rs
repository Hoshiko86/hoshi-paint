use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::{Color, HistoryLabel};

/// Picks an alpha-weighted brightness percentile from position-seeded samples in Median's disk.
/// The ranges, defaults and sampling formula are Hoshi's choices pending the
/// owner's comparison with Paint.NET 5.2.
pub(super) struct SketchBlur;

impl Effect for SketchBlur {
    fn id(&self) -> EffectId {
        EffectId("blur.sketch")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::SketchBlur
    }

    fn category(&self) -> Category {
        Category::Blur
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "radius",
                kind: ParamKind::Int {
                    min: 0,
                    max: 100,
                    default: 10,
                },
            },
            ParamSpec {
                id: "percentile",
                kind: ParamKind::Int {
                    min: 0,
                    max: 100,
                    default: 50,
                },
            },
            ParamSpec {
                id: "smoothness",
                kind: ParamKind::Int {
                    min: 1,
                    max: 10,
                    default: 5,
                },
            },
        ]
    }

    fn halo(&self, params: &Params) -> u32 {
        params
            .int(0)
            .and_then(|r| r.try_into().ok())
            .unwrap_or_default()
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let radius = self.halo(params);
        let percentile = params.int(1).and_then(|p| usize::try_from(p).ok()).ok_or(
            EffectError::InvalidParameter {
                param: "percentile",
            },
        )?;
        let smoothness = params.int(2).and_then(|s| u64::try_from(s).ok()).ok_or(
            EffectError::InvalidParameter {
                param: "smoothness",
            },
        )?;
        let diameter = 2 * u64::from(radius) + 1;
        let radius = i64::from(radius);
        let offset = |bits: u64| i64::try_from(bits % diameter).unwrap_or_default() - radius;
        // Median's rounded squared radius is floor((r + 0.5)^2).
        let cutoff = radius * (radius + 1);
        let (width, height) = src.canvas_size();
        let mut samples = Vec::with_capacity(1 + 8 * 10);
        for (x, y, pixel) in out.pixels_mut() {
            let seed = ((u64::from(y) << 32) | u64::from(x)).wrapping_mul(STEP);
            let (x, y) = (i64::from(x), i64::from(y));
            let center = src.get(x, y);
            *pixel = center;
            if radius == 0 || center.a == 0 {
                continue;
            }

            samples.clear();
            samples.push(center);
            for i in 0..8 * smoothness {
                let hash = splitmix64(seed ^ i);
                let (dx, dy) = (offset(hash), offset(hash >> 32));
                let (sx, sy) = (x + dx, y + dy);
                if dx * dx + dy * dy > cutoff
                    || !(0..i64::from(width)).contains(&sx)
                    || !(0..i64::from(height)).contains(&sy)
                {
                    continue;
                }
                let sample = src.get(sx, sy);
                if sample.a > 0 {
                    samples.push(sample);
                }
            }
            if let Some(c) = weighted_percentile(&mut samples, percentile) {
                *pixel = Color::rgba(c.r, c.g, c.b, center.a);
            }
        }
        Ok(())
    }
}

fn weighted_percentile(samples: &mut [Color], percentile: usize) -> Option<Color> {
    // Stable sorting preserves draw order for equal brightness.
    samples.sort_by_key(|c| 299 * u32::from(c.r) + 587 * u32::from(c.g) + 114 * u32::from(c.b));
    // Rank as if each sample appeared once per unit of alpha.
    let total: usize = samples.iter().map(|c| usize::from(c.a)).sum();
    let rank = (percentile * total.saturating_sub(1) + 50) / 100;
    let mut cumulative = 0;
    samples.iter().copied().find(|c| {
        cumulative += usize::from(c.a);
        cumulative > rank
    })
}

const STEP: u64 = 0x9e37_79b9_7f4a_7c15;

fn splitmix64(seed: u64) -> u64 {
    let z = seed.wrapping_add(STEP);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
