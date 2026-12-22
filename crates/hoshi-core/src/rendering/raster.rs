//! Pixel coverage and premultiplied sampling, shared by preview and commit.
use super::{FillPattern, LineStyle, Shape, ShapeKind, ShapeStyle};
use crate::{
    Color,
    convert::{index_f64, saturating_u8, saturating_usize},
    geometry::{Frame, Point, PreparedTransform},
};
const ARC_STEPS: usize = 128;

fn outline_width(style: ShapeStyle) -> Option<f64> {
    match style {
        ShapeStyle::Fill(_) => None,
        ShapeStyle::Outline { width, .. } | ShapeStyle::Both { width, .. } => Some(width),
    }
}

// Clockwise from the top-left tangent. The arc centers are at (±x, ±y).
fn rounded_perimeter_distance(p: Point, x: f64, y: f64, radius: f64) -> f64 {
    let horizontal = 2. * x;
    let vertical = 2. * y;
    let arc = radius * std::f64::consts::FRAC_PI_2;
    let half = horizontal + vertical + 2. * arc;
    let dx = p.x.abs() - x;
    let dy = p.y.abs() - y;
    if dx > 0. && dy > 0. {
        let from_horizontal = radius * dx.atan2(dy);
        match (p.x > 0., p.y > 0.) {
            (true, false) => horizontal + from_horizontal,
            (true, true) => half - from_horizontal,
            (false, true) => half + horizontal + from_horizontal,
            (false, false) => 2. * half - from_horizontal,
        }
    } else if dy >= dx {
        if p.y <= 0. { x + p.x } else { half + x - p.x }
    } else if p.x >= 0. {
        horizontal + arc + y + p.y
    } else {
        half + horizontal + arc + y - p.y
    }
}

