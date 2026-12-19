//! Four-nub curves and their document-space pixel coverage.
use crate::convert::{saturating_i64, saturating_i128, signed_f64};
use crate::{Color, LineStyle, RenderOptions, geometry::Point};

const FLATNESS: f64 = 0.1;
const MAX_SEGMENTS: usize = 1024;
const ARROW_LENGTH_PER_WIDTH: f64 = 3.;
const ARROW_LENGTH_OFFSET: f64 = 2.;
const ARROW_HALF_WIDTH_PER_WIDTH: f64 = 1.5;
const ARROW_HALF_WIDTH_OFFSET: f64 = 1.;

/// How the four nubs define the centerline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CurveKind {
    /// A polyline through all four nubs.
    #[default]
    Straight,
    /// A uniform Catmull–Rom spline through all four nubs.
    Spline,
    /// A cubic Bézier with the nubs as control points.
    Bezier,
}

/// Treatment of an endpoint of the stroke.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineCap {
    /// Ends at the endpoint plane.
    #[default]
    Flat,
    /// Adds a half-disc of stroke radius.
    Rounded,
    /// Adds the two side strokes of an arrowhead.
    Arrow,
    /// Adds a filled triangular arrowhead.
    FilledArrow,
}

/// A four-nub stroke in document coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineCurve {
    /// Nubs in start-to-end order.
    pub points: [Point; 4],
    /// Interpolation applied to the nubs.
    pub kind: CurveKind,
    /// Cap at the first nub.
    pub start_cap: LineCap,
    /// Cap at the last nub.
    pub end_cap: LineCap,
    /// Full stroke width in pixels.
    pub width: f64,
    /// Foreground paint.
    pub color: Color,
    /// Antialiasing, dashes, and two-color fill.
    pub rendering: RenderOptions,
}

impl LineCurve {
    /// Places the inner nubs one-third and two-thirds of the way along the line.
    pub fn straight(
        start: Point,
        end: Point,
        kind: CurveKind,
        caps: [LineCap; 2],
        width: f64,
        color: Color,
        rendering: RenderOptions,
    ) -> Self {
        let [start_cap, end_cap] = caps;
        Self {
            points: [
                start,
                lerp(start, end, 1. / 3.),
                lerp(start, end, 2. / 3.),
                end,
            ],
            kind,
            start_cap,
            end_cap,
            width,
            color,
            rendering,
        }
    }

    /// A conservative pixel box as (left, top, width, height), if representable.
    pub fn bounds(&self) -> Option<(i64, i64, u32, u32)> {
        Some(self.prepare()?.bounds())
    }

    /// Samples one document pixel, with zero coverage represented by `None`.
    pub fn color_at(&self, x: i64, y: i64) -> Option<Color> {
        self.prepare()?.color_at(x, y)
    }

    /// Precomputes geometry for repeated pixel samples within the core.
    pub(crate) fn prepare(&self) -> Option<PreparedLine<'_>> {
        if !self.width.is_finite()
            || self.width <= 0.
            || self
                .points
                .iter()
                .any(|p| !p.x.is_finite() || !p.y.is_finite())
        {
            return None;
        }

