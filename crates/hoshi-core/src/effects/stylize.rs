use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, PixelOp, SourceView,
    TileBuf, adjust::BlackAndWhite, defaults,
};
use crate::convert::{channel_u8, saturating_i32};
use crate::{Color, HistoryLabel};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_4};

/// Follows Paint.NET 3.36 via Pinta. Comparing against Paint.NET 5.2
/// output remains a reference task for the owner.
pub(super) struct Emboss;

impl Effect for Emboss {
    fn id(&self) -> EffectId {
        EffectId("stylize.emboss")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Emboss
    }

    fn category(&self) -> Category {
        Category::Stylize
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[ParamSpec {
            id: "angle",
            kind: ParamKind::Float {
                min: -180.,
                max: 180.,
                default: 0.,
                step: 1.,
            },
        }]
    }

    fn halo(&self, _: &Params) -> u32 {
        1
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let angle = params.float(0).unwrap_or_default();
        // Tiny cosine residuals can shift an integer sum across a truncation boundary.
        let weight = |steps: f64| match (angle + steps * 45.).rem_euclid(360.) {
            0. => 1.,
            45. | 315. => FRAC_1_SQRT_2,
            90. | 270. => 0.,
            135. | 225. => -FRAC_1_SQRT_2,
            180. => -1.,
            _ => (angle.to_radians() + steps * FRAC_PI_4).cos(),
        };
        // Row-major offsets, omitting the zero-weight center.
        let kernel = [
            (-1, -1, weight(1.)),
            (0, -1, weight(2.)),
            (1, -1, weight(3.)),
            (-1, 0, weight(0.)),
            (1, 0, weight(4.)),
            (-1, 1, weight(-1.)),
            (0, 1, weight(-2.)),
            (1, 1, weight(-3.)),
        ];
        let (width, height) = src.canvas_size();
        let luma_params = defaults(PixelOp::schema(&BlackAndWhite));
        for (x, y, pixel) in out.pixels_mut() {
            let mut sum = 0.;
            for (dx, dy, weight) in kernel {
                let sx = i64::from(x) + dx;
                let sy = i64::from(y) + dy;
                if (0..i64::from(width)).contains(&sx) && (0..i64::from(height)).contains(&sy) {
                    // Force opaque input so BlackAndWhite uses even hidden RGB.
                    let sample = Color {
                        a: 255,
                        ..src.get(sx, sy)
                    };
                    sum += weight * f64::from(BlackAndWhite.apply(&luma_params, sample).r);
                }
            }
            let v = channel_u8(saturating_i32(sum) + 128);
            *pixel = Color::rgba(v, v, v, 255);
        }
        Ok(())
    }
}
