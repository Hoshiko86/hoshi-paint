use crate::Color;
use crate::blend::{quantize, unit};

/// Premultiplied Normal composite in the unit interval, initially transparent.
#[derive(Clone, Copy, Default)]
pub(crate) struct Accumulator {
    r: f32,
    g: f32,
    b: f32,
    alpha: f32,
}

impl Accumulator {
    /// Adds a layer above the accumulated pixels without rounding to bytes.
    pub(crate) fn push(&mut self, source: Color, opacity: u8) {
        let alpha = unit(source.a) * unit(opacity);
        let remaining = 1.0 - alpha;
        self.r = alpha * unit(source.r) + remaining * self.r;
        self.g = alpha * unit(source.g) + remaining * self.g;
        self.b = alpha * unit(source.b) + remaining * self.b;
        self.alpha = alpha + remaining * self.alpha;
    }

    /// Returns straight RGBA8, discarding hidden RGB if alpha rounds to zero.
    pub(crate) fn to_color(self) -> Color {
        let alpha = quantize(self.alpha);
        if alpha == 0 {
            return Color::TRANSPARENT;
        }
        Color::rgba(
            quantize(self.r / self.alpha),
            quantize(self.g / self.alpha),
            quantize(self.b / self.alpha),
            alpha,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_layer_round_trips_every_rgb() {
        for r in 0..=255 {
            for g in 0..=255 {
                for b in 0..=255 {
                    let color = Color::rgba(r, g, b, 255);
                    let mut pixel = Accumulator::default();
                    pixel.push(color, 255);
                    assert_eq!(pixel.to_color(), color);
                }
            }
        }
    }

    #[test]
    fn single_layer_matches_over_on_transparent() {
        for opacity in 0..=255 {
            for a in 0..=255 {
                let source = Color::rgba(a, 255 - a, opacity, a);
                let mut pixel = Accumulator::default();
                pixel.push(source, opacity);
                let expected = source.over(Color::TRANSPARENT, opacity);
                if expected.a == 0 {
                    assert_eq!(pixel.to_color(), Color::TRANSPARENT);
                } else {
                    assert_eq!(pixel.to_color(), expected);
                }
            }
        }
    }

    #[test]
    fn transparent_layers_leave_transparent_black() {
        let mut pixel = Accumulator::default();
        pixel.push(Color::rgba(10, 20, 30, 0), 255);
        pixel.push(Color::rgba(40, 50, 60, 255), 0);
        assert_eq!(pixel.to_color(), Color::TRANSPARENT);
    }

    #[test]
    fn opaque_layer_hides_everything_below() {
        let mut pixel = Accumulator::default();
        pixel.push(Color::rgba(255, 0, 90, 240), 128);
        let top = Color::rgba(1, 200, 0, 255);
        pixel.push(top, 255);
        assert_eq!(pixel.to_color(), top);
    }
}
