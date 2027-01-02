//! Layer blend functions in straight RGBA8, evaluated in FP32 (ADR 0004).

use crate::Color;
use crate::convert::saturating_u8;

/// Paint.NET's layer blend modes. The file-format codes are append-only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BlendMode {
    #[default]
    Normal = 0,
    Multiply,
    Additive,
    ColorBurn,
    ColorDodge,
    Reflect,
    Glow,
    Overlay,
    Difference,
    Negation,
    Lighten,
    Darken,
    Screen,
    Xor,
}

impl BlendMode {
    /// All supported modes, in file-format code order.
    pub const ALL: [Self; 14] = [
        Self::Normal,
        Self::Multiply,
        Self::Additive,
        Self::ColorBurn,
        Self::ColorDodge,
        Self::Reflect,
        Self::Glow,
        Self::Overlay,
        Self::Difference,
        Self::Negation,
        Self::Lighten,
        Self::Darken,
        Self::Screen,
        Self::Xor,
    ];

    /// Returns the stable file-format code.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Decodes a known file-format code.
    pub const fn from_code(code: u8) -> Option<Self> {
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }

    fn channel(self, b: f32, s: f32, backdrop: u8, source: u8) -> f32 {
        match self {
            Self::Normal => s,
            Self::Multiply => b * s,
            Self::Additive => (b + s).min(1.0),
            Self::ColorBurn if source == 0 => 0.0,
            Self::ColorBurn => (1.0 - (1.0 - b) / s).max(0.0),
            Self::ColorDodge | Self::Reflect if source == 255 => 1.0,
            Self::ColorDodge => (b / (1.0 - s)).min(1.0),
            Self::Reflect => (b * b / (1.0 - s)).min(1.0),
            Self::Glow if backdrop == 255 => 1.0,
            Self::Glow => (s * s / (1.0 - b)).min(1.0),
            Self::Overlay if b < 0.5 => 2.0 * b * s,
            Self::Overlay => 1.0 - 2.0 * (1.0 - b) * (1.0 - s),
            Self::Difference => (b - s).abs(),
            Self::Negation => 1.0 - (1.0 - b - s).abs(),
            Self::Lighten => b.max(s),
            Self::Darken => b.min(s),
            Self::Screen => 1.0 - (1.0 - b) * (1.0 - s),
            Self::Xor => unit(backdrop ^ source),
        }
    }
}

/// Blends the source over the backdrop with extra layer opacity (0–255).
#[must_use]
pub fn blend_pixel(mode: BlendMode, backdrop: Color, source: Color, opacity: u8) -> Color {
    let ab = unit(backdrop.a);
    let source_alpha = unit(source.a) * unit(opacity);
    let backdrop_only = ab * (1.0 - source_alpha);
    let output_alpha = source_alpha + backdrop_only;
    if output_alpha == 0.0 {
        return Color::TRANSPARENT;
    }

    let source_only = source_alpha * (1.0 - ab);
    let overlap = source_alpha * ab;
    let channel = |backdrop: u8, source: u8| {
        let b = unit(backdrop);
        let s = unit(source);
        let blended = mode.channel(b, s, backdrop, source);
        quantize((source_only * s + backdrop_only * b + overlap * blended) / output_alpha)
    };
    Color::rgba(
        channel(backdrop.r, source.r),
        channel(backdrop.g, source.g),
        channel(backdrop.b, source.b),
        quantize(output_alpha),
    )
}

/// Converts a byte to the unit interval.
pub(crate) fn unit(value: u8) -> f32 {
    f32::from(value) / 255.0
}

/// Rounds a normalized value half up and clamps it to a byte.
pub(crate) fn quantize(value: f32) -> u8 {
    saturating_u8(f64::from((value * 255.0 + 0.5).floor().clamp(0.0, 255.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn gray(value: u8) -> Color {
        Color::rgba(value, value, value, 255)
    }

    #[test]
    fn codes_round_trip_in_file_format_order() {
        assert_eq!(BlendMode::default(), BlendMode::Normal);
        for (code, mode) in (0..).zip(BlendMode::ALL) {
            assert_eq!(mode.code(), code);
            assert_eq!(BlendMode::from_code(code), Some(mode));
        }
        for code in 14..=255 {
            assert_eq!(BlendMode::from_code(code), None);
        }
    }

    #[test]
    fn opaque_black_and_white_corners_are_defined_for_every_mode() {
        let expected = [
            [0, 255, 0, 255], // Normal
            [0, 0, 0, 255],   // Multiply
            [0, 255, 255, 255],
            [0, 0, 0, 255],     // Color burn
            [0, 255, 255, 255], // Color dodge
            [0, 255, 255, 255], // Reflect
            [0, 255, 255, 255], // Glow
            [0, 0, 255, 255],   // Overlay
            [0, 255, 255, 0],   // Difference
            [0, 255, 255, 0],   // Negation
            [0, 255, 255, 255], // Lighten
            [0, 0, 0, 255],     // Darken
            [0, 255, 255, 255], // Screen
            [0, 255, 255, 0],   // Xor
        ];
        let corners = [(0, 0), (0, 255), (255, 0), (255, 255)];
        for (mode, expected) in BlendMode::ALL.into_iter().zip(expected) {
            for ((backdrop, source), expected) in corners.into_iter().zip(expected) {
                assert!(
                    mode.channel(unit(backdrop), unit(source), backdrop, source)
                        .is_finite()
                );
                assert_eq!(
                    blend_pixel(mode, gray(backdrop), gray(source), 255),
                    gray(expected),
                    "{mode:?}({backdrop}, {source})"
                );
            }
        }
    }

    #[test]
    fn opaque_sources_follow_blend_mode_properties() {
        let backdrop = Color::rgba(12, 83, 194, 255);
        let source = Color::rgba(212, 38, 61, 255);
        assert_eq!(
            blend_pixel(BlendMode::Multiply, backdrop, gray(255), 255),
            backdrop
        );
        assert_eq!(
            blend_pixel(BlendMode::Screen, backdrop, gray(0), 255),
            backdrop
        );
        assert_eq!(
            blend_pixel(BlendMode::Normal, backdrop, source, 255),
            source
        );
        assert_eq!(
            blend_pixel(BlendMode::Glow, backdrop, source, 255),
            blend_pixel(BlendMode::Reflect, source, backdrop, 255),
        );
    }

    #[test]
    fn transparent_inputs_contribute_no_color() {
        let backdrop = Color::rgba(76, 54, 13, 118);
        let transparent = Color::rgba(120, 80, 250, 0);
        let source = Color::rgba(24, 97, 128, 144);
        for mode in BlendMode::ALL {
            assert_eq!(blend_pixel(mode, backdrop, transparent, 255), backdrop);
            assert_eq!(blend_pixel(mode, backdrop, source, 0), backdrop);
            assert_eq!(blend_pixel(mode, transparent, source, 255), source);
            assert_eq!(
                blend_pixel(mode, transparent, transparent, 255),
                Color::TRANSPARENT
            );
        }
    }
}
