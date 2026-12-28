use std::f64::consts::FRAC_1_SQRT_2;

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

// Generated from the circle formulas below at 17 significant digits.
// Each literal uses the shortest decimal that preserves the resulting f64.
const PENTAGON: &[Point] = &[
    Point::new(0.5, 0.0),
    Point::new(1.0, 0.38196601125010515),
    Point::new(0.8090169943749475, 1.0),
    Point::new(0.19098300562505258, 1.0),
    Point::new(0.0, 0.38196601125010515),
];
const HEXAGON: &[Point] = &[
    Point::new(0.75, 0.0),
    Point::new(1.0, 0.5),
    Point::new(0.75, 1.0),
    Point::new(0.25, 1.0),
    Point::new(0.0, 0.5),
    Point::new(0.25, 0.0),
];
const HEPTAGON: &[Point] = &[
    Point::new(0.5, 0.0),
    Point::new(0.9009688679024191, 0.19806226419516176),
    Point::new(1.0, 0.6431041321077906),
    Point::new(0.7225209339563144, 1.0),
    Point::new(0.2774790660436856, 1.0),
    Point::new(0.0, 0.6431041321077906),
    Point::new(0.09903113209758087, 0.19806226419516176),
];
const OCTAGON: &[Point] = &[
    Point::new(FRAC_1_SQRT_2, 0.0),
    Point::new(1.0, 0.2928932188134525),
    Point::new(1.0, FRAC_1_SQRT_2),
    Point::new(FRAC_1_SQRT_2, 1.0),
    Point::new(0.2928932188134525, 1.0),
    Point::new(0.0, FRAC_1_SQRT_2),
    Point::new(0.0, 0.2928932188134525),
    Point::new(0.2928932188134525, 0.0),
];
const THREE_POINT_STAR: &[Point] = &[
    Point::new(0.5, 0.0),
    Point::new(0.675, 0.55),
    Point::new(1.0, 1.0),
    Point::new(0.5, 0.9),
    Point::new(0.0, 1.0),
    Point::new(0.325, 0.55),
];
const FOUR_POINT_STAR: &[Point] = &[
    Point::new(0.5, 0.0),
    Point::new(0.6414213562373094, 0.3585786437626905),
    Point::new(1.0, 0.5),
    Point::new(0.6414213562373094, 0.6414213562373094),
    Point::new(0.5, 1.0),
    Point::new(0.3585786437626905, 0.6414213562373094),
    Point::new(0.0, 0.5),
    Point::new(0.3585786437626905, 0.3585786437626905),
];
const FIVE_POINT_STAR: &[Point] = &[
    Point::new(0.5, 0.0),
    Point::new(0.6180444918512299, 0.38195081101905815),
    Point::new(1.0, 0.38196601125010515),
    Point::new(0.691, 0.6180397947215179),
    Point::new(0.8090169943749475, 1.0),
    Point::new(0.5, 0.7639508110190582),
    Point::new(0.19098300562505258, 1.0),
    Point::new(0.309, 0.6180397947215179),
    Point::new(0.0, 0.38196601125010515),
    Point::new(0.3819555081487701, 0.38195081101905815),
];
const SIX_POINT_STAR: &[Point] = &[
    Point::new(0.5, 0.0),
    Point::new(0.666565552661207, 0.25015167100818947),
    Point::new(1.0, 0.25),
    Point::new(0.8331311053224141, 0.5),
    Point::new(1.0, 0.75),
    Point::new(0.666565552661207, 0.7498483289918105),
    Point::new(0.5, 1.0),
    Point::new(0.33343444733879296, 0.7498483289918105),
    Point::new(0.0, 0.75),
    Point::new(0.16686889467758592, 0.5),
    Point::new(0.0, 0.25),
    Point::new(0.33343444733879296, 0.25015167100818947),
];

const ARROW: &[Point] = &[
    Point::new(0.0, 0.25),
    Point::new(0.6, 0.25),
    Point::new(0.6, 0.0),
    Point::new(1.0, 0.5),
    Point::new(0.6, 1.0),
    Point::new(0.6, 0.75),
    Point::new(0.0, 0.75),
];
const NOTCHED_ARROW: &[Point] = &[
    Point::new(0.0, 0.25),
    Point::new(0.6, 0.25),
    Point::new(0.6, 0.0),
    Point::new(1.0, 0.5),
    Point::new(0.6, 1.0),
    Point::new(0.6, 0.75),
    Point::new(0.0, 0.75),
    Point::new(0.15, 0.5),
];
const PENTAGON_ARROW: &[Point] = &[
    Point::new(0.0, 0.0),
    Point::new(0.75, 0.0),
    Point::new(1.0, 0.5),
    Point::new(0.75, 1.0),
    Point::new(0.0, 1.0),
];
const CHEVRON_ARROW: &[Point] = &[
    Point::new(0.0, 0.0),
    Point::new(0.75, 0.0),
    Point::new(1.0, 0.5),
    Point::new(0.75, 1.0),
    Point::new(0.0, 1.0),
    Point::new(0.25, 0.5),
];

