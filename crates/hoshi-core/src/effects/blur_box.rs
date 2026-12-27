use super::blur::{GaussianBlur, Sums, decode};
use super::{Category, Effect, EffectError, EffectId, ParamSpec, Params, SourceView, TileBuf};
use crate::convert::{pixel_index, size_u64};
use crate::{HistoryLabel, MemoryReservation};

/// Averages a clipped square with equal spatial weights and alpha-weighted RGB.
/// The ranges, defaults and formula are Hoshi's choices pending the owner's
/// comparison with Paint.NET 5.2.
pub(super) struct SquareBlur;

impl Effect for SquareBlur {
    fn id(&self) -> EffectId {
        EffectId("blur.square")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::SquareBlur
    }

    fn category(&self) -> Category {
        Category::Blur
    }

    fn schema(&self) -> &'static [ParamSpec] {
        GaussianBlur.schema()
    }

    fn halo(&self, params: &Params) -> u32 {
        GaussianBlur.halo(params)
    }

    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        let radius = self.halo(params);
        if radius == 0 {
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = src.get(x.into(), y.into());
            }
            return Ok(());
        }

        let table = (params.choice(1) == Some(0)).then(|| std::array::from_fn(decode));
        let (width, height) = src.canvas_size();
        let (left, _, right, _) = src.tile_rect();
        let start = left.saturating_sub(radius);
        let end = right.saturating_add(radius).min(width);
        let count = pixel_index(end - start)?;
        let _reservation = MemoryReservation::new(size_u64(count * size_of::<Sums>())?)
            .map_err(|_| EffectError::MemoryLimit)?;
        let mut columns = Vec::new();
        columns
            .try_reserve_exact(count)
            .map_err(|_| EffectError::MemoryLimit)?;

        for (x, y, pixel) in out.pixels_mut() {
            if x == left {
                columns.clear();
                for sx in start..end {
                    let mut column = Sums::default();
                    for sy in y.saturating_sub(radius)..=y.saturating_add(radius).min(height - 1) {
                        column.sample(src.get(sx.into(), sy.into()), 1, table.as_ref());
                    }
                    columns.push(column);
                }
            }
            // Slide a clipped window over the same vertical sums for this row.
            let first = x.saturating_sub(radius);
            let last = x.saturating_add(radius).min(width - 1);
            let mut total = Sums::default();
            for column in columns
                .iter()
                .skip(pixel_index(first - start)?)
                .take(pixel_index(last - first + 1)?)
            {
                total.add_column(column, 1);
            }
            *pixel = total.color();
        }
        Ok(())
    }
}
