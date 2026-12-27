//! Pixel coverage and premultiplied sampling, shared by preview and commit.

mod perimeter;
mod polygon;
mod rectangle;

use super::{FillPattern, LineStyle, Shape, ShapeKind, ShapeStyle};
use crate::{
    Color,
    convert::index_f64,
    geometry::{Frame, Point, PreparedTransform},
};
const ARC_STEPS: usize = 128;

fn outline_width(style: ShapeStyle) -> Option<f64> {
    match style {
        ShapeStyle::Fill(_) => None,
        ShapeStyle::Outline { width, .. } | ShapeStyle::Both { width, .. } => Some(width),
    }
}

/// Prepared once per rendering operation, shared by preview and committed pixels.
/// Only ellipse dash strokes need the cumulative arc-length lookup table.
pub(crate) struct RasterShape {
    shape: Shape,
    transform: PreparedTransform,
    polygon: Option<polygon::Polygon>,
    arc_lengths: [f64; ARC_STEPS + 1],
    ellipse_radii: (f64, f64),
}
impl RasterShape {
    pub(crate) fn new(mut shape: Shape) -> Self {
        // Preserve exact polygon coverage for square corners, even after rotation.
        if shape.kind == ShapeKind::RoundedRectangle && shape.corner_radius == 0.0 {
            shape.kind = ShapeKind::Rectangle;
        }
        shape.rendering = shape.rendering.for_style(shape.style);
        let width = outline_width(shape.style).unwrap_or(0.);
        let (rx, ry) = (
            (f64::from(shape.width) - width).max(0.) / 2.,
            (f64::from(shape.height) - width).max(0.) / 2.,
        );
        let mut arc_lengths = [0.; ARC_STEPS + 1];
        if shape.kind == ShapeKind::Ellipse && shape.rendering.line_style != LineStyle::Solid {
            let mut previous = Point::new(0., -ry);
            for (i, length) in arc_lengths.iter_mut().enumerate().skip(1) {
                let angle = index_f64(i) * std::f64::consts::TAU / index_f64(ARC_STEPS);
                let point = Point::new(rx * angle.sin(), -ry * angle.cos());
                *length = previous.distance(point);
                previous = point;
            }
            for i in 1..=ARC_STEPS {
                arc_lengths[i] += arc_lengths[i - 1];
            }
        }
        let ellipse_radii = if rx == 0. || ry == 0. {
            (f64::from(shape.width) / 2., f64::from(shape.height) / 2.)
        } else {
            (rx, ry)
        };
        Self {
            shape,
            polygon: polygon::Polygon::new(shape),
            transform: Frame::from_shape(shape).prepare(),
            arc_lengths,
            ellipse_radii,
        }
    }

    fn contains(&self, p: Point, inset: f64) -> bool {
        self.shape.primitive_contains(
            p.x + f64::from(self.shape.x) + f64::from(self.shape.width) / 2.,
            p.y + f64::from(self.shape.y) + f64::from(self.shape.height) / 2.,
            inset,
        )
    }

    // Conservative distance bounds let flat interiors avoid supersampling.
    // The ellipse expression is a lower bound from the normalized radial norm's
    // Lipschitz constant; it never skips a boundary that can cross this pixel.
    fn near_boundary(&self, p: Point, inset: f64) -> bool {
        let rx = f64::from(self.shape.width) / 2. - inset;
        let ry = f64::from(self.shape.height) / 2. - inset;
        if rx <= 0. || ry <= 0. {
            return false;
        }
        let distance = match self.shape.kind {
            ShapeKind::Rectangle => (p.x.abs() - rx).abs().min((p.y.abs() - ry).abs()),
            ShapeKind::RoundedRectangle => {
                let radius = self.shape.inset_radius(inset);
                let dx = p.x.abs() - (rx - radius);
                let dy = p.y.abs() - (ry - radius);
                // In the corner region measure to the arc, elsewhere to the nearest side.
                if dx > 0. && dy > 0. {
                    (dx.hypot(dy) - radius).abs()
                } else {
                    (dx.max(dy) - radius).abs()
                }
            }
            ShapeKind::Ellipse => ((p.x / rx).hypot(p.y / ry) - 1.).abs() * rx.min(ry),
            _ => return true,
        };
        distance <= std::f64::consts::FRAC_1_SQRT_2 + 1e-9
    }

    fn outline_width(&self) -> Option<f64> {
        outline_width(self.shape.style)
    }

    fn fill_at(&self, p: Point, color: Color) -> Color {
        let x = p.x + f64::from(self.shape.width) / 2.;
        let y = p.y + f64::from(self.shape.height) / 2.;
        if self.shape.rendering.fill_pattern.foreground(x, y) {
            color
        } else {
            self.shape.rendering.pattern_color
        }
    }
    fn sample(&self, p: Point) -> Option<Color> {
        if let Some(polygon) = &self.polygon {
            return self.polygon_sample(p, polygon.hit(p));
        }
        if !self.contains(p, 0.) {
            return None;
        }
        self.paint(
            p,
            |width| self.contains(p, width),
            |width| self.perimeter_distance(p, width),
        )
    }

