use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::{Color, HistoryLabel, TILE_SIZE, convert::channel_u8};

/// Hoshi averages the whole cell instead of Paint.NET 3.36's four corners
/// (owner decision 2026-12-27). Paint.NET 5.2's Scale Down and Scale Up
/// options remain out of scope.
pub(super) struct Pixelate;

impl Effect for Pixelate {
    fn id(&self) -> EffectId {
        EffectId("distort.pixelate")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Pixelate
    }

    fn category(&self) -> Category {
        Category::Distort
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[ParamSpec {
            id: "cell_size",
            kind: ParamKind::Int {
                min: 1,
                max: 100,
                default: 2,
            },
        }]
    }

    fn halo(&self, params: &Params) -> u32 {
        params
            .int(0)
            .filter(|&n| n > 1)
            .and_then(|n| n.try_into().ok())
            .unwrap_or(0)
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let n = self.halo(params);
        if n <= 1 {
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = src.get(x.into(), y.into());
            }
            return Ok(());
        }

        let (left, top, _, _) = src.tile_rect();
        let mut row = [Color::TRANSPARENT; TILE_SIZE as usize];
        let mut color = Color::TRANSPARENT;
        for (x, y, pixel) in out.pixels_mut() {
            // The first cell can straddle either tile boundary.
            if x == left || x.is_multiple_of(n) {
                let column = (x / n - left / n) as usize;
                let cached = row.get_mut(column).ok_or(EffectError::MemoryLimit)?;
                if y == top || y.is_multiple_of(n) {
                    *cached = cell_mean(src, x - x % n, y - y % n, n);
                }
                color = *cached;
            }
            *pixel = color;
        }
        Ok(())
    }
}

fn cell_mean(src: &SourceView<'_>, left: u32, top: u32, n: u32) -> Color {
    let (width, height) = src.canvas_size();
    let right = left.saturating_add(n).min(width);
    let bottom = top.saturating_add(n).min(height);
    let count = (right - left) * (bottom - top);
    // At most 100 × 100 samples contribute 255 × 255 each per channel.
    let (mut red, mut green, mut blue, mut alpha) = (0u32, 0u32, 0u32, 0u32);
    for y in top..bottom {
        for x in left..right {
            let c = src.get(x.into(), y.into());
            let a = u32::from(c.a);
            red += u32::from(c.r) * a;
            green += u32::from(c.g) * a;
            blue += u32::from(c.b) * a;
            alpha += a;
        }
    }
    if alpha == 0 {
        // Preserve hidden RGB so a uniform transparent background stays sparse.
        return src.get(left.into(), top.into());
    }
    let mean = |sum: u32| channel_u8((sum + alpha / 2) / alpha);
    Color::rgba(
        mean(red),
        mean(green),
        mean(blue),
        channel_u8((alpha + count / 2) / count),
    )
}
