//! Unless noted, formulas come from Paint.NET 3.36, the last open-source release.
//! Comparison with Paint.NET 5.2 output is pending.
use super::{
    ChannelTables, Color, CurvePoints, EffectId, ParamKind, ParamLink, ParamSpec, Params, PixelOp,
};
use crate::HistoryLabel;
use crate::convert::saturating_u8;

fn luma(c: Color) -> f64 {
    (19595.0 * f64::from(c.r) + 38470.0 * f64::from(c.g) + 7471.0 * f64::from(c.b)) / 65536.0
}

fn round_channel(value: f64) -> u8 {
    saturating_u8((value.clamp(0.0, 255.0) + 0.5).floor())
}

/// Stretches each straight RGB channel between its computed endpoints.
pub(super) struct AutoLevel;

impl PixelOp for AutoLevel {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::AutoLevel
    }

    fn id(&self) -> EffectId {
        EffectId("adjust.auto-level")
    }

    fn schema(&self) -> &'static [ParamSpec] {
        const fn endpoint(id: &'static str, default: i32) -> ParamSpec {
            ParamSpec {
                id,
                kind: ParamKind::Int {
                    min: 0,
                    max: 255,
                    default,
                },
            }
        }
        const SCHEMA: &[ParamSpec] = &[
            endpoint("red_low", 0),
            endpoint("red_high", 255),
            endpoint("green_low", 0),
            endpoint("green_high", 255),
            endpoint("blue_low", 0),
            endpoint("blue_high", 255),
        ];
        SCHEMA
    }

    fn apply(&self, params: &Params, c: Color) -> Color {
        use super::ParamValue::Int;
        let &[Int(rl), Int(rh), Int(gl), Int(gh), Int(bl), Int(bh)] = params.0.as_slice() else {
            return c;
        };
        if [rl, rh, gl, gh, bl, bh] == [0, 255, 0, 255, 0, 255] {
            return c;
        }
        if c.a == 0 {
            return c;
        }
        let stretch = |v: u8, low: i32, high: i32| {
            if !(0..=255).contains(&low) || !(0..=255).contains(&high) || high <= low {
                return v;
            }
            let range = high - low;
            let scaled = 2 * (i32::from(v) - low) * 255 + range;
            crate::convert::channel_u8(scaled.div_euclid(2 * range))
        };
        Color::rgba(
            stretch(c.r, rl, rh),
            stretch(c.g, gl, gh),
            stretch(c.b, bl, bh),
            c.a,
        )
    }
}

/// Complements alpha while preserving stored RGB, even for transparent pixels.
pub(super) struct InvertAlpha;
impl PixelOp for InvertAlpha {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::InvertAlpha
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.invert-alpha")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        &[]
    }
    fn apply(&self, _: &Params, c: Color) -> Color {
        Color::rgba(c.r, c.g, c.b, 255 - c.a)
    }
}

/// Complements each visible RGB channel.
pub(super) struct InvertColors;
impl PixelOp for InvertColors {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::InvertColors
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.invert-colors")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        &[]
    }
    fn apply(&self, _: &Params, c: Color) -> Color {
        if c.a == 0 {
            return c;
        }
        Color::rgba(255 - c.r, 255 - c.g, 255 - c.b, c.a)
    }
}

/// Replaces RGB with luma.
/// Unlike Paint.NET 3.36's integer steps, Hoshi keeps full precision and rounds once (ADR 0002 §2b).
pub(super) struct BlackAndWhite;
impl PixelOp for BlackAndWhite {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::BlackAndWhite
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.black-and-white")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        &[]
    }
    fn apply(&self, _: &Params, c: Color) -> Color {
        if c.a == 0 {
            return c;
        }
        let i = round_channel(luma(c));
        Color::rgba(i, i, i, c.a)
    }
}

