use super::{
    Category, Effect, EffectError, EffectId, ParamKind, ParamSpec, Params, SourceView, TileBuf,
};
use crate::convert::{
    channel_u8, index_f64, pixel_index, saturating_i64, saturating_u8, signed_f64, size_u64,
};
use crate::{Color, HistoryLabel, MemoryReservation};

/// Uses Paint.NET 3.36's integer kernel weights and averages alpha using
/// only those spatial weights. Alpha and encoded RGB round half up once
/// instead of truncating as in 3.36 (ADR 0002 §2b).
/// Linear-light filtering with the sRGB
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

// At radius 200 each axis sums to 16 * 201². Even the largest RGB
// numerator (16 * 201²)² * 255² is below 2.8e16, safe to round in i64.
#[derive(Default)]
pub(super) struct Sums {
    wa: i64,
    alpha: i64,
    rgb: [i64; 3],
    linear: [f64; 3],
    nonlinear_weight: [i64; 3],
}

impl Sums {
    pub(super) fn sample(&mut self, c: Color, wy: i64, table: Option<&[f64; 256]>) {
        self.wa += wy;
        if c.a == 0 {
            return;
        }
        let weight = wy * i64::from(c.a);
        self.alpha += weight;
        let channels = [c.r, c.g, c.b];
        for (sum, channel) in self.rgb.iter_mut().zip(channels) {
            *sum += weight * i64::from(channel);
        }
        if let Some(table) = table {
            let w = signed_f64(weight);
            for (i, channel) in channels.into_iter().enumerate() {
                self.linear[i] += w * table[usize::from(channel)];
                if channel > 10 {
                    self.nonlinear_weight[i] += weight;
                }
            }
        }
    }

    /// Negative weights remove a departing column from a sliding window.
    pub(super) fn add_column(&mut self, column: &Self, wx: i64) {
        self.wa += wx * column.wa;
        self.alpha += wx * column.alpha;
        for (sum, value) in self.rgb.iter_mut().zip(column.rgb) {
            *sum += wx * value;
        }
        for (sum, value) in self
            .nonlinear_weight
            .iter_mut()
            .zip(column.nonlinear_weight)
        {
            *sum += wx * value;
        }
        for (sum, value) in self.linear.iter_mut().zip(column.linear) {
            *sum += signed_f64(wx) * value;
        }
    }

    /// Tests the unrounded alpha sum, including faint contributions.
    pub(super) fn has_alpha(&self) -> bool {
        self.alpha != 0
    }

    pub(super) fn color(&self) -> Color {
        if self.wa == 0 || self.alpha == 0 {
            return Color::TRANSPARENT;
        }
        let [r, g, b] = std::array::from_fn(|i| {
            // In the linear segment the transfer factors cancel exactly.
            if self.nonlinear_weight[i] == 0 {
                channel_u8((self.rgb[i] + self.alpha / 2) / self.alpha)
            } else {
                encode(self.linear[i] / signed_f64(self.alpha))
            }
        });
        Color::rgba(r, g, b, channel_u8((self.alpha + self.wa / 2) / self.wa))
    }
}

pub(super) fn decode(channel: usize) -> f64 {
    let v = index_f64(channel) / 255.;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn encode(l: f64) -> u8 {
    let value = if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1. / 2.4) - 0.055
    };
    saturating_u8((value * 255.).round())
}

/// Selects the first bin reaching the requested rank so uniform images stay
/// unchanged. Pinta and Paint.NET 3.36 return one bin higher. Comparison
/// with Paint.NET 5.2 output remains a reference task for the owner.
pub(super) struct Median;

const MEDIAN_SCHEMA: &[ParamSpec] = &[
    ParamSpec {
        id: "radius",
        kind: ParamKind::Int {
            min: 1,
            max: 200,
            default: 10,
        },
    },
    ParamSpec {
        id: "percentile",
        kind: ParamKind::Int {
            min: 0,
            max: 100,
            default: 50,
        },
    },
];

impl Effect for Median {
    fn id(&self) -> EffectId {
        EffectId("blur.median")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Median
    }

    fn category(&self) -> Category {
        Category::Blur
    }

    fn schema(&self) -> &'static [ParamSpec] {
        MEDIAN_SCHEMA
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
        let percentile = params
            .int(1)
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or_default();
        super::local_histogram::render(src, out, self.halo(params), |area, bins| {
            let rank = (area * percentile).div_ceil(100);
            let [r, g, b, a] = bins
                .each_ref()
                .map(|channel| super::local_histogram::percentile(channel, rank));
            Color::rgba(r, g, b, a)
        })
    }
}

/// Keeps Paint.NET 3.36's sample positions but replaces equal weights with
/// Hoshi's Gaussian (σ = 0.25 of the line centered, 0.5 from the pixel
/// otherwise). Paint.NET 5.1's exact weights are unpublished (owner decision
/// 2026-12-27).
pub(super) struct MotionBlur;

const MAX_DISTANCE: i32 = 200;