        let [a, b, c, d] = self.points;
        let linear = [b, c] == inner_nubs(a, d);
        // Use identical projections and tangents for untouched nubs, even
        // when a sample falls exactly on a stroke edge or dash boundary.
        let vertices = if linear { vec![a, d] } else { self.flattened() };
        let radius = self.width / 2.;
        let arrow_length = ARROW_LENGTH_PER_WIDTH * self.width + ARROW_LENGTH_OFFSET;
        let arrow_half_width = ARROW_HALF_WIDTH_PER_WIDTH * self.width + ARROW_HALF_WIDTH_OFFSET;
        let padding = if [self.start_cap, self.end_cap].into_iter().any(is_arrow) {
            arrow_length.hypot(arrow_half_width) + radius
        } else {
            radius
        };
        let bounds = pixel_bounds(&vertices, padding + 1.)?;
        let caps = self.caps(&vertices, linear, arrow_length, arrow_half_width);
        let mut arc = 0.;
        let segments = vertices
            .windows(2)
            .filter_map(|pair| {
                let &[start, end] = pair else { return None };
                let edge = Edge::new(start, end)?;
                let clips = caps.each_ref().map(|cap| {
                    cap.kind != LineCap::Rounded && cap.plane(start) <= 0. && cap.plane(end) <= 0.
                });
                let segment = Segment { edge, arc, clips };
                arc += edge.length;
                Some(segment)
            })
            .collect();
        Some(PreparedLine {
            line: self,
            bounds,
            segments,
            caps,
        })
    }

    fn caps(&self, vertices: &[Point], linear: bool, length: f64, half_width: f64) -> [Cap; 2] {
        let [a, b, c, d] = self.points;
        let (start, end) = match self.kind {
            _ if linear => (Edge::new(d, a), Edge::new(a, d)),
            CurveKind::Straight | CurveKind::Bezier => (
                [b, c, d].into_iter().find_map(|p| Edge::new(p, a)),
                [c, b, a].into_iter().find_map(|p| Edge::new(p, d)),
            ),
            CurveKind::Spline => (
                Edge::new(b, a).or_else(|| vertices.iter().find_map(|&p| Edge::new(p, a))),
                Edge::new(c, d).or_else(|| vertices.iter().rev().find_map(|&p| Edge::new(p, d))),
            ),
        };
        [
            Cap::new(
                self.start_cap,
                a,
                start.map_or(Point::new(-1., 0.), |edge| edge.direction),
                length,
                half_width,
            ),
            Cap::new(
                self.end_cap,
                d,
                end.map_or(Point::new(1., 0.), |edge| edge.direction),
                length,
                half_width,
            ),
        ]
    }

    fn flattened(&self) -> Vec<Point> {
        let [a, b, c, d] = self.points;
        let mut vertices = vec![a];
        match self.kind {
            CurveKind::Straight => vertices.extend([b, c, d]),
            CurveKind::Bezier => flatten(self.points, MAX_SEGMENTS, &mut vertices),
            CurveKind::Spline => {
                // A mirrored phantom point gives an endpoint derivative equal
                // to the chord to its neighbor. Interior derivatives use half
                // the chord between the previous and following nubs.
                let ab = delta(b, a);
                let bc_tangent = scale(delta(c, a), 0.5);
                let cd_tangent = scale(delta(d, b), 0.5);
                let cd = delta(d, c);
                for (index, (start, end, outgoing, incoming)) in [
                    (a, b, ab, bc_tangent),
                    (b, c, bc_tangent, cd_tangent),
                    (c, d, cd_tangent, cd),
                ]
                .into_iter()
                .enumerate()
                {
                    let cubic = [
                        start,
                        offset(start, outgoing, 1. / 3.),
                        offset(end, incoming, -1. / 3.),
                        end,
                    ];
                    let budget = MAX_SEGMENTS / 3 + usize::from(index < MAX_SEGMENTS % 3);
                    flatten(cubic, budget, &mut vertices);
                }
            }
        }
        vertices
    }
}

fn delta(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

fn scale(p: Point, amount: f64) -> Point {
    Point::new(p.x * amount, p.y * amount)
}

fn offset(p: Point, v: Point, amount: f64) -> Point {
    p.translated(v.x * amount, v.y * amount)
}

fn inner_nubs(start: Point, end: Point) -> [Point; 2] {
    [lerp(start, end, 1. / 3.), lerp(start, end, 2. / 3.)]
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x * (1. - t) + b.x * t, a.y * (1. - t) + b.y * t)
}

fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}

#[derive(Clone, Copy)]
struct Edge {
    start: Point,
    direction: Point,
    length: f64,
}

impl Edge {
    fn new(start: Point, end: Point) -> Option<Self> {
        let length = start.distance(end);
        if length == 0. || !length.is_finite() {
            return None;
        }
        let difference = delta(end, start);
        let direction = Point::new(difference.x / length, difference.y / length);
        Some(Self {
            start,
            direction,
            length,
        })
    }

    fn project(self, point: Point) -> (f64, f64) {
        let along = dot(delta(point, self.start), self.direction).clamp(0., self.length);
        (
            point.distance(offset(self.start, self.direction, along)),
            along,
        )
    }
}

fn flatten([a, b, c, d]: [Point; 4], budget: usize, vertices: &mut Vec<Point>) {
    let edge = Edge::new(a, d);
    let distance = |p: Point| edge.map_or_else(|| a.distance(p), |e| e.project(p).0);
    // The control hull bounds the curve's distance to the chord, including
    // collinear controls that overshoot or double back past either endpoint.
    if budget == 1 || distance(b).max(distance(c)) <= FLATNESS {
        vertices.push(d);
        return;
    }
    let ab = lerp(a, b, 0.5);
    let bc = lerp(b, c, 0.5);
    let cd = lerp(c, d, 0.5);
    let abc = lerp(ab, bc, 0.5);
    let bcd = lerp(bc, cd, 0.5);
    let midpoint = lerp(abc, bcd, 0.5);
    flatten([a, ab, abc, midpoint], budget / 2, vertices);
    flatten([midpoint, bcd, cd, d], budget - budget / 2, vertices);
}

fn pixel_bounds(vertices: &[Point], padding: f64) -> Option<(i64, i64, u32, u32)> {
    let first = *vertices.first()?;
    let mut min = first;
    let mut max = first;
    for &point in vertices {
        if !point.x.is_finite() || !point.y.is_finite() {
            return None;
        }
        min = Point::new(min.x.min(point.x), min.y.min(point.y));
        max = Point::new(max.x.max(point.x), max.y.max(point.y));
    }
    let axis = |lo: f64, hi: f64| {
        let lo = (lo - padding).floor();
        let hi = (hi + padding).ceil();
        if lo < signed_f64(i64::MIN) || hi > -signed_f64(i64::MIN) {
            return None;
        }
        let length = u32::try_from(saturating_i128(hi) - saturating_i128(lo)).ok()?;
        (length != 0).then_some((saturating_i64(lo), length))
    };
    let (x, w) = axis(min.x, max.x)?;
    let (y, h) = axis(min.y, max.y)?;
    Some((x, y, w, h))
}