/// Shifts RGB by a common luma-dependent offset.
/// Unlike Paint.NET 3.36's integer steps, Hoshi keeps full precision and rounds once (ADR 0002 §2b).
pub(super) struct BrightnessContrast;
impl PixelOp for BrightnessContrast {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::BrightnessContrast
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.brightness-contrast")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        const RANGE: ParamKind = ParamKind::Int {
            min: -100,
            max: 100,
            default: 0,
        };
        &[
            ParamSpec {
                id: "brightness",
                kind: RANGE,
            },
            ParamSpec {
                id: "contrast",
                kind: RANGE,
            },
        ]
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        if c.a == 0 {
            return c;
        }
        let (Some(brightness @ -100..=100), Some(contrast @ -100..=100)) =
            (params.int(0), params.int(1))
        else {
            return c;
        };
        let i = luma(c);
        let brightness = f64::from(brightness);
        let shift = match contrast {
            100 => {
                let v = if i + brightness < 128.0 { 0 } else { 255 };
                return Color::rgba(v, v, v, c.a);
            }
            -100..=-1 => {
                (i - 127.0) * (f64::from(contrast) + 100.0) / 100.0 + 127.0 - i + brightness
            }
            0 => brightness,
            _ => (i - 127.0 + brightness) * 100.0 / (100.0 - f64::from(contrast)) + 127.0 - i,
        };
        let apply = |ch: u8| round_channel(f64::from(ch) + shift);
        Color::rgba(apply(c.r), apply(c.g), apply(c.b), c.a)
    }
}

/// Adjusts saturation around luma, rotates hue in HSV, then blends toward white or black.
/// Unlike Paint.NET 3.36's integer steps, Hoshi keeps full precision and rounds once (ADR 0002 §2b).
/// Comparison with Paint.NET 5.2 output is pending owner review.
pub(super) struct HueSaturation;

impl PixelOp for HueSaturation {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::HueSaturation
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.hue-saturation")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        &[
            ParamSpec {
                id: "hue",
                kind: ParamKind::Int {
                    min: -180,
                    max: 180,
                    default: 0,
                },
            },
            ParamSpec {
                id: "saturation",
                kind: ParamKind::Int {
                    min: 0,
                    max: 200,
                    default: 100,
                },
            },
            ParamSpec {
                id: "lightness",
                kind: ParamKind::Int {
                    min: -100,
                    max: 100,
                    default: 0,
                },
            },
        ]
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        let (Some(hue @ -180..=180), Some(saturation @ 0..=200), Some(lightness @ -100..=100)) =
            (params.int(0), params.int(1), params.int(2))
        else {
            return c;
        };
        if (hue, saturation, lightness) == (0, 100, 0) {
            return c;
        }
        if c.a == 0 {
            return c;
        }

        let y = luma(c);
        let saturated = [c.r, c.g, c.b]
            .map(|ch| (y + (f64::from(ch) - y) * f64::from(saturation) / 100.0).clamp(0.0, 255.0));
        let rotated = rotate_hue(saturated, hue);
        let t = f64::from(lightness.abs()) / 100.0;
        let target = if lightness > 0 { 255.0 } else { 0.0 };
        let [r, g, b] = rotated.map(|v| round_channel(v * (1.0 - t) + target * t));
        Color::rgba(r, g, b, c.a)
    }
}

fn rotate_hue(rgb: [f64; 3], offset: i32) -> [f64; 3] {
    if offset == 0 {
        return rgb;
    }
    let [r, g, b] = rgb.map(|v| v / 255.0);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    if delta == 0.0 {
        // Zero saturation, including black, makes hue irrelevant.
        return rgb;
    }
    let hue = if max == r {
        60.0 * ((g - b) / delta)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let hue = hue.rem_euclid(360.0) + f64::from(offset);
    let sector = hue.rem_euclid(360.0) / 60.0;
    let saturation = delta / max;
    let chroma = max * saturation;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let m = max - chroma;
    let channels = match sector {
        ..1.0 => [chroma, x, 0.0],
        ..2.0 => [x, chroma, 0.0],
        ..3.0 => [0.0, chroma, x],
        ..4.0 => [0.0, x, chroma],
        ..5.0 => [x, 0.0, chroma],
        _ => [chroma, 0.0, x],
    };
    channels.map(|t| (t + m) * 255.0)
}

/// Maps selected channels through Paint.NET 3.36's Level curve via Pinta.
/// Hoshi rounds because 3.36's truncation can lose a level to floating-point
/// residue even at the identity settings. Comparison with Paint.NET 5.2
/// output is pending owner review.
pub(super) struct Levels;

impl PixelOp for Levels {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Levels
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.levels")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        const LOW: ParamKind = ParamKind::Int {
            min: 0,
            max: 254,
            default: 0,
        };
        const HIGH: ParamKind = ParamKind::Int {
            min: 1,
            max: 255,
            default: 255,
        };
        const CHANNEL: ParamKind = ParamKind::Bool { default: true };
        &[
            ParamSpec {
                id: "input_low",
                kind: LOW,
            },
            ParamSpec {
                id: "input_high",
                kind: HIGH,
            },
            ParamSpec {
                id: "output_low",
                kind: LOW,
            },
            ParamSpec {
                id: "output_high",
                kind: HIGH,
            },
            ParamSpec {
                id: "gamma",
                kind: ParamKind::Float {
                    min: 0.1,
                    max: 10.0,
                    default: 1.0,
                    step: 0.01,
                },
            },
            ParamSpec {
                id: "red",
                kind: CHANNEL,
            },
            ParamSpec {
                id: "green",
                kind: CHANNEL,
            },
            ParamSpec {
                id: "blue",
                kind: CHANNEL,
            },
        ]
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        use super::ParamValue::{Bool, Float, Int};
        let &[
            Int(lo),
            Int(hi),
            Int(olo),
            Int(ohi),
            Float(gamma),
            Bool(red),
            Bool(green),
            Bool(blue),
        ] = params.0.as_slice()
        else {
            return c;
        };
        if hi <= lo || ohi < olo {
            return c;
        }
        if c.a == 0 {
            return c;
        }
        let [lo, hi, olo, ohi] = [lo, hi, olo, ohi].map(f64::from);
        let map = |channel: u8, enabled: bool| {
            if !enabled {
                return channel;
            }
            let v = f64::from(channel);
            let output = if v < lo {
                olo
            } else if v >= hi {
                ohi
            } else {
                olo + (ohi - olo) * ((v - lo) / (hi - lo)).powf(gamma)
            };
            saturating_u8(output.round())
        };
        Color::rgba(map(c.r, red), map(c.g, green), map(c.b, blue), c.a)
    }
}

