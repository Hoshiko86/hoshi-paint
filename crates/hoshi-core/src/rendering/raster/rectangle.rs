use super::{RasterShape, ShapeStyle};
use crate::{Color, convert::saturating_u8, geometry::Point};

impl RasterShape {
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
    pub(super) fn rectangle_color_at(&self, x: u32, y: u32) -> Option<Color> {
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
}
