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
    fallback: Color,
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
        return fallback;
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

/// Paint.NET's radial blur sampling is unpublished. Hoshi scales the sample
/// count with arc length instead of using a fixed count per quality step to
/// avoid banding on wide arcs far from the center. Comparison with 5.2
/// output is an owner task.
pub(super) struct RadialBlur;

impl Effect for RadialBlur {
    fn id(&self) -> EffectId {
        EffectId("blur.radial")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::RadialBlur
    }

    fn category(&self) -> Category {
        Category::Blur
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "angle",
                kind: ParamKind::Float {
                    min: 0.,
                    max: 360.,
                    default: 2.,
                    step: 1.,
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
            ParamSpec {
                id: "quality",
                kind: ParamKind::Int {
                    min: 1,
                    max: 5,
                    default: 2,
                },
            },
        ]
    }

    fn halo(&self, params: &Params) -> u32 {
        u32::from(params.float(0).unwrap_or_default() != 0.)
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let angle = params.float(0).unwrap_or_default();
        let (width, height) = src.canvas_size();
        let cx = f64::from(width - 1) / 2. * (1. + params.float(1).unwrap_or_default());
        let cy = f64::from(height - 1) / 2. * (1. + params.float(2).unwrap_or_default());
        let quality = f64::from(params.int(3).unwrap_or_default());
        for (x, y, pixel) in out.pixels_mut() {
            let original = src.get(i64::from(x), i64::from(y));
            let (dx, dy) = (f64::from(x) - cx, f64::from(y) - cy);
            let arc = dx.hypot(dy) * angle.to_radians();
            let steps = saturating_u32((arc * quality / 2.).ceil()).min(512);
            if steps == 0 {
                // Preserve hidden RGB just as path_pixel does at zero alpha.
                *pixel = original;
                continue;
            }
            // A full turn ends where it starts, so sample that direction once.
            let samples = if angle >= 360. { steps } else { steps + 1 };
            let points = (0..samples).map(|i| {
                let theta = angle * (f64::from(i) / f64::from(steps) - 0.5);
                let (sin, cos) = theta.to_radians().sin_cos();
                (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
            });
            *pixel = path_pixel(src, original, points);
        }
        Ok(())
    }
}

/// Paint.NET documents the controls only. The ranges, defaults and formula
/// (equal weights around a circle, excluding its center) are Hoshi's choices.
/// Comparison with Paint.NET 5.2 is an owner reference task.
pub(super) struct Fragment;

impl Effect for Fragment {
    fn id(&self) -> EffectId {
        EffectId("blur.fragment")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Fragment
    }

    fn category(&self) -> Category {
        Category::Blur
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "fragment_count",
                kind: ParamKind::Int {
                    min: 2,
                    max: 50,
                    default: 4,
                },
            },
            ParamSpec {
                id: "distance",
                kind: ParamKind::Int {
                    min: 0,
                    max: 100,
                    default: 8,
                },
            },
            ParamSpec {
                id: "rotation",
                kind: ParamKind::Float {
                    min: 0.,
                    max: 360.,
                    default: 0.,
                    step: 1.,
                },
            },
        ]
    }

    fn halo(&self, params: &Params) -> u32 {
        params
            .int(1)
            .and_then(|d| d.try_into().ok())
            .unwrap_or_default()
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let distance = f64::from(self.halo(params));
        if distance == 0. {
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = src.get(i64::from(x), i64::from(y));
            }
            return Ok(());
        }
        let count = params.int(0).unwrap_or_default();
        let rotation = params.float(2).unwrap_or_default().rem_euclid(360.);
        let offsets: Vec<_> = (0..count)
            .map(|k| {
                let theta = (rotation + 360. * f64::from(k) / f64::from(count)).rem_euclid(360.);
                // Keep axis-aligned samples exactly on pixel centers.
                let (sin, cos) = match theta {
                    0. => (0., 1.),
                    90. => (1., 0.),
                    180. => (0., -1.),
                    270. => (-1., 0.),
                    _ => theta.to_radians().sin_cos(),
                };
                (distance * cos, -distance * sin)
            })
            .collect();
        for (x, y, pixel) in out.pixels_mut() {
            let original = src.get(i64::from(x), i64::from(y));
            let points = offsets
                .iter()
                .map(|(dx, dy)| (f64::from(x) + dx, f64::from(y) + dy));
            let fallback = if original.a == 0 {
                original
            } else {
                Color::TRANSPARENT
            };
            *pixel = path_pixel(src, fallback, points);
        }
        Ok(())
    }
}
