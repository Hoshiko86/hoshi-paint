//! Brush, pencil and eraser stroke preview input; commit policy belongs to the controller.
use super::{ControllerError, PointerInput, ToolBehavior, ToolCx};
use crate::convert;
use hoshi_core::{
    BrushTip, Color, Document, Error, Pressure, StrokeBlend, StrokeStyle, geometry::Point,
};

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
            last.paint(document)?;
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
        let sample = Sample::from_input(cx, p);
        if let Path::Pencil(pixel) = self.path {
            cx.document
                .begin_pencil_stroke(self.style, pixel.center())?;
        } else {
            cx.document
                .begin_stroke_with_pressure(self.style, sample.point, sample.pressure)?;
            if let Path::Smooth(path) = &mut self.path {
                *path = Some(SmoothedPath::Start(sample));
            }
        }
        Ok(())
    }

    fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let sample = Sample::from_input(cx, p);
        match &mut self.path {
            Path::Pencil(last) => last.extend(cx.document, Pixel::at(sample.point))?,
            Path::Smooth(Some(path)) => *path = path.extend(cx.document, sample)?,
            Path::Direct | Path::Smooth(None) => sample.paint(cx.document)?,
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
        let pixel = |v: f64| convert::saturating_i32(v.floor().clamp(-limit, limit));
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    point: Point,
    pressure: Pressure,
}

impl Sample {
    fn from_input(cx: &ToolCx<'_>, input: PointerInput) -> Self {
        let (x, y) = cx.viewport.to_document(input.x, input.y);
        Self {
            point: Point::new(x, y),
            pressure: input.pressure,
        }
    }

    fn paint(self, document: &mut Document) -> Result<(), Error> {
        document.extend_stroke_with_pressure(self.point, self.pressure)
    }
}

#[derive(Clone, Copy)]
enum SmoothedPath {
    Start(Sample),
    // The first segment is straight. Later segments wait for a lookahead sample.
    FirstSegment(Sample, Sample),
    Window([Sample; 3]),
}

impl SmoothedPath {
    fn extend(self, document: &mut Document, next: Sample) -> Result<Self, Error> {
        if !next.point.x.is_finite() || !next.point.y.is_finite() {
            return Err(Error::InvalidStroke);
        }
        match self {
            Self::Start(start) => {
                next.paint(document)?;
                Ok(Self::FirstSegment(start, next))
            }
            Self::FirstSegment(start, middle) => Ok(Self::Window([start, middle, next])),
            Self::Window([previous, start, end]) => {
                for (index, sample) in smooth_segment([previous, start, end, next]).enumerate() {
                    if let Err(error) = sample.paint(document) {
                        // Each core segment is atomic; discard a partially emitted curve.
                        if index > 0 {
                            document.cancel_stroke();
                        }
                        return Err(error);
                    }
                }
                Ok(Self::Window([start, end, next]))
            }
        }
    }
}

// Emit the segment end exactly and leave its start to the preceding segment.
fn smooth_segment([previous, start, end, next]: [Sample; 4]) -> impl Iterator<Item = Sample> {
    let length = start.point.distance(end.point);
    let [before, span, after] = [
        previous.point.distance(start.point),
        length,
        end.point.distance(next.point),
    ]
    .map(f64::sqrt);
    let steps = if [before, span, after]
        .into_iter()
        .all(|gap| gap.is_finite() && gap > 0.0)
    {
        convert::saturating_u8((length / 2.0).ceil().clamp(1.0, 8.0))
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
        let curve = |value: fn(Sample) -> f64| {
            let interpolate = |a: f64, b: f64, f: f64| a * (1.0 - f) + b * f;
            let [p, s, e, n] = [previous, start, end, next].map(value);
            let a = interpolate(p, s, 1.0 + t / before);
            let b = interpolate(s, e, fraction);
            let c = interpolate(e, n, (t - span) / after);
            let left = interpolate(a, b, (before + t) / (before + span));
            let right = interpolate(b, c, t / (span + after));
            (interpolate(left, right, fraction), b)
        };
        let (x, linear_x) = curve(|s| s.point.x);
        let (y, linear_y) = curve(|s| s.point.y);
        let (pressure, linear_pressure) = curve(|s| f64::from(s.pressure.get()));
        let (point, pressure) = if x.is_finite() && y.is_finite() && pressure.is_finite() {
            (Point::new(x, y), pressure)
        } else {
            (Point::new(linear_x, linear_y), linear_pressure)
        };
        // The spline may overshoot even when every input is in range.
        Sample {
            point,
            pressure: Pressure::new(convert::unit_f32(pressure.clamp(0., 1.)))
                .unwrap_or(start.pressure),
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

    fn sample(x: f64, y: f64) -> Sample {
        Sample {
            point: Point::new(x, y),
            pressure: Pressure::FULL,
        }
    }

    #[test]
    fn smoothed_segments_interpolate_original_samples() {
        let samples = [
            sample(0., 0.),
            sample(6., 6.),
            sample(12., 6.),
            sample(18., 0.),
            sample(27., 6.),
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
        assert!(curve[0].point.y > 6.);
    }

    #[test]
    fn repeated_samples_produce_finite_curve_points() {
        let a = sample(0., 0.);
        let b = sample(8., 6.);
        let c = sample(12., 0.);
        for (window, endpoint) in [
            ([a, a, b, c], b),
            ([a, b, b, c], b),
            ([a, b, c, c], c),
            ([a, a, a, a], a),
        ] {
            let points: Vec<_> = smooth_segment(window).collect();
            assert_eq!(points.last(), Some(&endpoint));
            assert!(
                points
                    .iter()
                    .all(|p| p.point.x.is_finite() && p.point.y.is_finite())
            );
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
        tool.pointer_down(
            &mut cx,
            PointerInput {
                x: 19.0,
                y: 29.0,
                pressure: Pressure::FULL,
            },
        )
        .unwrap();
        tool.pointer_move(
            &mut cx,
            PointerInput {
                x: 27.0,
                y: 29.0,
                pressure: Pressure::FULL,
            },
        )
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
        tool.pointer_down(
            &mut cx,
            PointerInput {
                x: 4.5,
                y: 4.5,
                pressure: Pressure::FULL,
            },
        )
        .unwrap();
        let before = cx.document.composite(true);
        for x in [f64::NAN, f64::INFINITY] {
            assert_eq!(
                tool.pointer_move(
                    &mut cx,
                    PointerInput {
                        x,
                        y: 4.5,
                        pressure: Pressure::FULL
                    }
                ),
                Err(ControllerError::Core(Error::InvalidStroke))
            );
            assert_eq!(cx.document.composite(true), before);
        }
        tool.pointer_move(
            &mut cx,
            PointerInput {
                x: 8.5,
                y: 4.5,
                pressure: Pressure::FULL,
            },
        )
        .unwrap();
        assert_ne!(cx.document.composite(true), before);
    }
}
