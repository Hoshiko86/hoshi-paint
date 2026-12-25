use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::convert::{channel_u8, index_f64, pixel_index, saturating_u8, signed_f64, size_u64};
use crate::{Color, HistoryLabel, MemoryReservation};

/// Uses Paint.NET 3.36's integer kernel weights and averages alpha using
/// only those spatial weights. Linear-light filtering with the sRGB
/// transfer curve is Hoshi's interpretation of "sRGB gamma". The exact 5.x
/// formula is unpublished and comparison with 5.2 output is pending.
pub(super) struct GaussianBlur;

impl Effect for GaussianBlur {
    fn id(&self) -> EffectId {
        EffectId("blur.gaussian")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::GaussianBlur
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
                    max: 200,
                    default: 2,
                },
            },
            ParamSpec {
                id: "gamma",
                kind: ParamKind::Choice {
                    options: &["srgb", "none"],
                    default: 0,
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
                        column.sample(
                            src.get(sx.into(), sy.into()),
                            weight(sy, y, radius),
                            table.as_ref(),
                        );
                    }
                    columns.push(column);
                }
            }
            // Slide a clipped window over the same vertical sums for this row.
            let first = x.saturating_sub(radius);
            let last = x.saturating_add(radius).min(width - 1);
            let mut total = Sums::default();
            for (sx, column) in (first..=last).zip(columns.iter().skip(pixel_index(first - start)?))
            {
                total.add_column(column, weight(sx, x, radius));
            }
            *pixel = total.color();
        }
        Ok(())
    }
}

fn weight(sample: u32, center: u32, radius: u32) -> i64 {
    16 * (i64::from(radius - sample.abs_diff(center)) + 1)
}

#[derive(Default)]
struct Sums {
    wa: i64,
    wc: i64,
    alpha: i64,
    rgb: [i64; 3],
    linear: [f64; 3],
    linear_weight: f64,
}

impl Sums {
    fn sample(&mut self, c: Color, wy: i64, table: Option<&[f64; 256]>) {
        self.wa += wy;
        if c.a == 0 {
            return;
        }
        let a = i64::from(c.a);
        self.alpha += wy * a;
        let p = wy * (a + (a >> 7));
        // Only the RGB sample multiplier is truncated here. The divisor is
        // shifted once, after combining all columns.
        self.wc += p;
        let channels = [c.r, c.g, c.b];
        if let Some(table) = table {
            let w = signed_f64(wy * a);
            self.linear_weight += w;
            for (sum, channel) in self.linear.iter_mut().zip(channels) {
                *sum += w * table[usize::from(channel)];
            }
        } else {
            for (sum, channel) in self.rgb.iter_mut().zip(channels) {
                *sum += (p >> 8) * i64::from(channel);
            }
        }
    }

    fn add_column(&mut self, column: &Self, wx: i64) {
        self.wa += wx * column.wa;
        self.wc += wx * column.wc;
        self.alpha += wx * column.alpha;
        for (sum, value) in self.rgb.iter_mut().zip(column.rgb) {
            *sum += wx * value;
        }
        self.linear_weight += signed_f64(wx) * column.linear_weight;
        for (sum, value) in self.linear.iter_mut().zip(column.linear) {
            *sum += signed_f64(wx) * value;
        }
    }

    fn color(self) -> Color {
        let wc = self.wc >> 8;
        if self.wa == 0 || wc == 0 {
            return Color::TRANSPARENT;
        }
        let [r, g, b] = if self.linear_weight > 0.0 {
            self.linear.map(|v| encode(v / self.linear_weight))
        } else {
            self.rgb.map(|v| channel_u8(v / wc))
        };
        Color::rgba(r, g, b, channel_u8(self.alpha / self.wa))
    }
}

fn decode(channel: usize) -> f64 {
    let v = index_f64(channel) / 255.;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(l: f64) -> u8 {
    let value = if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1. / 2.4) - 0.055
    };
    saturating_u8((value * 255.).round())
}

#[cfg(test)]
mod tests {
    use super::{Color, Effect, GaussianBlur};
    use crate::PixelStore;
    use crate::effects::{ParamValue, render_layer, validate};

    #[test]
    fn blur_preserves_uniform_translucent_alpha_in_both_gamma_modes() {
        for alpha in [128, 15] {
            let source = PixelStore::new(5, 5, Color::rgba(3, 100, 235, alpha));
            for gamma in [0, 1] {
                let params = validate(
                    GaussianBlur.schema(),
                    &[ParamValue::Int(2), ParamValue::Choice(gamma)],
                )
                .unwrap();
                let out = render_layer(&GaussianBlur, &params, &source).unwrap();
                for y in 0..5 {
                    for x in 0..5 {
                        assert_eq!(out.get(x, y).a, alpha, "gamma={gamma}, ({x}, {y})");
                    }
                }
            }
        }
    }
}
