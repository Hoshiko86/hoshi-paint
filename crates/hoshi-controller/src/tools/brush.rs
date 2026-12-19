//! Brush, pencil and eraser stroke preview input; commit policy belongs to the controller.
use super::{ControllerError, PointerInput, ToolBehavior, ToolCx};
use hoshi_core::{BrushTip, Color, Document, Error, StrokeBlend, StrokeStyle, geometry::Point};

/// Fixed style and path sampling for one freehand stroke.
pub(crate) struct BrushTool {
    style: StrokeStyle,
    path: Path,
}

enum Path {
    Direct,
    Smooth(Option<SmoothedPath>),
    Pencil(Pixel),
}

impl BrushTool {
    /// Captures the stroke style and smoothing option without starting document edits.
    pub(crate) fn new(style: StrokeStyle, smoothing: bool) -> Self {
        Self {
            style,
            path: if smoothing {
                Path::Smooth(None)
            } else {
                Path::Direct
            },
        }
    }

    /// Captures the first pixel and a hard, solid tip independent of brush settings.
    pub(crate) fn pencil(color: Color, start: Point) -> Result<Self, Error> {
        Ok(Self {
            style: StrokeStyle {
                tip: BrushTip::new(1., false)?,
                blend: StrokeBlend::Paint(color),
            },
            path: Path::Pencil(Pixel::at(start)),
        })
    }

    /// Paints the final straight segment before a smoothed stroke commits.
    pub(crate) fn finish_path(&self, document: &mut Document) -> Result<(), Error> {
        if document.has_active_stroke()
            && let Path::Smooth(Some(SmoothedPath::Window([_, _, last]))) = self.path
        {
            document.extend_stroke(last)?;
        }
        Ok(())
    }
}

impl ToolBehavior for BrushTool {
    fn pointer_down(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let (x, y) = cx.viewport.to_document(p.x, p.y);
        let point = Point::new(x, y);
        if let Path::Pencil(pixel) = self.path {
            cx.document
                .begin_pencil_stroke(self.style, pixel.center())?;
        } else {
            cx.document.begin_stroke(self.style, point)?;
            if let Path::Smooth(path) = &mut self.path {
                *path = Some(SmoothedPath::Start(point));
            }
        }
        Ok(())
    }

    fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let (x, y) = cx.viewport.to_document(p.x, p.y);
        let point = Point::new(x, y);
        match &mut self.path {
            Path::Pencil(last) => last.extend(cx.document, Pixel::at(point))?,
            Path::Smooth(Some(path)) => *path = path.extend(cx.document, point)?,
            Path::Direct | Path::Smooth(None) => cx.document.extend_stroke(point)?,
        }
        Ok(())
    }

    fn pointer_up(&mut self, _cx: &mut ToolCx<'_>) {}
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Pixel {
    x: i32,
    y: i32,
}

impl Pixel {
    fn at(point: Point) -> Self {
        // Bound off-canvas work and keep doubled Bresenham errors in i32 range.
        let limit = 2. * f64::from(hoshi_core::MAX_DIMENSION);
        let pixel = |v: f64| v.floor().clamp(-limit, limit) as i32;
        Self {
            x: pixel(point.x),
            y: pixel(point.y),
        }
    }

    fn center(self) -> Point {
        Point::new(f64::from(self.x) + 0.5, f64::from(self.y) + 0.5)
    }

    // A one-pixel capsule covers just its endpoints for each 8-connected step.
    fn extend(&mut self, document: &mut Document, end: Self) -> Result<(), Error> {
        let mut current = *self;
        let dx = (end.x - current.x).abs();
        let dy = -(end.y - current.y).abs();
        let sx = (end.x - current.x).signum();
        let sy = (end.y - current.y).signum();
        let mut error = dx + dy;
        while current != end {
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                current.x += sx;
            }
            if twice <= dx {
                error += dx;
                current.y += sy;
            }
            if let Err(error) = document.extend_stroke(current.center()) {
                document.cancel_stroke();
                return Err(error);
            }
        }
        *self = end;
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum SmoothedPath {
    Start(Point),
    // The first segment is straight. Later segments wait for a lookahead sample.
    FirstSegment(Point, Point),
    Window([Point; 3]),
}

impl SmoothedPath {
    fn extend(self, document: &mut Document, point: Point) -> Result<Self, Error> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(Error::InvalidStroke);
        }
        match self {
            Self::Start(start) => {
                document.extend_stroke(point)?;
                Ok(Self::FirstSegment(start, point))
            }
            Self::FirstSegment(start, middle) => Ok(Self::Window([start, middle, point])),
            Self::Window([previous, start, end]) => {
                for (index, sample) in smooth_segment([previous, start, end, point]).enumerate() {
                    if let Err(error) = document.extend_stroke(sample) {
                        // Each core segment is atomic; discard a partially emitted curve.
                        if index > 0 {
                            document.cancel_stroke();
                        }
                        return Err(error);
                    }
                }
                Ok(Self::Window([start, end, point]))
            }
        }
    }
}

fn interpolate(a: Point, b: Point, fraction: f64) -> Point {
    Point::new(
        a.x * (1.0 - fraction) + b.x * fraction,
        a.y * (1.0 - fraction) + b.y * fraction,
    )
}