/// Clockwise vertices in the unit box, starting at the dash origin.
pub(crate) fn unit_outline(kind: ShapeKind) -> Option<&'static [Point]> {
    match kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRectangle | ShapeKind::Ellipse => None,
        ShapeKind::Diamond => Some(DIAMOND),
        ShapeKind::Trapezoid => Some(TRAPEZOID),
        ShapeKind::Parallelogram => Some(PARALLELOGRAM),
        ShapeKind::Triangle => Some(TRIANGLE),
        ShapeKind::RightTriangle => Some(RIGHT_TRIANGLE),
        ShapeKind::Pentagon => Some(PENTAGON),
        ShapeKind::Hexagon => Some(HEXAGON),
        ShapeKind::Heptagon => Some(HEPTAGON),
        ShapeKind::Octagon => Some(OCTAGON),
        ShapeKind::ThreePointStar => Some(THREE_POINT_STAR),
        ShapeKind::FourPointStar => Some(FOUR_POINT_STAR),
        ShapeKind::FivePointStar => Some(FIVE_POINT_STAR),
        ShapeKind::SixPointStar => Some(SIX_POINT_STAR),
        ShapeKind::Arrow => Some(ARROW),
        ShapeKind::NotchedArrow => Some(NOTCHED_ARROW),
        ShapeKind::PentagonArrow => Some(PENTAGON_ARROW),
        ShapeKind::ChevronArrow => Some(CHEVRON_ARROW),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(points: &[Point], axis: fn(&Point) -> f64) -> (f64, f64) {
        let values = points.iter().map(axis);
        (
            values.clone().reduce(f64::min).unwrap(),
            values.reduce(f64::max).unwrap(),
        )
    }

    #[test]
    fn polygons_and_stars_match_stretched_circle_vertices() {
        for (kind, n, inner) in [
            (ShapeKind::Pentagon, 5, None),
            (ShapeKind::Hexagon, 6, None),
            (ShapeKind::Heptagon, 7, None),
            (ShapeKind::Octagon, 8, None),
            (ShapeKind::ThreePointStar, 3, Some(0.35)),
            (ShapeKind::FourPointStar, 4, Some(0.40)),
            (ShapeKind::FivePointStar, 5, Some(0.382)),
            (ShapeKind::SixPointStar, 6, Some(0.577)),
        ] {
            let count = if inner.is_some() { 2 * n } else { n };
            let offset = if inner.is_none() && n % 2 == 0 {
                180. / f64::from(n)
            } else {
                0.
            };
            let circle: Vec<_> = (0..count)
                .map(|k| {
                    let angle =
                        (-90. + 360. * f64::from(k) / f64::from(count) + offset).to_radians();
                    let radius = if k % 2 == 0 { 1. } else { inner.unwrap_or(1.) };
                    Point::new(radius * angle.cos(), radius * angle.sin())
                })
                .collect();
            let (left, right) = bounds(&circle, |p| p.x);
            let (top, bottom) = bounds(&circle, |p| p.y);
            let outline = unit_outline(kind).unwrap();
            assert_eq!(outline.len(), circle.len());
            for (actual, p) in outline.iter().zip(circle) {
                let expected =
                    Point::new((p.x - left) / (right - left), (p.y - top) / (bottom - top));
                assert!(
                    actual.distance(expected) < 1e-12,
                    "{kind:?}: {actual:?} vs {expected:?}"
                );
            }
        }
    }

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
            ShapeKind::Pentagon,
            ShapeKind::Hexagon,
            ShapeKind::Heptagon,
            ShapeKind::Octagon,
            ShapeKind::ThreePointStar,
            ShapeKind::FourPointStar,
            ShapeKind::FivePointStar,
            ShapeKind::SixPointStar,
            ShapeKind::Arrow,
            ShapeKind::NotchedArrow,
            ShapeKind::PentagonArrow,
            ShapeKind::ChevronArrow,
        ] {
            let Some(points) = unit_outline(kind) else {
                assert!(kind.is_convex());
                continue;
            };
            assert_eq!(bounds(points, |p| p.x), (0., 1.), "{kind:?}");
            assert_eq!(bounds(points, |p| p.y), (0., 1.), "{kind:?}");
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