/// Quantizes RGB independently. Linked synchronizes the level controls only.
/// Hoshi omits the alpha level mentioned for Paint.NET 5.0
/// because the current docs omit it. The owner will compare
/// the results with Paint.NET 5.2.
pub(super) struct Posterize;

fn posterize_table(levels: i32) -> Option<&'static [u8; 256]> {
    // Share one table per level count across channels and pixels.
    static TABLES: std::sync::LazyLock<[[u8; 256]; 63]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|index| {
            let n = index + 2;
            let (mut j, mut k) = (0, 0);
            std::array::from_fn(|_| {
                let value = u8::try_from(255 * j / (n - 1)).unwrap_or(255);
                k += n;
                if k > 255 {
                    k -= 255;
                    j += 1;
                }
                value
            })
        })
    });
    TABLES.get(usize::try_from(levels).ok()?.checked_sub(2)?)
}

impl PixelOp for Posterize {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Posterize
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.posterize")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        const RANGE: ParamKind = ParamKind::Int {
            min: 2,
            max: 64,
            default: 16,
        };
        &[
            ParamSpec {
                id: "red",
                kind: RANGE,
            },
            ParamSpec {
                id: "green",
                kind: RANGE,
            },
            ParamSpec {
                id: "blue",
                kind: RANGE,
            },
            ParamSpec {
                id: "linked",
                kind: ParamKind::Bool { default: true },
            },
        ]
    }
    fn param_link(&self) -> Option<ParamLink> {
        Some(ParamLink {
            switch: 3,
            members: &[0, 1, 2],
        })
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        if c.a == 0 {
            return c;
        }
        let table = |index| params.int(index).and_then(posterize_table);
        let (Some(red), Some(green), Some(blue)) = (table(0), table(1), table(2)) else {
            return c;
        };
        Color::rgba(
            red[usize::from(c.r)],
            green[usize::from(c.g)],
            blue[usize::from(c.b)],
            c.a,
        )
    }
}

/// Applies Paint.NET 3.36 gamma curves to luma. The blend below full strength
/// is Hoshi's choice because the Paint.NET 5.0 blend is unpublished.
/// Unlike Paint.NET 3.36's integer steps, Hoshi keeps full precision and rounds once (ADR 0002 §2b).
/// Comparison with Paint.NET 5.2 is pending owner review.
pub(super) struct Sepia;

