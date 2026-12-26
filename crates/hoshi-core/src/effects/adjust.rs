//! Formulas from Paint.NET 3.36, the last open-source release.
//! Comparison with Paint.NET 5.2 output is pending.
use super::{Color, EffectId, ParamKind, ParamSpec, Params, PixelOp};
use crate::HistoryLabel;
use crate::convert::{channel_u8, saturating_u8};
use std::sync::LazyLock;

fn intensity(c: Color) -> u8 {
    let weighted = 7471 * u32::from(c.b) + 38470 * u32::from(c.g) + 19595 * u32::from(c.r);
    channel_u8(weighted >> 16)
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
            return Color::TRANSPARENT;
        }
        Color::rgba(255 - c.r, 255 - c.g, 255 - c.b, c.a)
    }
}

/// Replaces RGB with integer luma.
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
            return Color::TRANSPARENT;
        }
        let i = intensity(c);
        Color::rgba(i, i, i, c.a)
    }
}

/// Shifts RGB by a common luma-dependent offset.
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
            return Color::TRANSPARENT;
        }
        let (Some(brightness @ -100..=100), Some(contrast @ -100..=100)) =
            (params.int(0), params.int(1))
        else {
            return c;
        };
        let i = i32::from(intensity(c));
        let shift = match contrast {
            100 => {
                let v = if i + brightness < 128 { 0 } else { 255 };
                return Color::rgba(v, v, v, c.a);
            }
            -100..=-1 => (i - 127) * (contrast + 100) / 100 + 127 - i + brightness,
            0 => brightness,
            _ => (i - 127 + brightness) * 100 / (100 - contrast) + 127 - i,
        };
        let apply = |ch: u8| channel_u8(i32::from(ch) + shift);
        Color::rgba(apply(c.r), apply(c.g), apply(c.b), c.a)
    }
}

/// Uses Paint.NET 3.36's saturation step and lightness constants via Pinta.
/// Unlike 3.36, Hoshi keeps fractional hue in f64 to prevent gradient banding.
/// Lightness blending uses a divisor of 255 instead of 256 so full white stays 255.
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
            return Color::TRANSPARENT;
        }

        let i = i32::from(intensity(c));
        let factor = saturation * 1024 / 100;
        let saturated =
            [c.r, c.g, c.b].map(|v| channel_u8((i * 1024 + (i32::from(v) - i) * factor) >> 10));
        let rotated = rotate_hue(saturated, hue);
        let a = lightness.abs() * 255 / 100;
        let target = if lightness > 0 { 255 } else { 0 };
        let [r, g, b] =
            rotated.map(|v| channel_u8((i32::from(v) * (255 - a) + target * a + 127) / 255));
        Color::rgba(r, g, b, c.a)
    }
}

fn rotate_hue(rgb: [u8; 3], offset: i32) -> [u8; 3] {
    if offset == 0 {
        return rgb;
    }
    let [r, g, b] = rgb.map(|v| f64::from(v) / 255.0);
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
    channels.map(|t| saturating_u8(((t + m) * 255.0).round()))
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
            return Color::TRANSPARENT;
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

/// Quantizes RGB independently. Hoshi omits the alpha level mentioned for
/// Paint.NET 5.0 because the current docs omit it. The owner will compare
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
        ]
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        if c.a == 0 {
            return Color::TRANSPARENT;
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
/// Comparison with Paint.NET 5.2 is pending owner review.
pub(super) struct Sepia;

static SEPIA_RED: LazyLock<[u8; 256]> = LazyLock::new(|| sepia_table(0.8));
static SEPIA_BLUE: LazyLock<[u8; 256]> = LazyLock::new(|| sepia_table(1.2));

fn sepia_table(gamma: f32) -> [u8; 256] {
    let mut table = [255; 256];
    for (entry, i) in table.iter_mut().zip(0..u8::MAX) {
        let normalized = f64::from(f32::from(i) / 255.0);
        *entry = saturating_u8(255.0 * normalized.powf(f64::from(gamma)));
    }
    table
}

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
            return Color::TRANSPARENT;
        }
        let i = intensity(c);
        let blend = |src: u8, target: u8| {
            let src = f64::from(src);
            saturating_u8((src + (f64::from(target) - src) * f64::from(strength) / 100.0).round())
        };
        Color::rgba(
            blend(c.r, SEPIA_RED[usize::from(i)]),
            blend(c.g, i),
            blend(c.b, SEPIA_BLUE[usize::from(i)]),
            c.a,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{ParamValue, validate};

    #[test]
    fn zero_sepia_preserves_transparent_white() {
        let zero = validate(Sepia.schema(), &[ParamValue::Int(0)]).unwrap();
        let white = Color::rgba(255, 255, 255, 0);
        assert_eq!(Sepia.apply(&zero, white), white);
    }

    #[test]
    fn sepia_tables_match_reference_curves() {
        for (table, gamma) in [(&*SEPIA_RED, 0.8_f32), (&*SEPIA_BLUE, 1.2_f32)] {
            for i in 0..=u8::MAX {
                let normalized = f64::from(f32::from(i) / 255.0);
                let expected = saturating_u8(255.0 * normalized.powf(f64::from(gamma)));
                assert_eq!(table[usize::from(i)], expected, "gamma {gamma}, luma {i}");
            }
        }
    }
}
