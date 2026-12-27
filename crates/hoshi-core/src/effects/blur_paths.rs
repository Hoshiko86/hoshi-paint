use super::blur::bilinear;
use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::convert::{saturating_u8, saturating_u32};
use crate::{Color, HistoryLabel};

const CENTER: ParamKind = ParamKind::Float {
    min: -2.,
    max: 2.,
    default: 0.,
    step: 0.01,
};

/// Paint.NET's zoom blur sampling, weights and rounding are unpublished.
/// Hoshi averages up to 513 premultiplied bilinear samples with equal
/// weights and a single half-up rounding. Comparison with 5.2 output
/// is an owner task.
pub(super) struct ZoomBlur;

impl Effect for ZoomBlur {
    fn id(&self) -> EffectId {
        EffectId("blur.zoom")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::ZoomBlur
    }

    fn category(&self) -> Category {
        Category::Blur
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "amount",
                kind: ParamKind::Int {
                    min: 0,
                    max: 100,
                    default: 10,
                },
            },
            ParamSpec {
                id: "center_x",
                kind: CENTER,
            },
            ParamSpec {
                id: "center_y",
                kind: CENTER,
            },
        ]
    }

    fn halo(&self, params: &Params) -> u32 {
        u32::from(params.int(0).unwrap_or_default() != 0)
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let amount = f64::from(params.int(0).unwrap_or_default());
        let (width, height) = src.canvas_size();
        let cx = f64::from(width - 1) / 2. * (1. + params.float(1).unwrap_or_default());
        let cy = f64::from(height - 1) / 2. * (1. + params.float(2).unwrap_or_default());
        for (x, y, pixel) in out.pixels_mut() {
            let (px, py) = (f64::from(x), f64::from(y));
            let dx = (cx - px) * amount / 100.;
            let dy = (cy - py) * amount / 100.;
            let original = src.get(i64::from(x), i64::from(y));
            let steps = saturating_u32(dx.hypot(dy).ceil());
            if steps == 0 {
                // Preserve even hidden RGB at the center and at zero amount.
                *pixel = original;
            } else if steps <= 512 {
                let points = (0..=steps).map(|i| {
                    let (i, n) = (f64::from(i), f64::from(steps));
                    (px + dx * i / n, py + dy * i / n)
                });
                *pixel = path_pixel(src, original, points);
            } else {
                // Straddle each interval midpoint with samples one pixel apart
                // on the dominant axis so even strides include both stripe colors.
                let offset = 0.5 / dx.abs().max(dy.abs());
                let points = (0..256).flat_map(|i| {
                    let mid = (f64::from(i) + 0.5) / 256.;
                    [mid - offset, mid + offset].map(|t| (px + dx * t, py + dy * t))
                });
                *pixel = path_pixel(src, original, points);
            }
        }
        Ok(())
    }
}

/// Average equally weighted samples, extending edge pixels beyond the canvas.
fn path_pixel(
    src: &SourceView<'_>,
    original: Color,
    points: impl Iterator<Item = (f64, f64)>,
) -> Color {
    let (width, height) = src.canvas_size();
    let (max_x, max_y) = (f64::from(width - 1), f64::from(height - 1));
    let mut sum = [0.; 4];
    let mut count = 0.;
    for (x, y) in points {
        let sample = bilinear(src, x.clamp(0., max_x), y.clamp(0., max_y));
        for (total, value) in sum.iter_mut().zip(sample) {
            *total += value;
        }
        count += 1.;
    }
    let [r, g, b, a] = sum;
    if a == 0. {
        return original;
    }
    let alpha = a / count;
    let channel = |c: f64| saturating_u8((c / count * 255. / alpha).round());
    Color::rgba(
        channel(r),
        channel(g),
        channel(b),
        saturating_u8(alpha.round()),
    )
}