struct Segment {
    edge: Edge,
    arc: f64,
    clips: [bool; 2],
}

fn is_arrow(kind: LineCap) -> bool {
    matches!(kind, LineCap::Arrow | LineCap::FilledArrow)
}

struct Cap {
    kind: LineCap,
    origin: Point,
    outward: Point,
    sides: Option<[Edge; 2]>,
    length: f64,
    half_width: f64,
}

impl Cap {
    fn new(kind: LineCap, origin: Point, outward: Point, length: f64, half_width: f64) -> Self {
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

    fn plane(&self, point: Point) -> f64 {
        dot(delta(point, self.origin), self.outward)
    }

    // The maximum signed distance to the triangle's three supporting lines
    // has the correct sign and gives a conservative AA boundary test.
    fn distance(&self, point: Point, radius: f64) -> f64 {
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

/// Geometry shared by all samples of a prepared stroke.
pub(crate) struct PreparedLine<'a> {
    line: &'a LineCurve,
    bounds: (i64, i64, u32, u32),
    segments: Vec<Segment>,
    caps: [Cap; 2],
}

impl PreparedLine<'_> {
    /// Returns the conservative scan rectangle for the prepared stroke.
    pub(crate) fn bounds(&self) -> (i64, i64, u32, u32) {
        self.bounds
    }

    fn stroke(&self, point: Point, radius: f64) -> (f64, f64) {
        let [start, end] = &self.caps;
        if self.segments.is_empty() {
            let radial = point.distance(start.origin) - radius;
            let cap_distance = [start, end]
                .iter()
                .filter(|cap| cap.kind == LineCap::Rounded)
                .map(|cap| radial.max(-cap.plane(point)))
                .fold(f64::INFINITY, f64::min);
            return (cap_distance, 0.);
        }
        let mut boundary = f64::INFINITY;
        let mut nearest = f64::INFINITY;
        let mut arc = 0.;
        for segment in &self.segments {
            let (distance, along) = segment.edge.project(point);
            let mut edge = distance - radius;
            let [clip_start, clip_end] = segment.clips;
            if clip_start {
                edge = edge.max(start.plane(point));
            }
            if clip_end {
                edge = edge.max(end.plane(point));
            }
            boundary = boundary.min(edge);
            if edge <= 0. && distance < nearest {
                nearest = distance;
                arc = segment.arc + along;
            }
        }
        (boundary, arc)
    }

    fn sample(&self, point: Point) -> (bool, f64) {
        let radius = self.line.width / 2.;
        let (stroke, arc) = self.stroke(point, radius);
        let cap = self
            .caps
            .iter()
            .map(|cap| cap.distance(point, radius))
            .fold(f64::INFINITY, f64::min);
        let covered = cap <= 0.
            || (stroke <= 0. && self.line.rendering.line_style.painted(arc, self.line.width));
        (covered, cap.min(stroke))
    }

    /// Samples a pixel using this stroke's cached geometry.
    pub(crate) fn color_at(&self, x: i64, y: i64) -> Option<Color> {
        let (left, top, width, height) = self.bounds;
        if x < left
            || x.abs_diff(left) >= u64::from(width)
            || y < top
            || y.abs_diff(top) >= u64::from(height)
        {
            return None;
        }
        // The fill repeats every eight pixels and all subpixel samples share
        // this pixel's pattern entry. Reducing first also avoids integer overflow.
        let rendering = self.line.rendering;
        let mut color = if rendering
            .fill_pattern
            .foreground(signed_f64(x.rem_euclid(8)), signed_f64(y.rem_euclid(8)))
        {
            self.line.color
        } else {
            rendering.pattern_color
        };
        let origin = Point::new(signed_f64(x), signed_f64(y));
        let (covered, boundary) = self.sample(origin.translated(0.5, 0.5));
        let edge_band = std::f64::consts::FRAC_1_SQRT_2;
        if !rendering.antialias
            || boundary > edge_band
            || (rendering.line_style == LineStyle::Solid && boundary < -edge_band)
        {
            return (covered && color.a > 0).then_some(color);
        }

        // Match the shape rasterizer's 4×4 grid. The paint is constant within
        // the pixel, so premultiplied averaging only changes its alpha.
        let mut hits = 0;
        for sy in 0..4 {
            for sx in 0..4 {
                let p = origin.translated((f64::from(sx) + 0.5) / 4., (f64::from(sy) + 0.5) / 4.);
                hits += u32::from(self.sample(p).0);
            }
        }
        color.a = u8::try_from((u32::from(color.a) * hits + 8) / 16).ok()?;
        (color.a > 0).then_some(color)
    }
}