impl Effect for MotionBlur {
    fn id(&self) -> EffectId {
        EffectId("blur.motion")
    }

    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::MotionBlur
    }

    fn category(&self) -> Category {
        Category::Blur
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "angle",
                kind: ParamKind::Float {
                    min: -180.,
                    max: 180.,
                    default: 25.,
                    step: 1.,
                },
            },
            ParamSpec {
                id: "distance",
                kind: ParamKind::Int {
                    min: 1,
                    max: MAX_DISTANCE,
                    default: 10,
                },
            },
            ParamSpec {
                id: "centered",
                kind: ParamKind::Bool { default: true },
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
        let distance = self.halo(params);
        let angle = params.float(0).unwrap_or_default();
        let centered = params.bool(2).unwrap_or_default();
        let angle = if centered {
            angle.rem_euclid(180.)
        } else {
            angle
        };
        let count = (1 + distance) * 3 / 2;
        let mut offsets = [(0., 0., 0.); 301]; // (1 + 200) * 3 / 2 at maximum distance
        let line = offsets
            .get_mut(..pixel_index(count)?)
            .ok_or(EffectError::InvalidParameter { param: "distance" })?;
        let (sin, cos) = (angle + 180.).to_radians().sin_cos();
        // Keep cardinal lines exactly on the canvas at the first row or column.
        let dx = if angle.abs() == 90. {
            0.
        } else {
            f64::from(distance) * cos
        };
        let dy = if angle == 0. || angle.abs() == 180. {
            0.
        } else {
            -f64::from(distance) * sin
        };
        let (sx, sy) = if centered {
            (-dx / 2., -dy / 2.)
        } else {
            (0., 0.)
        };
        let (peak, sigma) = if centered { (0.5, 0.25) } else { (0., 0.5) };
        for (i, point) in (0..count).zip(line.iter_mut()) {
            let frac = f64::from(i) / f64::from(count - 1);
            let weight = (-0.5 * ((frac - peak) / sigma).powi(2)).exp();
            *point = (sx + frac * dx, sy + frac * dy, weight);
        }
        for (x, y, pixel) in out.pixels_mut() {
            *pixel = motion_pixel(src, x, y, line);
        }
        Ok(())
    }
}

fn motion_pixel(src: &SourceView<'_>, x: u32, y: u32, line: &[(f64, f64, f64)]) -> Color {
    const EPSILON: f64 = 1e-9;
    let (width, height) = src.canvas_size();
    let (max_x, max_y) = (f64::from(width - 1), f64::from(height - 1));
    let mut sum = [0.; 4];
    let mut kept = 0.;
    for &(dx, dy, weight) in line {
        let (u, v) = (f64::from(x) + dx, f64::from(y) + dy);
        if u < -EPSILON || v < -EPSILON || u > max_x + EPSILON || v > max_y + EPSILON {
            continue;
        }
        let (u, v) = (u.clamp(0., max_x), v.clamp(0., max_y));
        for (total, sample) in sum.iter_mut().zip(bilinear(src, u, v)) {
            *total += weight * sample;
        }
        kept += weight;
    }
    let [r, g, b, a] = sum;
    if kept == 0. {
        return src.get(i64::from(x), i64::from(y));
    }
    if a == 0. {
        return Color::TRANSPARENT;
    }
    let alpha = a / kept;
    let channel = |c: f64| saturating_u8((c / kept * 255. / alpha).round());
    Color::rgba(
        channel(r),
        channel(g),
        channel(b),
        saturating_u8(alpha.round()),
    )
}

pub(super) fn bilinear(src: &SourceView<'_>, x: f64, y: f64) -> [f64; 4] {
    let (x0, y0) = (saturating_i64(x.floor()), saturating_i64(y.floor()));
    let (fx, fy) = (x.fract(), y.fract());
    let mut sample = [0.; 4];
    for (u, v, weight) in [
        (x0, y0, (1. - fx) * (1. - fy)),
        (x0 + 1, y0, fx * (1. - fy)),
        (x0, y0 + 1, (1. - fx) * fy),
        (x0 + 1, y0 + 1, fx * fy),
    ] {
        let c = src.get(u, v);
        let a = f64::from(c.a);
        let [r, g, b] = [c.r, c.g, c.b].map(|v| f64::from(v) * a / 255.);
        for (total, value) in sample.iter_mut().zip([r, g, b, a]) {
            *total += value * weight;
        }
    }
    sample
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

    #[test]
    fn shortest_one_sided_motion_blur_favors_the_current_pixel() {
        use ParamValue::{Bool, Float, Int};

        let blur = super::MotionBlur;
        let params = validate(blur.schema(), &[Float(0.), Int(1), Bool(false)]).unwrap();
        let mut source = PixelStore::new(2, 1, Color::TRANSPARENT);
        source.set(1, 0, Color::rgba(255, 0, 0, 255)).unwrap();
        let out = render_layer(&blur, &params, &source).unwrap();
        // Opacities 255, 127.5 and 0 have weights 1, exp(-0.5) and exp(-2).
        assert_eq!(out.get(1, 0), Color::rgba(255, 0, 0, 191));
    }
}
