use super::{ARC_STEPS, RasterShape, ShapeKind};
use crate::{
    convert::{index_f64, saturating_usize},
    geometry::Point,
};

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

impl RasterShape {
    pub(super) fn perimeter_distance(&self, p: Point, width: f64) -> f64 {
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
            // Polygon samples already have the phase from the winding pass.
            _ => 0.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::dashed_rectangle;
    use super::Point;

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
