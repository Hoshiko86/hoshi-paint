use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
    local_histogram,
};
use crate::{Color, HistoryLabel, convert::channel_u8};

/// Pinta interpolates premultiplied colors in f32 at -0.5 and truncates.
/// Hoshi uses straight RGBA and integer half-up rounding for exact .5 ties.
/// Comparison with Paint.NET 5.2 output remains an owner reference task.
pub(super) struct Sharpen;

impl Effect for Sharpen {
    fn id(&self) -> EffectId {
        EffectId("photo.sharpen")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Sharpen
    }

    fn category(&self) -> Category {
        Category::Photo
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[ParamSpec {
            id: "amount",
            kind: ParamKind::Int {
                min: 1,
                max: 20,
                default: 2,
            },
        }]
    }

    fn halo(&self, params: &Params) -> u32 {
        params.int(0).and_then(|r| r.try_into().ok()).unwrap_or(2)
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        local_histogram::render_at(src, out, self.halo(params), |x, y, area, [r, g, b, a]| {
            let s = src.get(x, y);
            let rank = (area * 50).div_ceil(100);
            let sharpen = |value: u8, bins: &[u32; 256]| {
                let median = i32::from(local_histogram::percentile(bins, rank));
                channel_u8((3 * i32::from(value) - median + 1).div_euclid(2))
            };
            Color::rgba(
                sharpen(s.r, r),
                sharpen(s.g, g),
                sharpen(s.b, b),
                sharpen(s.a, a),
            )
        })
    }
}
