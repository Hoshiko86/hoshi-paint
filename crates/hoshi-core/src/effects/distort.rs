use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::{Color, HistoryLabel, convert::channel_u8};

/// Paint.NET 3.36 corner sampling. The alpha-weighted mean is the straight-alpha
/// equivalent of Pinta's premultiplied blend. Paint.NET 5.2's Scale Down and
/// Scale Up choices are deferred until their algorithms are known.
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
        let mut color = Color::TRANSPARENT;
        let (left, _, _, _) = src.tile_rect();
        for (x, y, pixel) in out.pixels_mut() {
            if n <= 1 {
                *pixel = src.get(x.into(), y.into());
                continue;
            }
            // Start each row even when the tile begins partway through a cell.
            if x == left || x.is_multiple_of(n) {
                let x0 = i64::from(x - x % n);
                let y0 = i64::from(y - y % n);
                let x1 = x0 + i64::from(n - 1);
                let y1 = y0 + i64::from(n - 1);
                // SourceView clamps the far corners to the canvas edges.
                color = blend([
                    src.get(x0, y0),
                    src.get(x1, y0),
                    src.get(x0, y1),
                    src.get(x1, y1),
                ]);
            }
            *pixel = color;
        }
        Ok(())
    }
}

fn blend(corners: [Color; 4]) -> Color {
    let sa: u32 = corners.iter().map(|c| u32::from(c.a)).sum();
    if sa == 0 {
        // Preserve hidden RGB so a uniform transparent background stays sparse.
        return corners[0];
    }
    let mean = |channel: fn(Color) -> u8| {
        let sum: u32 = corners
            .iter()
            .map(|&c| u32::from(channel(c)) * u32::from(c.a))
            .sum();
        channel_u8((2 * sum + sa) / (2 * sa))
    };
    Color::rgba(
        mean(|c| c.r),
        mean(|c| c.g),
        mean(|c| c.b),
        channel_u8((sa + 2) >> 2),
    )
}
