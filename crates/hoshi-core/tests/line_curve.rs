use hoshi_core::{
    Color, CurveKind, FillPattern, LineCap, LineCurve, LineStyle, RenderOptions, geometry::Point,
};

const INK: Color = Color::rgba(18, 140, 210, 255);
const KINDS: [CurveKind; 3] = [CurveKind::Straight, CurveKind::Spline, CurveKind::Bezier];
const CAPS: [LineCap; 4] = [
    LineCap::Flat,
    LineCap::Rounded,
    LineCap::Arrow,
    LineCap::FilledArrow,
];

fn horizontal(kind: CurveKind, width: f64) -> LineCurve {
    LineCurve::straight(
        Point::new(0., 0.5),
        Point::new(40., 0.5),
        kind,
        [LineCap::Flat; 2],
        width,
        INK,
        RenderOptions {
            antialias: false,
            ..RenderOptions::default()
        },
    )
}

#[test]
fn horizontal_one_pixel_stroke_has_exact_hard_coverage() {
    let line = horizontal(CurveKind::Straight, 1.);
    for y in -2..=2 {
        for x in -2..42 {
            let expected = (y == 0 && (0..40).contains(&x)).then_some(INK);
            assert_eq!(line.color_at(x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
fn antialiasing_softens_only_partial_pixels_and_keeps_the_paint_rgb() {
    let mut line = horizontal(CurveKind::Straight, 5.);
    line.rendering.antialias = true;
    line.color.a = 127;
    for point in &mut line.points {
        point.y = 0.75;
    }
    assert_eq!(line.color_at(10, 0), Some(line.color));
    assert_eq!(line.color_at(10, 2), Some(line.color));
    assert_eq!(
        line.color_at(10, -2),
        Some(Color::rgba(INK.r, INK.g, INK.b, 95))
    );
    assert_eq!(
        line.color_at(10, 3),
        Some(Color::rgba(INK.r, INK.g, INK.b, 32))
    );
    assert_eq!(line.color_at(10, -3), None);
    assert_eq!(line.color_at(10, 4), None);
}

#[test]
fn spline_passes_through_all_four_nubs_and_bezier_passes_through_only_its_ends() {
    let mut line = horizontal(CurveKind::Spline, 0.19);
    line.points = [
        Point::new(0.5, 0.5),
        Point::new(8.5, 20.5),
        Point::new(32.5, 20.5),
        Point::new(40.5, 0.5),
    ];
    for point in line.points {
        assert_eq!(line.color_at(point.x as i64, point.y as i64), Some(INK));
    }
    let overshoot = LineCurve { width: 1.1, ..line };
    assert_eq!(overshoot.color_at(20, 22), Some(INK));
    line.kind = CurveKind::Bezier;
    assert_eq!(line.color_at(20, 15), Some(INK));
    assert_eq!(line.color_at(0, 0), Some(INK));
    assert_eq!(line.color_at(40, 0), Some(INK));
    assert_eq!(line.color_at(8, 20), None);
}

#[test]
fn fresh_diagonal_line_renders_the_same_in_all_three_kinds() {
    for (start, end, width, rendering) in [
        (
            Point::new(-1.25, 4.75),
            Point::new(21.25, 14.25),
            3.7,
            RenderOptions {
                line_style: LineStyle::Dash,
                ..RenderOptions::default()
            },
        ),
        (
            Point::new(0., 0.),
            Point::new(6., 4.5),
            1.,
            RenderOptions {
                antialias: false,
                ..RenderOptions::default()
            },
        ),
    ] {
        let make_line = |kind| {
            LineCurve::straight(
                start,
                end,
                kind,
                [LineCap::Rounded, LineCap::Flat],
                width,
                INK,
                rendering,
            )
        };
        let straight = make_line(CurveKind::Straight);
        for kind in [CurveKind::Spline, CurveKind::Bezier] {
            let line = make_line(kind);
            for y in 0..20 {
                for x in -4..25 {
                    assert_eq!(
                        line.color_at(x, y),
                        straight.color_at(x, y),
                        "{kind:?} at ({x}, {y})"
                    );
                }
            }
        }
    }
}

#[test]
fn dash_phase_is_continuous_across_the_inner_nubs() {
    let mut line = horizontal(CurveKind::Straight, 2.);
    line.rendering.line_style = LineStyle::Dash;
    for x in 0..40 {
        assert_eq!(line.color_at(x, 0), (x % 8 < 6).then_some(INK), "{x}");
    }
}

#[test]
fn patterned_stroke_uses_document_space_and_both_paints() {
    let mut line = horizontal(CurveKind::Spline, 4.);
    let background = Color::rgba(210, 77, 19, 91);
    line.rendering = RenderOptions {
        fill_pattern: FillPattern::Checkerboard,
        pattern_color: background,
        ..RenderOptions::default()
    };
    assert_eq!(line.color_at(0, 0), Some(INK));
    assert_eq!(line.color_at(4, 0), Some(background));
    assert_eq!(line.color_at(8, 0), Some(INK));
    assert_eq!(line.color_at(0, -1), Some(background));
}

#[test]
fn flat_and_round_caps_have_the_expected_extent_even_on_short_lines() {
    let mut line = horizontal(CurveKind::Straight, 6.);
    for cap in [LineCap::Flat, LineCap::Rounded] {
        line.start_cap = cap;
        line.end_cap = cap;
        let extent = if cap == LineCap::Rounded { 3 } else { 0 };
        for x in -5..45 {
            let expected = ((-extent..40 + extent).contains(&x)).then_some(INK);
            assert_eq!(line.color_at(x, 0), expected, "{cap:?} at {x}");
        }
    }
    let short = LineCurve::straight(
        Point::new(0., 0.5),
        Point::new(1., 0.5),
        CurveKind::Straight,
        [LineCap::Flat; 2],
        6.,
        INK,
        line.rendering,
    );
    assert_eq!(short.color_at(-1, 0), None);
    assert_eq!(short.color_at(0, 0), Some(INK));
    assert_eq!(short.color_at(1, 0), None);
}

#[test]
fn filled_arrow_paints_its_centroid_and_open_arrow_paints_its_sides() {
    let mut line = horizontal(CurveKind::Straight, 10.);
    line.start_cap = LineCap::FilledArrow;
    line.end_cap = LineCap::FilledArrow;
    assert_eq!(line.color_at(50, 0), Some(INK));
    assert_eq!(line.color_at(-11, 0), Some(INK));
    line.end_cap = LineCap::Arrow;
    assert_eq!(line.color_at(50, 0), None);
    assert_eq!(line.color_at(50, 11), Some(INK));
    assert_eq!(line.color_at(70, 0), Some(INK));
}

#[test]
fn bounds_contain_painted_pixels_for_every_kind_and_cap() {
    for kind in KINDS {
        for cap in CAPS {
            let mut line = horizontal(kind, 3.5);
            line.points = [
                Point::new(-6.6, -2.3),
                Point::new(-9.3, 2.8),
                Point::new(1.5, 9.6),
                Point::new(6.2, -4.8),
            ];
            line.start_cap = cap;
            line.end_cap = cap;
            line.rendering.antialias = true;
            let (left, top, width, height) = line.bounds().unwrap();
            let right = left + i64::from(width);
            let bottom = top + i64::from(height);
            for y in top - 2..bottom + 2 {
                for x in left - 2..right + 2 {
                    if !(left..right).contains(&x) || !(top..bottom).contains(&y) {
                        assert_eq!(line.color_at(x, y), None, "{kind:?} {cap:?} at ({x}, {y})");
                    }
                }
            }
        }
    }
}

#[test]
fn invalid_coordinates_and_widths_have_no_bounds_or_pixels() {
    let normal = horizontal(CurveKind::Bezier, 1.);
    for coordinate in [f64::NAN, f64::INFINITY, f64::MAX] {
        let mut line = normal;
        line.points[0].x = coordinate;
        assert_eq!(line.bounds(), None);
        assert_eq!(line.color_at(0, 0), None);
    }
    for width in [0., -1., f64::NAN, f64::INFINITY, f64::MAX] {
        let line = LineCurve { width, ..normal };
        assert_eq!(line.bounds(), None);
        assert_eq!(line.color_at(0, 0), None);
    }
}

#[test]
fn coincident_nubs_allow_round_caps_without_a_segment_direction() {
    let mut line = horizontal(CurveKind::Spline, 4.);
    line.points = [Point::new(0.5, 0.5); 4];
    assert_eq!(line.color_at(0, 0), None);
    line.start_cap = LineCap::Rounded;
    line.end_cap = LineCap::Rounded;
    assert_eq!(line.color_at(-2, 0), Some(INK));
    assert_eq!(line.color_at(2, 0), Some(INK));
    assert_eq!(line.color_at(2, 2), None);
}

#[test]
fn caps_cover_distinct_pixels_at_either_end() {
    for diagonal in [false, true] {
        let dy = if diagonal { 24 } else { 0 };
        for cap in CAPS {
            for start in [false, true] {
                let flat = LineCap::Flat;
                let line = LineCurve::straight(
                    Point::new(0.5, 0.5),
                    Point::new(24.5, dy as f64 + 0.5),
                    CurveKind::Straight,
                    if start { [cap, flat] } else { [flat, cap] },
                    3.,
                    INK,
                    horizontal(CurveKind::Straight, 3.).rendering,
                );
                let check = |x: i64, y: i64, hit: bool| {
                    let (px, py) = if start { (-x, -y) } else { (24 + x, dy + y) };
                    assert_eq!(
                        line.color_at(px, py),
                        hit.then_some(INK),
                        "{cap:?} at {px},{py}"
                    );
                    let opposite = if start { (24 + x, dy + y) } else { (-x, -y) };
                    assert_eq!(line.color_at(opposite.0, opposite.1), None);
                };
                // Radius 1.5, triangle length 11 and half-base 5.5.
                // Diagonal axial/transverse distances are (x ± y)/sqrt(2).
                let filled = cap == LineCap::FilledArrow;
                let arrow = filled || cap == LineCap::Arrow;
                let slope = i64::from(diagonal);
                check(1, slope, filled || cap == LineCap::Rounded);
                check(2, 2 * slope, filled);
                if diagonal {
                    check(5, 0, arrow);
                    check(0, 5, arrow);
                    check(7, -2, false);
                    check(7, 7, arrow);
                    check(8, 8, cap == LineCap::Arrow);
                    check(9, 9, false);
                } else {
                    check(2, 4, arrow);
                    check(2, -4, arrow);
                    check(2, 7, false);
                    check(10, 0, arrow);
                    check(12, 0, cap == LineCap::Arrow);
                    check(13, 0, false);
                }
            }
        }
    }
}

#[test]
fn dash_and_stroke_edges_have_exact_alpha() {
    for width in [1_i64, 3] {
        for aa in [false, true] {
            for style in [LineStyle::Solid, LineStyle::Dash] {
                let mut line = horizontal(CurveKind::Straight, width as f64);
                line.rendering.antialias = aa;
                line.rendering.line_style = style;
                let alpha = |x, y| line.color_at(x, y).map(|c| c.a);
                // Dash paints three widths then skips one.
                assert_eq!(alpha(1, 0), Some(255));
                assert_eq!(
                    alpha(3 * width, 0),
                    (style == LineStyle::Solid).then_some(255)
                );
                assert_eq!(alpha(4 * width, 0), Some(255));
                // Move down a quarter pixel. Three sample rows remain in
                // the upper edge pixel and one enters the lower neighbor.
                for p in &mut line.points {
                    p.y += 0.25;
                }
                let edge = width / 2;
                let alpha = |x, y| line.color_at(x, y).map(|c| c.a);
                assert_eq!(alpha(1, -edge), Some(if aa { 191 } else { 255 }));
                assert_eq!(alpha(1, edge + 1), aa.then_some(64));
                assert_eq!(alpha(1, edge + 2), None);
                if style == LineStyle::Dash {
                    assert_eq!(alpha(3 * width, -edge), None);
                    // Shift the dash boundary halfway across the pixel.
                    for p in &mut line.points {
                        p.x += 0.5;
                    }
                    assert_eq!(
                        line.color_at(3 * width, -edge).map(|c| c.a),
                        aa.then_some(96)
                    );
                }
            }
        }
    }
}

fn reference_arch(kind: CurveKind) -> Vec<Point> {
    // Relative controls (0,0), (8,16), (16,16), (24,0).
    // Uniform x spacing makes x linear. Expand Bernstein and Catmull–Rom
    // polynomials directly, mirroring the outer neighbors for the spline.
    (0..=3072)
        .map(|i| {
            let t = f64::from(i) / 1024.;
            let y = match kind {
                CurveKind::Bezier => 48. * (t / 3.) * (1. - t / 3.),
                CurveKind::Spline if (1. ..=2.).contains(&t) => 16. + 8. * (t - 1.) * (2. - t),
                CurveKind::Spline => {
                    let u = t.min(3. - t);
                    16. * u + 8. * u * u * (1. - u)
                }
                CurveKind::Straight => unreachable!(),
            };
            Point::new(8. * t + 0.5, y + 0.5)
        })
        .collect()
}

#[test]
fn flattened_arch_tracks_reference_and_has_tight_bounds() {
    for kind in [CurveKind::Bezier, CurveKind::Spline] {
        let mut line = horizontal(kind, 1.);
        line.points = [
            Point::new(0.5, 0.5),
            Point::new(8.5, 16.5),
            Point::new(16.5, 16.5),
            Point::new(24.5, 0.5),
        ];
        let reference = reference_arch(kind);
        assert_eq!(line.color_at(0, 0), Some(INK));
        assert_eq!(line.color_at(24, 0), Some(INK));
        let mut covered = Vec::new();
        // Scan beyond the analytic extrema independently of bounds().
        for x in -3..=27 {
            for y in -3..=21 {
                let center = Point::new(x as f64 + 0.5, y as f64 + 0.5);
                let distance = reference
                    .iter()
                    .map(|p| center.distance(*p))
                    .fold(f64::INFINITY, f64::min);
                let paint = line.color_at(x, y);
                // Half-pixel radius ± 0.1 flatness. Reference samples are
                // under 0.021 apart, so nearest-sample error is below 0.011.
                if distance < 0.4 {
                    assert_eq!(paint, Some(INK), "{kind:?} {x},{y}");
                }
                if paint.is_some() {
                    assert!(distance <= 0.611, "{kind:?} {x},{y}: {distance}");
                    covered.push((x, y));
                }
            }
        }
        // Both peaks occur at the midpoint (12 and 18 pixels high).
        let peak = if kind == CurveKind::Bezier { 12 } else { 18 };
        assert!(covered.contains(&(12, peak)));
        assert!(
            covered
                .iter()
                .all(|&(x, y)| (0..=24).contains(&x) && (0..=peak).contains(&y))
        );
        assert_eq!(line.bounds(), Some((-1, -1, 27, peak as u32 + 3)));
    }
}