/// Prepared once per rendering operation, shared by preview and committed pixels.
/// Only ellipse dash strokes need the cumulative arc-length lookup table.
pub(crate) struct RasterShape {
    shape: Shape,
    transform: PreparedTransform,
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
            transform: Frame::from_shape(shape).prepare(),
            arc_lengths,
            ellipse_radii,
        }
    }

    fn contains(&self, p: Point, inset: f64) -> bool {
        self.shape.contains(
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
        };
        distance <= std::f64::consts::FRAC_1_SQRT_2 + 1e-9
    }

    fn outline_width(&self) -> Option<f64> {
        outline_width(self.shape.style)
    }

    fn perimeter_distance(&self, p: Point, width: f64) -> f64 {
        match self.shape.kind {
            ShapeKind::Rectangle | ShapeKind::RoundedRectangle => {
                // Project onto the closest centerline edge, running clockwise
                // from the top-left. Width is inset, preserving existing bounds.
                let (rx, ry) = (
                    (f64::from(self.shape.width) - width).max(0.) / 2.,
                    (f64::from(self.shape.height) - width).max(0.) / 2.,
                );
                if self.shape.kind == ShapeKind::RoundedRectangle {
                    let radius = self.shape.inset_radius(width / 2.);
                    if radius > 0. {
                        return rounded_perimeter_distance(p, rx - radius, ry - radius, radius);
                    }
                }
                let x = p.x.clamp(-rx, rx) + rx;
                let y = p.y.clamp(-ry, ry) + ry;
                let edges = [
                    (p.y + ry).abs(),
                    (p.x - rx).abs(),
                    (p.y - ry).abs(),
                    (p.x + rx).abs(),
                ];
                let mut edge = 0;
                for candidate in 1..edges.len() {
                    if edges[candidate].total_cmp(&edges[edge]).is_lt() {
                        edge = candidate;
                    }
                }
                match edge {
                    0 => x,
                    1 => 2. * rx + y,
                    2 => 4. * rx + 2. * ry - x,
                    _ => 4. * rx + 4. * ry - y,
                }
            }
            ShapeKind::Ellipse => {
                let (rx, ry) = self.ellipse_radii;
                let angle = (p.x / rx)
                    .atan2(-p.y / ry)
                    .rem_euclid(std::f64::consts::TAU);
                let position = angle * index_f64(ARC_STEPS) / std::f64::consts::TAU;
                let index = saturating_usize(position.floor()).min(ARC_STEPS - 1);
                self.arc_lengths[index]
                    + (self.arc_lengths[index + 1] - self.arc_lengths[index])
                        * (position - index_f64(index))
            }
        }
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
        if !self.contains(p, 0.) {
            return None;
        }
        let stroke = |width| {
            self.shape.rendering.line_style == LineStyle::Solid
                || self
                    .shape
                    .rendering
                    .line_style
                    .painted(self.perimeter_distance(p, width), width)
        };
        match self.shape.style {
            ShapeStyle::Fill(color) => Some(self.fill_at(p, color)),
            ShapeStyle::Outline { color, width } => {
                (!self.contains(p, width) && stroke(width)).then_some(color)
            }
            // The fill stops at the band's inner edge; a dash gap in the band
            // stays transparent, as in Outline mode (Paint.NET parity, #73).
            ShapeStyle::Both {
                fill,
                outline,
                width,
            } => {
                if self.contains(p, width) {
                    Some(self.fill_at(p, fill))
                } else {
                    stroke(width).then_some(outline)
                }
            }
        }
    }

    // Exact polygon/pixel intersection keeps even sub-sample-width rectangle
    // strokes visible. The clipped polygon has at most eight vertices; fixed
    // stack buffers avoid allocating memory for each boundary pixel.
    fn rectangle_coverage(&self, x: u32, y: u32, inset: f64) -> f64 {
        let rx = f64::from(self.shape.width) / 2. - inset;
        let ry = f64::from(self.shape.height) / 2. - inset;
        if rx <= 0. || ry <= 0. {
            return 0.;
        }
        let mut input = [Point::default(); 12];
        for (point, (dx, dy)) in input
            .iter_mut()
            .zip([(0., 0.), (1., 0.), (1., 1.), (0., 1.)])
        {
            *point = self
                .transform
                .to_local(Point::new(f64::from(x) + dx, f64::from(y) + dy));
        }
        let mut count = 4;
        for (axis, sign, limit) in [(0, 1., rx), (0, -1., rx), (1, 1., ry), (1, -1., ry)] {
            if count == 0 {
                return 0.;
            }
            let coordinate = |p: Point| if axis == 0 { p.x * sign } else { p.y * sign };
            let mut output = [Point::default(); 12];
            let mut length = 0;
            let mut previous = input[count - 1];
            for &current in &input[..count] {
                let from = coordinate(previous);
                let to = coordinate(current);
                if (from <= limit) != (to <= limit) {
                    let t = (limit - from) / (to - from);
                    output[length] = Point::new(
                        previous.x + t * (current.x - previous.x),
                        previous.y + t * (current.y - previous.y),
                    );
                    length += 1;
                }
                if to <= limit {
                    output[length] = current;
                    length += 1;
                }
                previous = current;
            }
            input = output;
            count = length;
        }
        if count < 3 {
            return 0.;
        }
        let mut twice_area = 0.;
        // Translate before the shoelace sum to avoid cancellation in huge
        // document coordinates when a pixel covers only a tiny sliver.
        let origin = input[0];
        for i in 1..count - 1 {
            let a = Point::new(input[i].x - origin.x, input[i].y - origin.y);
            let b = Point::new(input[i + 1].x - origin.x, input[i + 1].y - origin.y);
            twice_area += a.x * b.y - a.y * b.x;
        }
        (twice_area.abs() / 2.).clamp(0., 1.)
    }
    fn rectangle_color_at(&self, x: u32, y: u32) -> Option<Color> {
        let outer = self.rectangle_coverage(x, y, 0.);
        let (first, first_coverage, second, second_coverage) = match self.shape.style {
            ShapeStyle::Fill(color) => (color, outer, Color::TRANSPARENT, 0.),
            ShapeStyle::Outline { color, width } => (
                color,
                (outer - self.rectangle_coverage(x, y, width)).max(0.),
                Color::TRANSPARENT,
                0.,
            ),
            ShapeStyle::Both {
                fill,
                outline,
                width,
            } => {
                let inner = self.rectangle_coverage(x, y, width);
                (fill, inner, outline, (outer - inner).max(0.))
            }
        };
        let weights = [
            f64::from(first.a) * first_coverage,
            f64::from(second.a) * second_coverage,
        ];
        let alpha = weights[0] + weights[1];
        if alpha.round() == 0. {
            return None;
        }
        let channel = |a: u8, b: u8| {
            let weighted = f64::from(a) * weights[0] + f64::from(b) * weights[1];
            saturating_u8((weighted / alpha).round())
        };
        Some(Color::rgba(
            channel(first.r, second.r),
            channel(first.g, second.g),
            channel(first.b, second.b),
            saturating_u8(alpha.round()),
        ))
    }

    pub(crate) fn color_at(&self, x: u32, y: u32) -> Option<Color> {
        let point = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
        let local = self.transform.to_local(point);
        if !self.shape.rendering.antialias {
            return self.sample(local);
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

    fn dashed_rectangle(height: u32, radius: f64) -> RasterShape {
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

    #[test]
    fn dash_distance_accumulates_straights_and_quarter_circles() {
        let raster = dashed_rectangle(60, 12.);
        let arc = 10. * std::f64::consts::FRAC_PI_2;
        let half = 76. + 36. + 2. * arc;
        for (x, y, distance) in [
            (-38., -28., 0.),
            (38., -28., 76.),
            (48., -18., 76. + arc),
            (48., 18., 112. + arc),
            (38., 28., half),
            (-38., 28., half + 76.),
            (-48., 18., half + 76. + arc),
            (-48., -18., half + 112. + arc),
        ] {
            let actual = raster.perimeter_distance(Point::new(x, y), 4.);
            assert!((actual - distance).abs() < 1e-9);
        }
    }
}