impl PixelOp for Sepia {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Sepia
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.sepia")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        &[ParamSpec {
            id: "intensity",
            kind: ParamKind::Int {
                min: 0,
                max: 100,
                default: 100,
            },
        }]
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        let Some(strength @ 1..=100) = params.int(0) else {
            return c;
        };
        if c.a == 0 {
            return c;
        }
        let y = luma(c);
        let blend = |src: u8, target: f64| {
            let src = f64::from(src);
            round_channel(src + (target - src) * f64::from(strength) / 100.0)
        };
        Color::rgba(
            blend(c.r, 255.0 * (y / 255.0).powf(0.8)),
            blend(c.g, y),
            blend(c.b, 255.0 * (y / 255.0).powf(1.2)),
            c.a,
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Knot {
    x: f64,
    y: f64,
    second: f64,
}

/// Natural cubic spline with flat extensions beyond the end knots.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spline(Vec<Knot>);

impl Spline {
    /// Solves the tridiagonal system with zero second derivatives at both ends.
    pub(super) fn new(curve: &CurvePoints) -> Self {
        let points = curve.points();
        let mut knots: Vec<_> = points
            .iter()
            .map(|&(x, y)| Knot {
                x: x.into(),
                y: y.into(),
                second: 0.,
            })
            .collect();
        // Forward elimination stores the reduced upper diagonal in second.
        let mut rhs = [0.; 32];
        let (mut upper, mut prev) = (0., 0.);
        for (([a, b, c], knot), value) in points
            .array_windows()
            .zip(knots.iter_mut().skip(1))
            .zip(&mut rhs)
        {
            let left = f64::from(b.0 - a.0);
            let right = f64::from(c.0 - b.0);
            let slope_change = (f64::from(c.1) - knot.y) / right - (knot.y - f64::from(a.1)) / left;
            let pivot = 2. * (left + right) - left * upper;
            upper = right / pivot;
            prev = (6. * slope_change - left * prev) / pivot;
            knot.second = upper;
            *value = prev;
        }
        let mut next = 0.;
        for (knot, value) in knots
            .iter_mut()
            .skip(1)
            .take(points.len() - 2)
            .zip(rhs)
            .rev()
        {
            knot.second = value - knot.second * next;
            next = knot.second;
        }
        Self(knots)
    }

    pub(super) fn evaluate(&self, x: f64) -> f64 {
        let (lower, upper) = self.0.split_at(self.0.partition_point(|k| k.x < x));
        match (lower.last(), upper.first()) {
            (Some(a), Some(b)) => {
                let h = b.x - a.x;
                let t = (x - a.x) / h;
                let u = 1. - t;
                let bend = ((u * u * u - u) * a.second + (t * t * t - t) * b.second) * h * h / 6.;
                // Divide last so straight segments preserve exact half-channel ties.
                let line = a.y + (b.y - a.y) * (x - a.x) / h;
                (line + bend).clamp(0., 255.)
            }
            (Some(end), None) | (None, Some(end)) => end.y,
            (None, None) => x,
        }
    }
}

/// Maps luminosity or individual RGB channels while preserving alpha.
pub(super) struct Curves;
impl PixelOp for Curves {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Curves
    }
    fn id(&self) -> EffectId {
        EffectId("adjust.curves")
    }
    fn schema(&self) -> &'static [ParamSpec] {
        const CURVE: ParamKind = ParamKind::Curve {
            default: CurvePoints::IDENTITY,
        };
        &[
            ParamSpec {
                id: "mode",
                kind: ParamKind::Choice {
                    options: &["luminosity", "rgb"],
                    default: 0,
                },
            },
            ParamSpec {
                id: "luminosity",
                kind: CURVE,
            },
            ParamSpec {
                id: "red",
                kind: CURVE,
            },
            ParamSpec {
                id: "green",
                kind: CURVE,
            },
            ParamSpec {
                id: "blue",
                kind: CURVE,
            },
        ]
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        if c.a == 0 {
            return c;
        }
        let spline = |index| params.1.iter().find(|(i, _)| *i == index).map(|(_, s)| s);
        if params.choice(0) == Some(1) {
            let channel = |index, value: u8| {
                spline(index).map_or(value, |s| round_channel(s.evaluate(value.into())))
            };
            return Color::rgba(channel(2, c.r), channel(3, c.g), channel(4, c.b), c.a);
        }
        let Some(curve) = spline(1) else { return c };
        let [r, g, b] = [c.r, c.g, c.b].map(f64::from);
        let y = (299.0 * r + 587.0 * g + 114.0 * b) / 1000.0;
        let d = curve.evaluate(y) - y;
        Color::rgba(
            round_channel(r + d),
            round_channel(g + d),
            round_channel(b + d),
            c.a,
        )
    }
}

fn gain_table(stops: f64) -> [u8; 256] {
    use super::blur::{decode, encode};
    let gain = stops.exp2();
    std::array::from_fn(|v| encode((decode(v) * gain).clamp(0.0, 1.0)))
}