    fn polygon_sample(&self, p: Point, hit: polygon::Hit) -> Option<Color> {
        if !hit.inside {
            return None;
        }
        self.paint(
            p,
            |width| hit.distance_squared > width * width,
            |_| hit.phase,
        )
    }

    fn paint(
        &self,
        p: Point,
        interior: impl Fn(f64) -> bool,
        phase: impl Fn(f64) -> f64,
    ) -> Option<Color> {
        let stroke = |width| {
            self.shape.rendering.line_style == LineStyle::Solid
                || self.shape.rendering.line_style.painted(phase(width), width)
        };
        match self.shape.style {
            ShapeStyle::Fill(color) => Some(self.fill_at(p, color)),
            ShapeStyle::Outline { color, width } => {
                (!interior(width) && stroke(width)).then_some(color)
            }
            // The fill stops at the band's inner edge; a dash gap in the band
            // stays transparent, as in Outline mode (Paint.NET parity, #73).
            ShapeStyle::Both {
                fill,
                outline,
                width,
            } => {
                if interior(width) {
                    Some(self.fill_at(p, fill))
                } else {
                    stroke(width).then_some(outline)
                }
            }
        }
    }

    pub(crate) fn color_at(&self, x: u32, y: u32) -> Option<Color> {
        let point = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
        let local = self.transform.to_local(point);
        if !self.shape.rendering.antialias {
            return self.sample(local);
        }
        if let Some(polygon) = &self.polygon {
            let hit = polygon.hit(local);
            let margin = 1. + self.outline_width().unwrap_or(0.);
            if hit.distance_squared > margin * margin
                && (!hit.inside || self.shape.rendering.fill_pattern == FillPattern::Solid)
            {
                return self.polygon_sample(local, hit);
            }
            return self.supersample(x, y);
        }
        let outer_edge = self.near_boundary(local, 0.);
        let inner_edge = self
            .outline_width()
            .is_some_and(|w| self.near_boundary(local, w));
        let inside = self.contains(local, 0.);
        if !outer_edge && !inside {
            return None;
        }
        let in_stroke = self
            .outline_width()
            .is_some_and(|w| !self.contains(local, w));
        let texture = if in_stroke {
            self.shape.rendering.line_style != LineStyle::Solid
                || (matches!(self.shape.style, ShapeStyle::Both { .. })
                    && self.shape.rendering.fill_pattern != FillPattern::Solid)
        } else {
            self.shape.rendering.fill_pattern != FillPattern::Solid
        };
        if !outer_edge && !inner_edge && !texture {
            return self.sample(local);
        }

        if self.shape.kind == ShapeKind::Rectangle
            && self.shape.rendering.line_style == LineStyle::Solid
            && self.shape.rendering.fill_pattern == FillPattern::Solid
        {
            return self.rectangle_color_at(x, y);
        }

        self.supersample(x, y)
    }

    fn supersample(&self, x: u32, y: u32) -> Option<Color> {
        // A 4×4 grid, averaged in premultiplied encoded RGBA. Unpremultiplication
        // happens once, avoiding dark fringes around translucent colored edges.
        let mut alpha = 0u32;
        let mut channels = [0u32; 3];
        for sy in 0..4 {
            for sx in 0..4 {
                let sample = Point::new(
                    f64::from(x) + (f64::from(sx) + 0.5) / 4.,
                    f64::from(y) + (f64::from(sy) + 0.5) / 4.,
                );
                if let Some(color) = self.sample(self.transform.to_local(sample)) {
                    let a = u32::from(color.a);
                    alpha += a;
                    for (sum, channel) in channels.iter_mut().zip([color.r, color.g, color.b]) {
                        *sum += u32::from(channel) * a;
                    }
                }
            }
        }
        let a = (alpha + 8) / 16;
        if a == 0 {
            return None;
        }
        let [r, g, b] = channels.map(|sum| u8::try_from((sum + alpha / 2) / alpha).ok());
        Some(Color::rgba(r?, g?, b?, u8::try_from(a).ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn dashed_rectangle(height: u32, radius: f64) -> RasterShape {
        let mut shape = Shape::new(
            ShapeKind::RoundedRectangle,
            0,
            0,
            100,
            height,
            ShapeStyle::Outline {
                color: Color::rgba(0, 0, 0, 255),
                width: 4.,
            },
        );
        shape.corner_radius = radius;
        shape.rendering.line_style = LineStyle::Dash;
        RasterShape::new(shape)
    }

    #[test]
    fn neighboring_corner_pixels_advance_smoothly_across_the_diagonal() {
        let raster = dashed_rectangle(100, 50.);
        let first = raster.perimeter_distance(Point::new(33.5, -33.5), 4.);
        let next = raster.perimeter_distance(Point::new(34.5, -33.5), 4.);
        assert!((first - 48. * std::f64::consts::FRAC_PI_4).abs() < 1e-9);
        // A horizontal pixel projects onto the 45-degree tangent.
        assert!((next - first - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01);
    }
}
