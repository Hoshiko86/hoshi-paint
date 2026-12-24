use super::{Edge, LineCap, Point, delta, dot, offset};

pub(super) fn is_arrow(kind: LineCap) -> bool {
    matches!(kind, LineCap::Arrow | LineCap::FilledArrow)
}

pub(super) struct Cap {
    pub(super) kind: LineCap,
    pub(super) origin: Point,
    outward: Point,
    sides: Option<[Edge; 2]>,
    length: f64,
    half_width: f64,
}

impl Cap {
    pub(super) fn new(
        kind: LineCap,
        origin: Point,
        outward: Point,
        length: f64,
        half_width: f64,
    ) -> Self {
        let mut sides = None;
        if kind == LineCap::Arrow {
            let normal = Point::new(-outward.y, outward.x);
            let tip = offset(origin, outward, length);
            let left = Edge::new(offset(origin, normal, half_width), tip);
            let right = Edge::new(offset(origin, normal, -half_width), tip);
            sides = left.zip(right).map(|(left, right)| [left, right]);
        }
        Self {
            kind,
            origin,
            outward,
            length,
            half_width,
            sides,
        }
    }

    pub(super) fn plane(&self, point: Point) -> f64 {
        dot(delta(point, self.origin), self.outward)
    }

    // The maximum signed distance to the triangle's three supporting lines
    // has the correct sign and gives a conservative AA boundary test.
    pub(super) fn distance(&self, point: Point, radius: f64) -> f64 {
        match self.kind {
            LineCap::FilledArrow => {
                let local = delta(point, self.origin);
                let along = dot(local, self.outward);
                let across = dot(local, Point::new(-self.outward.y, self.outward.x)).abs();
                let side_length = self.length.hypot(self.half_width);
                let side = across * (self.length / side_length)
                    + (along - self.length) * (self.half_width / side_length);
                (-along).max(side)
            }
            LineCap::Arrow => self.sides.map_or(f64::INFINITY, |[left, right]| {
                left.project(point).0.min(right.project(point).0) - radius
            }),
            LineCap::Flat | LineCap::Rounded => f64::INFINITY,
        }
    }
}
