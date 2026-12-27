use crate::{ShapeKind, geometry::Point};

const DIAMOND: &[Point] = &[
    Point::new(0.5, 0.),
    Point::new(1., 0.5),
    Point::new(0.5, 1.),
    Point::new(0., 0.5),
];
const TRAPEZOID: &[Point] = &[
    Point::new(0.25, 0.),
    Point::new(0.75, 0.),
    Point::new(1., 1.),
    Point::new(0., 1.),
];
const PARALLELOGRAM: &[Point] = &[
    Point::new(0.25, 0.),
    Point::new(1., 0.),
    Point::new(0.75, 1.),
    Point::new(0., 1.),
];
const TRIANGLE: &[Point] = &[Point::new(0.5, 0.), Point::new(1., 1.), Point::new(0., 1.)];
const RIGHT_TRIANGLE: &[Point] = &[Point::new(0., 0.), Point::new(1., 1.), Point::new(0., 1.)];

/// Clockwise vertices in the unit box, starting at the dash origin.
pub(crate) fn unit_outline(kind: ShapeKind) -> Option<&'static [Point]> {
    match kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRectangle | ShapeKind::Ellipse => None,
        ShapeKind::Diamond => Some(DIAMOND),
        ShapeKind::Trapezoid => Some(TRAPEZOID),
        ShapeKind::Parallelogram => Some(PARALLELOGRAM),
        ShapeKind::Triangle => Some(TRIANGLE),
        ShapeKind::RightTriangle => Some(RIGHT_TRIANGLE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convexity_matches_outline_turns() {
        for kind in [
            ShapeKind::Rectangle,
            ShapeKind::RoundedRectangle,
            ShapeKind::Ellipse,
            ShapeKind::Diamond,
            ShapeKind::Trapezoid,
            ShapeKind::Parallelogram,
            ShapeKind::Triangle,
            ShapeKind::RightTriangle,
        ] {
            let Some(points) = unit_outline(kind) else {
                assert!(kind.is_convex());
                continue;
            };
            let mut positive = false;
            let mut negative = false;
            for i in 0..points.len() {
                let a = points[i];
                let b = points[(i + 1) % points.len()];
                let c = points[(i + 2) % points.len()];
                let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
                positive |= cross > 0.;
                negative |= cross < 0.;
            }
            assert_eq!(kind.is_convex(), positive != negative, "{kind:?}");
        }
    }
}
