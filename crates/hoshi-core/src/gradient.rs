//! Two-color gradients sampled at document pixel centers.

use std::f64::consts::{PI, TAU};

use crate::{Color, convert::saturating_u8, geometry::Point, gradient_noise::BLUE_NOISE};

/// Geometry used to measure progress from the start point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientKind {
    /// Signed projection onto the drag axis.
    Linear,
    /// Distance along either direction of the drag axis.
    LinearReflected,
    /// Manhattan distance in the drag frame.
    Diamond,
    /// Euclidean distance from the start.
    Radial,
    /// Unsigned angle from the drag axis.
    Conical,
    /// One clockwise turn per drag length outward.
    SpiralClockwise,
    /// One anticlockwise turn per drag length outward.
    SpiralAnticlockwise,
}

/// Extension beyond the endpoints for linear, diamond and radial gradients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientRepeat {
    /// Clamp to the nearest endpoint.
    None,
    /// Restart at each integer.
    Wrapped,
    /// Reverse direction at each integer.
    Reflected,
}

/// How the gradient affects the underlying pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientMode {
    /// Composite premultiplied interpolated colors over the pixel.
    Color,
    /// Scale only the pixel's alpha, inverting the second endpoint's alpha.
    Transparency,
}

/// A two-stop gradient in document coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    /// Origin of the drag.
    pub start: Point,
    /// Sets the axis and unit length.
    pub end: Point,
    /// Spatial mapping to the interpolation parameter.
    pub kind: GradientKind,
    /// Ignored for conical and spiral gradients.
    pub repeat: GradientRepeat,
    /// Compositing rule.
    pub mode: GradientMode,
    /// Start and end colors, in that order.
    pub colors: [Color; 2],
}

impl Gradient {
    /// Returns progress in [0, 1] at the pixel center, or None for a zero-length drag.
    pub fn position(&self, x: u32, y: u32) -> Option<f64> {
        let dx = self.end.x - self.start.x;
        let dy = self.end.y - self.start.y;
        let length = dx.hypot(dy);
        if length == 0.0 {
            return None;
        }
        let px = f64::from(x) + 0.5 - self.start.x;
        let py = f64::from(y) + 0.5 - self.start.y;
        let dot = px * dx + py * dy;
        let cross = py * dx - px * dy;
        let squared = dx * dx + dy * dy;
        let t = match self.kind {
            GradientKind::Linear => dot / squared,
            GradientKind::LinearReflected => dot.abs() / squared,
            GradientKind::Diamond => (dot.abs() + cross.abs()) / squared,
            GradientKind::Radial => px.hypot(py) / length,
            GradientKind::Conical
            | GradientKind::SpiralClockwise
            | GradientKind::SpiralAnticlockwise => {
                if px == 0.0 && py == 0.0 {
                    return Some(0.0);
                }
                // Positive angles run clockwise in document coordinates (y down).
                let angle = cross.atan2(dot);
                if self.kind == GradientKind::Conical {
                    return Some(angle.abs() / PI);
                }
                let turns = if self.kind == GradientKind::SpiralClockwise {
                    -angle / TAU
                } else {
                    angle / TAU
                };
                return Some((px.hypot(py) / length + turns).rem_euclid(1.0));
            }
        };
        Some(match self.repeat {
            GradientRepeat::None => t.clamp(0.0, 1.0),
            GradientRepeat::Wrapped => t.rem_euclid(1.0),
            GradientRepeat::Reflected => 1.0 - (1.0 - t.rem_euclid(2.0)).abs(),
        })
    }

    /// Applies coverage in [0, 1] and dithers only the final straight RGBA channels.
    pub fn render_pixel(&self, x: u32, y: u32, under: Color, coverage: f64) -> Color {
        if coverage == 0.0 {
            return under;
        }
        let Some(t) = self.position(x, y) else {
            return under;
        };
        let [start, end] = self.colors;
        let write = |value: f64, k: u32| saturating_u8(value + threshold(x, y, k));
        if self.mode == GradientMode::Transparency {
            let g = (1.0 - t) * f64::from(start.a) + t * f64::from(255 - end.a);
            let alpha = f64::from(under.a) * (1.0 - coverage + coverage * g / 255.0);
            return Color {
                a: write(alpha, 3),
                ..under
            };
        }

        // Each weight includes its alpha, so RGB stays premultiplied until the write.
        let first = (1.0 - t) * coverage * (f64::from(start.a) / 255.0);
        let last = t * coverage * (f64::from(end.a) / 255.0);
        let source = first + last;
        let background = (1.0 - source) * (f64::from(under.a) / 255.0);
        let alpha = source + background;
        if alpha == 0.0 {
            return under;
        }
        let channel = |a, b, c, k| {
            let sum = first * f64::from(a) + last * f64::from(b) + background * f64::from(c);
            write(sum / alpha, k)
        };
        Color::rgba(
            channel(start.r, end.r, under.r, 0),
            channel(start.g, end.g, under.g, 1),
            channel(start.b, end.b, under.b, 2),
            write(alpha * 255.0, 3),
        )
    }
}

/// Blue-noise threshold in [0, 1) for channel `k` at a document pixel
/// (ADR 0023 §3). Each channel reads the table at its own offset.
pub fn threshold(x: u32, y: u32, k: u32) -> f64 {
    let column = (x % 64 + 17 * (k % 4)) % 64;
    let row = (y % 64 + 31 * (k % 4)) % 64;
    let rank = usize::try_from(row * 64 + column)
        .ok()
        .and_then(|index| BLUE_NOISE.get(index))
        .copied()
        .unwrap_or(2048);
    (f64::from(rank) + 0.5) / 4096.0
}
