use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::convert::channel_u8;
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
            .and_then(|t| u8::try_from(t).ok())
            .filter(|&t| t > 0)
            .ok_or(EffectError::InvalidParameter { param: "threshold" })?;
        // The common factor 5 * threshold cancels in the weighted average.
        let scale = 5 * u64::from(threshold);
        let mut weights = [0; 256];
        for (difference, weight) in (0..=u8::MAX).zip(&mut weights) {
            *weight = scale.saturating_sub(2 * u64::from(difference));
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
            let mut sums = [(0_u64, 0_u64); 3];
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
                            u64::from(sample.a) * weights[usize::from(value.abs_diff(origin))];
                        *sum += weight * u64::from(value);
                        *total += weight;
                    }
                }
            }
            // The center contributes its positive alpha to every denominator.
            let [r, g, b] = sums.map(|(sum, total)| channel_u8((sum + total / 2) / total));
            *pixel = Color::rgba(r, g, b, center.a);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PixelStore;
    use crate::effects::{ParamValue::Int, render_layer, validate};

    #[test]
    fn surface_blur_rounds_half_up_in_both_sample_orders() {
        let params = validate(SurfaceBlur.schema(), &[Int(1), Int(10)]).unwrap();
        let gray = |v| Color::rgba(v, v, v, 255);
        for row in [[28, 7, 9], [9, 7, 28]] {
            let src = PixelStore::from_vec(3, 1, row.map(gray).to_vec()).unwrap();
            let out = render_layer(&SurfaceBlur, &params, &src).unwrap();
            // The exact center average is (28 * 8 + 7 * 50 + 9 * 46) / 104 = 9.5.
            assert_eq!(out.get(1, 0), gray(10));
        }
    }
}
