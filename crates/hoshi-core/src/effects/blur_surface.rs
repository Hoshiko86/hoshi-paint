use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::convert::saturating_u8;
use crate::{Color, HistoryLabel};

/// Smooths straight RGB independently over Median's disk, preserving center alpha.
/// The ranges, defaults and weighting formula are Hoshi's choices pending the
/// owner's comparison with Paint.NET 5.2.
pub(super) struct SurfaceBlur;

impl Effect for SurfaceBlur {
    fn id(&self) -> EffectId {
        EffectId("blur.surface")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::SurfaceBlur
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
                    default: 5,
                },
            },
            ParamSpec {
                id: "threshold",
                kind: ParamKind::Int {
                    min: 1,
                    max: 255,
                    default: 15,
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
        let radius = i64::from(self.halo(params));
        let threshold = params
            .int(1)
            .ok_or(EffectError::InvalidParameter { param: "threshold" })?;
        let mut weights = [0.; 256];
        for (difference, weight) in (0..=u8::MAX).zip(&mut weights) {
            *weight = (1. - f64::from(difference) / (2.5 * f64::from(threshold))).max(0.);
        }
        let cutoff = ((2 * radius + 1).pow(2) + 2) / 4;
        let mut widths = [0; 201];
        for (dy, half) in (-radius..=radius).zip(&mut widths) {
            *half = (cutoff - dy * dy).isqrt();
        }

        let (width, height) = src.canvas_size();
        for (x, y, pixel) in out.pixels_mut() {
            let (x, y) = (i64::from(x), i64::from(y));
            let center = src.get(x, y);
            if radius == 0 || center.a == 0 {
                *pixel = center;
                continue;
            }
            let mut sums = [(0., 0.); 3];
            for (sy, &half) in (y - radius..=y + radius).zip(&widths) {
                if !(0..i64::from(height)).contains(&sy) {
                    continue;
                }
                for sx in (x - half).max(0)..=(x + half).min(i64::from(width) - 1) {
                    let sample = src.get(sx, sy);
                    let rgb = [sample.r, sample.g, sample.b];
                    let base = [center.r, center.g, center.b];
                    for ((sum, total), (value, origin)) in
                        sums.iter_mut().zip(rgb.into_iter().zip(base))
                    {
                        let weight =
                            f64::from(sample.a) * weights[usize::from(value.abs_diff(origin))];
                        *sum += weight * f64::from(value);
                        *total += weight;
                    }
                }
            }
            // The center contributes its positive alpha to every denominator.
            let [r, g, b] = sums.map(|(sum, total)| saturating_u8((sum / total).round()));
            *pixel = Color::rgba(r, g, b, center.a);
        }
        Ok(())
    }
}
