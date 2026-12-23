//! Integer formulas from Paint.NET 3.36, the last open-source release.
//! Comparison with Paint.NET 5.2 output is pending.
use super::{Color, EffectId, ParamKind, ParamSpec, Params, PixelOp};
use crate::HistoryLabel;
use crate::convert::channel_u8;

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