// Emit the segment end exactly and leave its start to the preceding segment.
fn smooth_segment([previous, start, end, next]: [Point; 4]) -> impl Iterator<Item = Point> {
    let length = start.distance(end);
    let [before, span, after] =
        [previous.distance(start), length, end.distance(next)].map(f64::sqrt);
    let steps = if [before, span, after]
        .into_iter()
        .all(|gap| gap.is_finite() && gap > 0.0)
    {
        (length / 2.0).ceil().clamp(1.0, 8.0) as u8
    } else {
        1
    };
    (1..=steps).map(move |step| {
        if step == steps {
            return end;
        }
        let fraction = f64::from(step) / f64::from(steps);
        let t = fraction * span;
        // Barry–Goldman evaluation with knot intervals proportional to √distance.
        let a = interpolate(previous, start, 1.0 + t / before);
        let b = interpolate(start, end, fraction);
        let c = interpolate(end, next, (t - span) / after);
        let left = interpolate(a, b, (before + t) / (before + span));
        let right = interpolate(b, c, t / (span + after));
        let point = interpolate(left, right, fraction);
        if point.x.is_finite() && point.y.is_finite() {
            point
        } else {
            b
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Viewport;
    use hoshi_core::{BrushTip, Color, StrokeBlend};

    fn brush() -> BrushTool {
        BrushTool::new(
            StrokeStyle {
                tip: BrushTip::new(3.0, false).unwrap(),
                blend: StrokeBlend::Paint(Color::rgba(200, 40, 60, 255)),
            },
            false,
        )
    }

    #[test]
    fn smoothed_segments_interpolate_original_samples() {
        let samples = [
            Point::new(0., 0.),
            Point::new(6., 6.),
            Point::new(12., 6.),
            Point::new(18., 0.),
            Point::new(27., 6.),
        ];
        for (window, expected_end) in [
            ([samples[0], samples[1], samples[2], samples[3]], samples[2]),
            ([samples[1], samples[2], samples[3], samples[4]], samples[3]),
        ] {
            assert_eq!(smooth_segment(window).last(), Some(expected_end));
        }
        let curve: Vec<_> =
            smooth_segment([samples[0], samples[1], samples[2], samples[3]]).collect();
        assert_eq!(curve.len(), 3);
        assert!(curve[0].y > 6.);
    }

    #[test]
    fn repeated_samples_produce_finite_curve_points() {
        let a = Point::new(0., 0.);
        let b = Point::new(8., 6.);
        let c = Point::new(12., 0.);
        for (window, endpoint) in [
            ([a, a, b, c], b),
            ([a, b, b, c], b),
            ([a, b, c, c], c),
            ([a, a, a, a], a),
        ] {
            let points: Vec<_> = smooth_segment(window).collect();
            assert_eq!(points.last(), Some(&endpoint));
            assert!(points.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        }
    }

    #[test]
    fn logical_drag_paints_only_the_stroke_preview() {
        let mut document = Document::new(16, 16).unwrap();
        let mut viewport = Viewport {
            zoom: 2.0,
            offset_x: 10.0,
            offset_y: 20.0,
        };
        let mut tool = brush();
        let mut pivot = None;
        let mut cx = ToolCx::for_test(&mut document, &mut viewport, &mut pivot);
        tool.pointer_down(&mut cx, PointerInput { x: 19.0, y: 29.0 })
            .unwrap();
        tool.pointer_move(&mut cx, PointerInput { x: 27.0, y: 29.0 })
            .unwrap();
        let color = Color::rgba(200, 40, 60, 255);
        assert_eq!(cx.document.composite_pixel(4, 4, true), color);
        assert_eq!(cx.document.composite_pixel(8, 4, true), color);
        assert_eq!(cx.document.composite_pixel(4, 4, false), Color::TRANSPARENT);
        assert_eq!(cx.document.composite_pixel(8, 4, false), Color::TRANSPARENT);
        assert_eq!(cx.document.undo_len(), 0);
        tool.pointer_up(&mut cx);
        assert!(cx.document.has_active_stroke());
        assert_eq!(cx.document.undo_len(), 0);
    }

    #[test]
    fn invalid_move_returns_an_error_and_preserves_the_preview() {
        let mut document = Document::new(16, 16).unwrap();
        let mut viewport = Viewport::default();
        let mut tool = brush();
        let mut pivot = None;
        let mut cx = ToolCx::for_test(&mut document, &mut viewport, &mut pivot);
        tool.pointer_down(&mut cx, PointerInput { x: 4.5, y: 4.5 })
            .unwrap();
        let before = cx.document.composite(true);
        for x in [f64::NAN, f64::INFINITY] {
            assert_eq!(
                tool.pointer_move(&mut cx, PointerInput { x, y: 4.5 }),
                Err(ControllerError::Core(Error::InvalidStroke))
            );
            assert_eq!(cx.document.composite(true), before);
        }
        tool.pointer_move(&mut cx, PointerInput { x: 8.5, y: 4.5 })
            .unwrap();
        assert_ne!(cx.document.composite(true), before);
    }
}
