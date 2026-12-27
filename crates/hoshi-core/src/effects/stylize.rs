use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
    local_histogram::{self, percentile},
};
use crate::convert::saturating_u8;
use crate::{Color, HistoryLabel};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_4};

/// Paint.NET 3.36 uses opaque byte luma, exposing hidden RGB as edges.
/// Hoshi premultiplies in f64 and rounds only the final gray level
/// (owner decision 2026-12-27, ADR 0002 §2b).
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
        let kernel = kernel(params, 0.);
        for (x, y, pixel) in out.pixels_mut() {
            let mut sum = 0.;
            for (weight, color) in samples(src, &kernel, x, y) {
                let luma = (19595. * f64::from(color.r)
                    + 38470. * f64::from(color.g)
                    + 7471. * f64::from(color.b))
                    / 65536.;
                sum += weight * (luma * f64::from(color.a) / 255.);
            }
            let v = saturating_u8(((sum + 128.).clamp(0., 255.) + 0.5).floor());
            *pixel = Color::rgba(v, v, v, 255);
        }
        Ok(())
    }
}

/// Uses the first bin reaching each rank, like Median. Pinta's Paint.NET
/// 3.36 scan goes one bin past it, turning uniform alpha 128 into 129.
/// The Paint.NET 5.2 Quality setting is omitted. Comparing against 5.2
/// output remains a reference task for the owner.
pub(super) struct Outline;

impl Effect for Outline {
    fn id(&self) -> EffectId {
        EffectId("stylize.outline")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Outline
    }

    fn category(&self) -> Category {
        Category::Stylize
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "thickness",
                kind: ParamKind::Int {
                    min: 1,
                    max: 200,
                    default: 3,
                },
            },
            ParamSpec {
                id: "intensity",
                kind: ParamKind::Int {
                    min: 0,
                    max: 100,
                    default: 50,
                },
            },
        ]
    }

    fn halo(&self, params: &Params) -> u32 {
        params
            .int(0)
            .and_then(|t| t.try_into().ok())
            .unwrap_or_default()
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let intensity = params
            .int(1)
            .and_then(|i| u32::try_from(i).ok())
            .filter(|&i| i <= 100)
            .ok_or(EffectError::InvalidParameter { param: "intensity" })?;
        local_histogram::render(src, out, self.halo(params), |area, [r, g, b, a]| {
            let low = area * (100 - intensity) / 200;
            let high = area * (100 + intensity) / 200;
            let edge = |channel| 255 - (percentile(channel, high) - percentile(channel, low));
            Color::rgba(edge(r), edge(g), edge(b), percentile(a, high))
        })
    }
}

/// Paint.NET 3.36 forces opaque output and truncates channels. Hoshi
/// filters premultiplied RGB, preserves source alpha and rounds once to
/// avoid revealing erased colors or darkening uniform areas
/// (owner decision 2026-12-27, ADR 0002 §2b).
pub(super) struct Relief;

impl Effect for Relief {
    fn id(&self) -> EffectId {
        EffectId("stylize.relief")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Relief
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
                default: 45.,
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
        let kernel = kernel(params, 1.);
        for (x, y, pixel) in out.pixels_mut() {
            let a = src.get(x.into(), y.into()).a;
            if a == 0 {
                *pixel = Color::TRANSPARENT;
                continue;
            }
            let (mut r, mut g, mut b) = (0., 0., 0.);
            for (weight, color) in samples(src, &kernel, x, y) {
                let premultiply = |ch: u8| f64::from(ch) * f64::from(color.a) / 255.;
                r += weight * premultiply(color.r);
                g += weight * premultiply(color.g);
                b += weight * premultiply(color.b);
            }
            let straight = |sum: f64| {
                let value = if a == 255 {
                    sum
                } else {
                    sum * 255. / f64::from(a)
                };
                saturating_u8(value.round())
            };
            *pixel = Color::rgba(straight(r), straight(g), straight(b), a);
        }
        Ok(())
    }
}

type Kernel = [(i64, i64, f64); 9];

fn kernel(params: &Params, center: f64) -> Kernel {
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
    [
        (-1, -1, weight(1.)),
        (0, -1, weight(2.)),
        (1, -1, weight(3.)),
        (-1, 0, weight(0.)),
        (0, 0, center),
        (1, 0, weight(4.)),
        (-1, 1, weight(-1.)),
        (0, 1, weight(-2.)),
        (1, 1, weight(-3.)),
    ]
}

fn samples<'a>(
    src: &'a SourceView<'_>,
    kernel: &'a Kernel,
    x: u32,
    y: u32,
) -> impl Iterator<Item = (f64, Color)> + 'a {
    let (width, height) = src.canvas_size();
    kernel.iter().filter_map(move |&(dx, dy, weight)| {
        let sx = i64::from(x) + dx;
        let sy = i64::from(y) + dy;
        (weight != 0.
            && (0..i64::from(width)).contains(&sx)
            && (0..i64::from(height)).contains(&sy))
        .then(|| (weight, src.get(sx, sy)))
        .filter(|(_, color)| color.a != 0)
    })
}