/// Scales linear RGB by two per photographic stop. The formula and ±4 EV
/// range are Hoshi choices pending comparison with Paint.NET 5.2.
/// Each tile builds channel tables once per parameter set.
pub(super) struct Exposure;

impl PixelOp for Exposure {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::Exposure
    }

    fn id(&self) -> EffectId {
        EffectId("adjust.exposure")
    }

    fn schema(&self) -> &'static [ParamSpec] {
        &[ParamSpec {
            id: "exposure",
            kind: ParamKind::Float {
                min: -4.0,
                max: 4.0,
                default: 0.0,
                step: 0.01,
            },
        }]
    }

    fn channel_tables(&self, params: &Params) -> Option<ChannelTables> {
        let exposure = params.float(0)?;
        (exposure != 0.0).then(|| ChannelTables([gain_table(exposure); 3]))
    }

    fn apply(&self, params: &Params, c: Color) -> Color {
        self.channel_tables(params)
            .map_or(c, |tables| tables.apply(c))
    }
}

/// Warms or cools linear RGB and shifts green toward or away from magenta.
/// The gain formula and both ±100 ranges are Hoshi choices pending comparison
/// with Paint.NET 5.2.
/// Each tile builds channel tables once per parameter set.
pub(super) struct TemperatureTint;

impl PixelOp for TemperatureTint {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::TemperatureTint
    }

    fn id(&self) -> EffectId {
        EffectId("adjust.temperature-tint")
    }

    fn schema(&self) -> &'static [ParamSpec] {
        const RANGE: ParamKind = ParamKind::Int {
            min: -100,
            max: 100,
            default: 0,
        };
        &[
            ParamSpec {
                id: "temperature",
                kind: RANGE,
            },
            ParamSpec {
                id: "tint",
                kind: RANGE,
            },
        ]
    }

    fn channel_tables(&self, params: &Params) -> Option<ChannelTables> {
        let temperature = params.int(0)?;
        let tint = params.int(1)?;
        if temperature == 0 && tint == 0 {
            return None;
        }
        let t = f64::from(temperature) / 100.0;
        let m = f64::from(tint) / 100.0;
        Some(ChannelTables([0.5 * t, -0.5 * m, -0.5 * t].map(gain_table)))
    }

    fn apply(&self, params: &Params, c: Color) -> Color {
        self.channel_tables(params)
            .map_or(c, |tables| tables.apply(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{ParamValue, validate};

    #[test]
    fn natural_spline_preserves_fractional_values() {
        let points = CurvePoints::new(&[(0, 0), (64, 32), (192, 224), (255, 255)]).unwrap();
        let spline = Spline::new(&points);
        for (x, y) in [
            (0., 0.),
            (32., 9.9762),
            (64., 32.),
            (128., 128.1901),
            (192., 224.),
            (224., 245.5965),
            (255., 255.),
        ] {
            assert!((spline.evaluate(x) - y).abs() <= 1e-4, "x={x}");
        }
    }

    #[test]
    fn curves_round_gray_half_up_in_luminosity_and_rgb_modes() {
        let curve = ParamValue::Curve(CurvePoints::new(&[(0, 0), (128, 192)]).unwrap());
        let gray = Color::rgba(39, 39, 39, 255);
        for mode in [0, 1] {
            let values = [ParamValue::Choice(mode), curve, curve, curve, curve];
            let params = validate(Curves.schema(), &values).unwrap();
            assert_eq!(
                Curves.apply(&params, gray),
                Color::rgba(59, 59, 59, 255),
                "mode={mode}"
            );
        }
    }

    #[test]
    fn zero_sepia_preserves_transparent_white() {
        let zero = validate(Sepia.schema(), &[ParamValue::Int(0)]).unwrap();
        let white = Color::rgba(255, 255, 255, 0);
        assert_eq!(Sepia.apply(&zero, white), white);
    }

    #[test]
    fn sepia_channels_match_reference_curves() {
        let full = validate(Sepia.schema(), &[ParamValue::Int(100)]).unwrap();
        for i in 0..=u8::MAX {
            let pixel = Sepia.apply(&full, Color::rgba(i, i, i, 255));
            for (channel, gamma) in [(pixel.r, 0.8), (pixel.b, 1.2)] {
                let normalized = f64::from(i) / 255.0;
                let expected = saturating_u8((255.0 * normalized.powf(gamma)).round());
                assert_eq!(channel, expected, "gamma {gamma}, luma {i}");
            }
        }
    }
}
