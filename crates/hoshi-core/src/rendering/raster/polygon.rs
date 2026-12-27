use crate::{Shape, geometry::Point, shape_outline::unit_outline};

struct Edge {
    start: Point,
    end: Point,
    delta: Point,
    length_squared: f64,
    length: f64,
    offset: f64,
}

/// Scaled local edges with clockwise arc lengths from the first vertex.
pub(super) struct Polygon(Vec<Edge>);

/// Winding and nearest boundary measurements for one local sample.
pub(super) struct Hit {
    pub(super) inside: bool,
    pub(super) distance_squared: f64,
    pub(super) phase: f64,
}

impl Hit {
    /// Keep samples on the inner outline edge painted despite projection roundoff.
    pub(super) fn beyond_outline(&self, width: f64) -> bool {
        const SQUARED_DISTANCE_EPSILON: f64 = 1e-9;
        self.distance_squared > width * width + SQUARED_DISTANCE_EPSILON
    }
}

impl Polygon {
    /// Prepare the closed outline once for a polygon preset.
    pub(super) fn new(shape: Shape) -> Option<Self> {
        let vertices = unit_outline(shape.kind)?;
        let scale = |p: &Point| {
            Point::new(
                (p.x - 0.5) * f64::from(shape.width),
                (p.y - 0.5) * f64::from(shape.height),
            )
        };
        let points = vertices.iter().map(scale);
        let mut offset = 0.;
        let mut edges = Vec::with_capacity(vertices.len());
        for (start, end) in points.clone().zip(points.cycle().skip(1)) {
            let delta = Point::new(end.x - start.x, end.y - start.y);
            let length_squared = delta.x * delta.x + delta.y * delta.y;
            let length = length_squared.sqrt();
            edges.push(Edge {
                start,
                end,
                delta,
                length_squared,
                length,
                offset,
            });
            offset += length;
        }
        Some(Self(edges))
    }

    /// Count half-open ray crossings and project onto each finite segment.
    pub(super) fn hit(&self, p: Point) -> Hit {
        let mut winding = 0;
        let mut distance_squared = f64::INFINITY;
        let mut phase = 0.;
        for edge in &self.0 {
            let x = p.x - edge.start.x;
            let y = p.y - edge.start.y;
            let d = edge.delta;
            let cross = d.x * y - d.y * x;
            if edge.start.y <= p.y && p.y < edge.end.y && cross > 0. {
                winding += 1;
            } else if edge.end.y <= p.y && p.y < edge.start.y && cross < 0. {
                winding -= 1;
            }
            let t = ((x * d.x + y * d.y) / edge.length_squared).clamp(0., 1.);
            let dx = x - t * d.x;
            let dy = y - t * d.y;
            let squared = dx * dx + dy * dy;
            if squared < distance_squared {
                distance_squared = squared;
                phase = edge.offset + t * edge.length;
            }
        }
        Hit {
            inside: winding != 0 || distance_squared <= 1e-20,
            distance_squared,
            phase,
        }
    }
}
