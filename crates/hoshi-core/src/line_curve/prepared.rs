use super::{Cap, LineCap, LineCurve, Segment};
use crate::convert::signed_f64;
use crate::{Color, LineStyle, geometry::Point};

/// Geometry shared by all samples of a prepared stroke.
pub(crate) struct PreparedLine<'a> {
    pub(super) line: &'a LineCurve,
    pub(super) bounds: (i64, i64, u32, u32),
    pub(super) segments: Vec<Segment>,
    pub(super) caps: [Cap; 2],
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
