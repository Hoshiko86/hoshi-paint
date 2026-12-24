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
    mode: Mode,
}

enum Path {
    Direct,
    Smooth(Option<SmoothedPath>),
}

enum Mode {
    Standard,
    Pencil(Pixel),
    Clone {
        source_layer: usize,
        offset: (i64, i64),
        destination: Option<Point>,
    },
}

impl BrushTool {
    /// Captures the stroke style and smoothing option without starting document edits.
    pub(crate) fn new(style: StrokeStyle, smoothing: bool) -> Self {
        Self {
            style,
            mode: Mode::Standard,
            path: if smoothing {
                Path::Smooth(None)
            } else {
                Path::Direct
            },
        }
    }

    /// Samples a layer at a fixed offset along the same brush path.
    pub(crate) fn with_clone_source(mut self, source_layer: usize, offset: (i64, i64)) -> Self {
        self.mode = Mode::Clone {
            source_layer,
            offset,
            destination: None,
        };
        self
    }

    /// Latest document-space pointer sample for a clone stroke, before smoothing.
    pub(crate) fn clone_destination(&self) -> Option<Point> {
        match self.mode {
            Mode::Clone { destination, .. } => destination,
            _ => None,
        }
    }

    /// Captures the first pixel and a hard, solid tip independent of brush settings.
    pub(crate) fn pencil(color: Color, start: Point) -> Result<Self, Error> {
        Ok(Self {
            style: StrokeStyle {
                tip: BrushTip::new(1., false)?,
                blend: StrokeBlend::Paint(color),
            },
            path: Path::Direct,
            mode: Mode::Pencil(Pixel::at(start)),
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
        match self.mode {
            Mode::Pencil(pixel) => cx
                .document
                .begin_pencil_stroke(self.style, pixel.center())?,
            Mode::Standard => {
                cx.document
                    .begin_stroke_with_pressure(self.style, sample.point, sample.pressure)?
            }
            Mode::Clone {
                source_layer,
                offset,
                ref mut destination,
            } => {
                cx.document.begin_clone_stroke(
                    self.style,
                    sample.point,
                    sample.pressure,
                    source_layer,
                    offset,
                )?;
                *destination = Some(sample.point);
            }
        }
        if let Path::Smooth(path) = &mut self.path {
            *path = Some(SmoothedPath::Start(sample));
        }
        Ok(())
    }

    fn pointer_move(
        &mut self,
        cx: &mut ToolCx<'_>,
        p: PointerInput,
    ) -> Result<(), ControllerError> {
        let sample = Sample::from_input(cx, p);
        if let Mode::Pencil(last) = &mut self.mode {
            last.extend(cx.document, Pixel::at(sample.point))?;
            return Ok(());
        }
        match &mut self.path {
            Path::Smooth(Some(path)) => *path = path.extend(cx.document, sample)?,
            Path::Direct | Path::Smooth(None) => sample.paint(cx.document)?,
        }
        if let Mode::Clone { destination, .. } = &mut self.mode {
            *destination = Some(sample.point);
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
            assert_eq!(points.len(), 1);
            assert_eq!(points.last(), Some(&endpoint));
            assert!(
                points
                    .iter()
                    .all(|p| p.point.x.is_finite() && p.point.y.is_finite())
            );
        }
    }

    fn pressured(x: f64, y: f64, pressure: f32) -> Sample {
        Sample {
            point: Point::new(x, y),
            pressure: Pressure::new(pressure).unwrap(),
        }
    }

    #[test]
    fn straight_segments_sample_linear_fractions_and_copy_the_endpoint() {
        for (length, steps) in [(1., 1_u8), (3., 2), (6., 3), (16., 8), (100., 8)] {
            let start = sample(0., 0.);
            let end = pressured(length, -0., 0.3);
            let points: Vec<_> =
                smooth_segment([sample(-length, 0.), start, end, sample(2. * length, 0.)])
                    .collect();
            assert_eq!(points.len(), usize::from(steps));
            for (i, point) in (1..=steps).zip(&points) {
                assert_ne!(point.point, start.point);
                let fraction = f64::from(i) / f64::from(steps);
                assert!((point.point.x - fraction * length).abs() < 1e-9);
                assert!(point.point.y.abs() < 1e-9);
            }
            let last = points.last().unwrap();
            assert_eq!(last.point.x.to_bits(), end.point.x.to_bits());
            assert_eq!(last.point.y.to_bits(), end.point.y.to_bits());
            assert_eq!(last.pressure.get().to_bits(), end.pressure.get().to_bits());
        }
    }

    #[test]
    fn asymmetric_curve_uses_sqrt_distance_knots_for_position_and_pressure() {
        let window = [
            pressured(0., 0., 0.),
            pressured(4., 0., 0.),
            sample(8., 4.),
            pressured(8., 8., 0.),
        ];
        let points: Vec<_> = smooth_segment(window).collect();
        assert_eq!(points.len(), 3);
        // Divide the knot gaps (2, sqrt(sqrt(32)), 2) by 2 to get (1, r, 1).
        // Expanding the final two Barry–Goldman levels gives weights
        // a, 1-a-c, c for the three first-level lines at fraction f.
        let r = 2_f64.sqrt().sqrt();
        for (point, f) in points.iter().zip([1. / 3., 2. / 3.]) {
            let g = 1. - f;
            let a = r * g * g / (1. + r);
            let c = r * f * f / (1. + r);
            let b = 1. - a - c;
            let x = a * (4. + 4. * r * f) + b * (4. + 4. * f) + c * 8.;
            let y = b * 4. * f + c * (4. - 4. * r * g);
            let pressure = b * f + c * (1. + r * g);
            assert!((point.point.x - x).abs() < 1e-9);
            assert!((point.point.y - y).abs() < 1e-9);
            assert_eq!(point.pressure.get(), convert::unit_f32(pressure));
        }
    }

    #[test]
    fn pressure_clamps_at_both_limits() {
        // With uniform knots the midpoint weights are (-1, 9, 9, -1)/16,
        // giving 9/8 and -1/8 for the first two cases. The last two
        // also overshoot but would differ if pressure reverted to start.
        for (outer, start, inner) in [(0., 1., 1.), (1., 0., 0.), (0., 0.9, 1.), (1., 0.1, 0.)] {
            let midpoint = smooth_segment([
                pressured(0., 0., outer),
                pressured(4., 0., start),
                pressured(8., 0., inner),
                pressured(12., 0., outer),
            ])
            .next()
            .unwrap();
            assert_eq!(midpoint.pressure.get(), inner);
        }
    }

    #[test]
    fn overflowing_extrapolation_falls_back_to_linear_position_and_pressure() {
        // A constant MAX coordinate overflows when extrapolated by 1.5.
        // The other coordinate bends and the spline pressure would be 9/16.
        for swap in [false, true] {
            let point = |v, p| {
                if swap {
                    pressured(v, f64::MAX, p)
                } else {
                    pressured(f64::MAX, v, p)
                }
            };
            let midpoint =
                smooth_segment([point(4., 0.), point(0., 0.), point(4., 1.), point(8., 0.)])
                    .next()
                    .unwrap();
            assert_eq!(midpoint, point(2., 0.5));
        }
    }

    #[test]
    fn path_paints_first_segment_then_waits_for_lookahead_and_slides() {
        let [a, b, c, d] = [
            sample(2.5, 14.5),
            sample(2.5, 2.5),
            sample(14.5, 2.5),
            sample(14.5, 14.5),
        ];
        let mut document = Document::new(18, 18).unwrap();
        let mut expected = Document::new(18, 18).unwrap();
        for doc in [&mut document, &mut expected] {
            doc.begin_stroke(brush().style, a.point).unwrap();
        }
        let path = SmoothedPath::Start(a).extend(&mut document, b).unwrap();
        b.paint(&mut expected).unwrap();
        assert_eq!(document.composite(true), expected.composite(true));
        let path = path.extend(&mut document, c).unwrap();
        assert_eq!(document.composite(true), expected.composite(true));
        let path = path.extend(&mut document, d).unwrap();
        for point in smooth_segment([a, b, c, d]) {
            point.paint(&mut expected).unwrap();
        }
        assert_eq!(document.composite(true), expected.composite(true));
        assert!(matches!(path, SmoothedPath::Window(points) if points == [b, c, d]));
    }

    #[test]
    fn path_rejects_nonfinite_lookahead_even_while_waiting() {
        let mut document = Document::new(16, 16).unwrap();
        let path = SmoothedPath::FirstSegment(sample(1., 1.), sample(4., 4.));
        for bad in [sample(f64::NAN, 5.), sample(5., f64::INFINITY)] {
            assert!(matches!(
                path.extend(&mut document, bad),
                Err(Error::InvalidStroke)
            ));
        }
    }

    #[test]
    fn path_cancels_only_after_partial_emission() {
        // Exhaust the process-wide budget in a separate test process.
        const CHILD: &str = "HOSHI_BRUSH_BUDGET_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tools::brush::tests::path_cancels_only_after_partial_emission",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "{stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        // A 3 px brush first touches the canvas at x = -1. The two
        // samples advance by 2 px each, so only the second case gets past one.
        for (x, stays_active) in [(-2., true), (-4., false)] {
            let mut document = Document::new(16, 16).unwrap();
            let start = sample(x, 4.5);
            document.begin_stroke(brush().style, start.point).unwrap();
            let path = SmoothedPath::Window([sample(x - 4., 4.5), start, sample(x + 4., 4.5)]);
            let _reservation = hoshi_core::MemoryReservation::new(
                hoshi_core::memory_budget() - hoshi_core::memory_usage(),
            )
            .unwrap();
            assert!(matches!(
                path.extend(&mut document, sample(x + 8., 4.5)),
                Err(Error::MemoryLimit)
            ));
            assert_eq!(document.has_active_stroke(), stays_active);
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
