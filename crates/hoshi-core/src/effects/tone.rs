use super::blur::{decode, encode};
use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::convert::{pixel_index, signed_f64, size_u64};
use crate::{Color, HistoryLabel, MemoryReservation};

/// Hoshi's choice of controls and Gaussian luminance mask for local exposure.
/// Paint.NET does not publish its formula. Comparison with 5.2 is pending.
pub(super) struct HighlightsShadows;

const STRENGTH: ParamKind = ParamKind::Int {
    min: 0,
    max: 100,
    default: 0,
};

impl Effect for HighlightsShadows {
    fn id(&self) -> EffectId {
        EffectId("adjust.highlights-shadows")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::HighlightsShadows
    }

    fn category(&self) -> Category {
        Category::Adjustment
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "shadows",
                kind: STRENGTH,
            },
            ParamSpec {
                id: "highlights",
                kind: STRENGTH,
            },
            ParamSpec {
                id: "radius",
                kind: ParamKind::Int {
                    min: 1,
                    max: 100,
                    default: 30,
                },
            },
        ]
    }

    fn halo(&self, params: &Params) -> u32 {
        if params.int(0) == Some(0) && params.int(1) == Some(0) {
            return 0;
        }
        params.int(2).and_then(|r| r.try_into().ok()).unwrap_or(30)
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let shadows = f64::from(params.int(0).unwrap_or_default()) / 100.;
        let highlights = f64::from(params.int(1).unwrap_or_default()) / 100.;
        if shadows == 0. && highlights == 0. {
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = src.get(x.into(), y.into());
            }
            return Ok(());
        }

        let radius = self.halo(params);
        let sigma = f64::from(radius) / 3.;
        let r = i64::from(radius);
        let mut weights = [0.; 201];
        let kernel = weights
            .get_mut(..pixel_index(2 * radius + 1)?)
            .ok_or(EffectError::InvalidParameter { param: "radius" })?;
        for (w, offset) in kernel.iter_mut().zip(-r..=r) {
            *w = (-0.5 * (signed_f64(offset) / sigma).powi(2)).exp();
        }

        let table = std::array::from_fn(decode);
        let (left, _, right, _) = src.tile_rect();
        let count = pixel_index(right - left + 2 * radius)?;
        let _reservation = MemoryReservation::new(size_u64(count * size_of::<Sums>())?)
            .map_err(|_| EffectError::MemoryLimit)?;
        let mut columns = Vec::new();
        columns
            .try_reserve_exact(count)
            .map_err(|_| EffectError::MemoryLimit)?;
        for (x, y, pixel) in out.pixels_mut() {
            if x == left {
                columns.clear();
                for sx in i64::from(left) - r..i64::from(right) + r {
                    columns.push(column(src, sx, i64::from(y) - r, kernel, &table));
                }
            }
            let c = src.get(x.into(), y.into());
            if c.a == 0 {
                *pixel = c;
                continue;
            }
            let m = mask(columns.iter().skip(pixel_index(x - left)?), kernel);
            let gain = (2. * shadows * (1. - m).powi(2) - 2. * highlights * m.powi(2)).exp2();
            let [r, g, b] =
                [c.r, c.g, c.b].map(|v| encode((table[usize::from(v)] * gain).clamp(0., 1.)));
            *pixel = Color::rgba(r, g, b, c.a);
        }
        Ok(())
    }
}

// Carry both sums through both passes so transparent samples have zero weight.
#[derive(Default)]
struct Sums {
    light: f64,
    alpha: f64,
}

fn column(src: &SourceView<'_>, x: i64, top: i64, kernel: &[f64], table: &[f64; 256]) -> Sums {
    let mut sum = Sums::default();
    for (y, w) in (top..).zip(kernel) {
        let c = src.get(x, y);
        let [r, g, b] = [c.r, c.g, c.b].map(|v| table[usize::from(v)]);
        let weight = w * f64::from(c.a);
        sum.light += weight * (0.2126 * r + 0.7152 * g + 0.0722 * b);
        sum.alpha += weight;
    }
    sum
}

fn mask<'a>(columns: impl Iterator<Item = &'a Sums>, kernel: &[f64]) -> f64 {
    let mut sum = Sums::default();
    for (col, w) in columns.zip(kernel) {
        sum.light += w * col.light;
        sum.alpha += w * col.alpha;
    }
    if sum.alpha == 0. {
        0.
    } else {
        sum.light / sum.alpha
    }
}
