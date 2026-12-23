use super::segment::edge_coverage;
use super::*;

#[test]
fn brush_widths_are_finite_and_bounded() {
    for width in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        0.99,
        2000.01,
    ] {
        assert_eq!(BrushTip::new(width, true), Err(Error::InvalidStroke));
    }
    for width in [BrushTip::MIN_WIDTH, BrushTip::MAX_WIDTH] {
        let tip = BrushTip::new(width, false).unwrap();
        assert_eq!(tip.width(), width);
        assert!(!tip.antialias());
    }
    assert_eq!(BrushTip::DEFAULT.width(), 2.0);
    assert!(BrushTip::DEFAULT.antialias());
}

#[test]
fn a_zero_length_segment_covers_a_disk_at_pixel_centers() {
    let mut mask = CoverageMask::new(7, 7);
    assert!(mask.is_empty());
    let point = Point::new(3.5, 3.5);
    mask.stamp_segment(point, point, BrushTip::new(2.0, false).unwrap())
        .unwrap();
    assert!(!mask.is_empty());
    for y in 0..7 {
        for x in 0..7 {
            let expected = u8::from((f64::from(x) - 3.0).hypot(f64::from(y) - 3.0) <= 1.0) * 255;
            assert_eq!(mask.coverage(x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
fn antialiasing_produces_fractional_capsule_edges() {
    let mut mask = CoverageMask::new(6, 6);
    let point = Point::new(2.25, 2.5);
    mask.stamp_segment(point, point, BrushTip::new(1.0, true).unwrap())
        .unwrap();
    assert_eq!(mask.coverage(2, 2), 191);
    assert_eq!(mask.coverage(1, 2), 64);
    assert_eq!(mask.coverage(3, 2), 0);
}

#[test]
fn clipped_scanlines_match_capsule_distance_in_every_direction() {
    for (from, to) in [
        (Point::new(-4.5, 0.5), Point::new(35.5, 23.5)),
        (Point::new(8.0, 40.0), Point::new(22.0, -10.0)),
        (Point::new(18.5, 2.5), Point::new(18.5, 35.5)),
        (Point::new(-2.0, 12.0), Point::new(36.0, 12.0)),
        (Point::new(12.0, 12.0), Point::new(12.0, 12.0)),
    ] {
        for antialias in [false, true] {
            let tip = BrushTip::new(3.5, antialias).unwrap();
            let mut mask = CoverageMask::new(32, 32);
            mask.stamp_segment(from, to, tip).unwrap();
            let dx = to.x - from.x;
            let dy = to.y - from.y;
            for y in 0..32 {
                for x in 0..32 {
                    let center = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let t = if from == to {
                        0.0
                    } else {
                        (((center.x - from.x) * dx + (center.y - from.y) * dy)
                            / (dx * dx + dy * dy))
                            .clamp(0.0, 1.0)
                    };
                    let distance = center.distance(Point::new(from.x + t * dx, from.y + t * dy));
                    let expected = if antialias {
                        ((tip.width() / 2.0 + 0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u8
                    } else {
                        u8::from(distance <= tip.width() / 2.0) * 255
                    };
                    assert_eq!(
                        mask.coverage(x, y),
                        expected,
                        "{from:?} -> {to:?}, ({x}, {y}), AA={antialias}"
                    );
                }
            }
        }
    }
}

#[test]
fn overlapping_and_reversed_segments_combine_with_maximum() {
    let mut mask = CoverageMask::new(24, 12);
    let from = Point::new(3.0, 4.0);
    let to = Point::new(20.0, 7.0);
    mask.stamp_segment(from, to, BrushTip::DEFAULT).unwrap();
    let before: Vec<_> = (0..12)
        .flat_map(|y| (0..24).map(move |x| (x, y)))
        .map(|(x, y)| mask.coverage(x, y))
        .collect();
    mask.stamp_segment(to, from, BrushTip::DEFAULT).unwrap();
    mask.stamp_segment(from, to, BrushTip::DEFAULT).unwrap();
    let after: Vec<_> = (0..12)
        .flat_map(|y| (0..24).map(move |x| (x, y)))
        .map(|(x, y)| mask.coverage(x, y))
        .collect();
    assert_eq!(before, after);
}

#[test]
fn off_canvas_segments_clip_and_outside_segments_allocate_nothing() {
    let mut mask = CoverageMask::new(137, 7);
    let tip = BrushTip::new(1.0, false).unwrap();
    mask.stamp_segment(Point::new(-10.0, -10.0), Point::new(-5.0, -5.0), tip)
        .unwrap();
    assert!(mask.is_empty());
    mask.stamp_segment(Point::new(-5.0, 3.5), Point::new(150.0, 3.5), tip)
        .unwrap();
    assert_eq!(mask.coverage(0, 3), 255);
    assert_eq!(mask.coverage(136, 3), 255);
    assert_eq!(mask.coverage(137, 3), 0);
    assert_eq!(mask.coverage(0, 7), 0);
    let mut rects: Vec<_> = mask.covered_rects().collect();
    rects.sort_unstable();
    assert_eq!(rects, [(0, 0, 128, 7), (128, 0, 137, 7)]);
}

#[test]
fn a_long_thin_stroke_allocates_only_its_tile_row() {
    let mut mask = CoverageMask::new(crate::MAX_DIMENSION, crate::MAX_DIMENSION);
    mask.stamp_segment(
        Point::new(-5.0, 0.5),
        Point::new(f64::from(crate::MAX_DIMENSION) + 5.0, 0.5),
        BrushTip::new(1.0, false).unwrap(),
    )
    .unwrap();
    assert_eq!(
        mask.tiles.stored_tile_count(),
        (crate::MAX_DIMENSION / TILE_SIZE) as usize
    );
    assert!(
        mask.covered_rects()
            .all(|(_, top, _, bottom)| top == 0 && bottom == TILE_SIZE)
    );
    assert_eq!(mask.coverage(crate::MAX_DIMENSION - 1, 0), 255);
    assert_eq!(mask.coverage(0, 1), 0);
}

#[test]
fn a_long_diagonal_does_not_allocate_its_bounding_rectangle() {
    let size = crate::MAX_DIMENSION;
    let mut mask = CoverageMask::new(size, size);
    mask.stamp_segment(
        Point::new(0.5, 0.5),
        Point::new(f64::from(size) - 0.5, f64::from(size) - 0.5),
        BrushTip::new(1.0, false).unwrap(),
    )
    .unwrap();
    assert_eq!(mask.tiles.stored_tile_count(), (size / TILE_SIZE) as usize);
    assert_eq!(mask.coverage(size - 1, size - 1), 255);
    assert_eq!(mask.coverage(size - 1, 0), 0);
}

#[test]
fn nonfinite_endpoints_are_rejected_without_mutation() {
    let mut mask = CoverageMask::new(10, 10);
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            mask.stamp_segment(
                Point::new(value, 1.0),
                Point::new(2.0, 2.0),
                BrushTip::DEFAULT
            ),
            Err(Error::InvalidStroke)
        );
        assert!(mask.is_empty());
    }
}

#[test]
fn extreme_finite_endpoints_keep_horizontal_and_diagonal_coverage_finite() {
    let mut horizontal = CoverageMask::new(16, 16);
    let tip = BrushTip::new(1.0, false).unwrap();
    horizontal
        .stamp_segment(Point::new(-f64::MAX, 3.5), Point::new(f64::MAX, 3.5), tip)
        .unwrap();
    for x in 0..16 {
        assert_eq!(horizontal.coverage(x, 3), 255);
        assert_eq!(horizontal.coverage(x, 4), 0);
    }
    let mut diagonal = CoverageMask::new(16, 16);
    diagonal
        .stamp_segment(
            Point::new(-f64::MAX, -f64::MAX),
            Point::new(f64::MAX, f64::MAX),
            tip,
        )
        .unwrap();
    for y in 0..16 {
        for x in 0..16 {
            assert_eq!(diagonal.coverage(x, y), u8::from(x == y) * 255);
        }
    }
}

#[test]
fn empty_documents_and_zero_coverage_allocate_nothing() {
    for (width, height) in [(0, 0), (0, 8), (8, 0)] {
        let mut mask = CoverageMask::new(width, height);
        mask.stamp_segment(
            Point::new(2.0, 2.0),
            Point::new(4.0, 4.0),
            BrushTip::DEFAULT,
        )
        .unwrap();
        assert!(mask.is_empty());
    }
    let mut mask = CoverageMask::new(8, 8);
    let point = Point::new(-1.0, -1.0);
    mask.stamp_segment(point, point, BrushTip::new(1.0, true).unwrap())
        .unwrap();
    assert!(mask.is_empty());
}

#[test]
fn erase_rounds_alpha_and_canonicalizes_fully_erased_pixels() {
    let destination = Color::rgba(21, 42, 63, 200);
    assert_eq!(
        StrokeBlend::Erase.apply(destination, 255),
        Color::TRANSPARENT
    );
    assert_eq!(
        StrokeBlend::Erase.apply(destination, 128),
        Color::rgba(21, 42, 63, 100)
    );
    assert_eq!(
        StrokeBlend::Erase.apply(Color::rgba(21, 42, 63, 1), 254),
        Color::TRANSPARENT
    );
}

#[test]
fn zero_coverage_and_zero_alpha_paint_preserve_destination_exactly() {
    for destination in [Color::rgba(1, 2, 3, 0), Color::rgba(40, 50, 60, 255)] {
        for blend in [
            StrokeBlend::Paint(Color::rgba(9, 8, 7, 255)),
            StrokeBlend::Erase,
        ] {
            assert_eq!(blend.apply(destination, 0), destination);
        }
        assert_eq!(
            StrokeBlend::Paint(Color::rgba(9, 8, 7, 0)).apply(destination, 255),
            destination
        );
    }
}

#[test]
fn paint_quantizes_coverage_alpha_before_source_over() {
    let source = Color::rgba(100, 80, 60, 127);
    let destination = Color::rgba(20, 40, 60, 90);
    let expected = Color { a: 64, ..source }.over(destination, 255);
    assert_eq!(StrokeBlend::Paint(source).apply(destination, 128), expected);
}

#[test]
fn failed_multi_tile_reservation_preserves_existing_pixels_and_releases_pending_tiles() {
    const CHILD: &str = "HOSHI_STROKE_ATOMICITY_TEST";
    if std::env::var_os(CHILD).is_none() {
        // The shared budget is process-global: isolate this failure injection
        // from concurrently running document/resampling tests.
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "stroke::tests::failed_multi_tile_reservation_preserves_existing_pixels_and_releases_pending_tiles", "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stdout}\n{stderr}");
        assert!(
            stdout.lines().any(|line| line.trim() == "running 1 test"),
            "isolated stroke atomicity test ran no test; is the name wrong?\n{stdout}"
        );
        return;
    }
    let bytes = u64::from(TILE_SIZE * TILE_SIZE);
    crate::configure_memory_budget(bytes * 3).unwrap();
    let mut mask = CoverageMask::new(TILE_SIZE * 5, 4);
    let point = Point::new(0.5, 0.5);
    let tip = BrushTip::new(1.0, false).unwrap();
    mask.stamp_segment(point, point, tip).unwrap();
    let used = crate::memory_usage();
    assert_eq!(used, bytes);
    assert_eq!(
        mask.stamp_segment(point, Point::new(f64::from(TILE_SIZE * 5) - 0.5, 0.5), tip),
        Err(Error::MemoryLimit)
    );
    assert_eq!(crate::memory_usage(), used);
    assert_eq!(mask.covered_rects().count(), 1);
    assert_eq!(mask.coverage(0, 0), 255);
    assert_eq!(mask.coverage(1, 0), 0);
    assert_eq!(mask.coverage(TILE_SIZE, 0), 0);
    let spaced = tip.with_spacing(Spacing::new(1000).unwrap());
    assert_eq!(
        mask.extend(
            point,
            Point::new(f64::from(TILE_SIZE * 5) - 0.5, 0.5),
            spaced,
            0.
        ),
        Err(Error::MemoryLimit)
    );
    assert_eq!(crate::memory_usage(), used);
    assert_eq!(mask.coverage(10, 0), 0);
    drop(mask);
    assert_eq!(crate::memory_usage(), 0);
}

#[test]
fn reversed_segments_have_identical_coverage() {
    // Regression for the Codex review finding on #57: roundoff in the line
    // distance made hard-edge boundary pixels depend on segment direction.
    let a = Point::new(-3.5, -0.5);
    let b = Point::new(12.5, 11.5);
    for antialias in [false, true] {
        let tip = BrushTip::new(2.0, antialias).unwrap();
        let mut forward = CoverageMask::new(16, 16);
        let mut backward = CoverageMask::new(16, 16);
        forward.stamp_segment(a, b, tip).unwrap();
        backward.stamp_segment(b, a, tip).unwrap();
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(
                    forward.coverage(x, y),
                    backward.coverage(x, y),
                    "({x}, {y}), AA={antialias}"
                );
            }
        }
    }
}

#[test]
fn hardness_is_validated_and_tips_start_hard_and_round() {
    assert_eq!(Hardness::new(101), Err(Error::InvalidStroke));
    for percent in [0, 75, 100] {
        assert_eq!(Hardness::new(percent).unwrap().get(), percent);
    }
    assert_eq!(Hardness::DEFAULT.get(), 75);
    assert_eq!(Hardness::HARD.get(), 100);
    for tip in [BrushTip::DEFAULT, BrushTip::new(7.0, false).unwrap()] {
        assert_eq!(tip.hardness(), Hardness::HARD);
        assert_eq!(tip.shape(), TipShape::Round);
        let soft = tip.with_hardness(Hardness::DEFAULT);
        assert_eq!(soft.hardness(), Hardness::DEFAULT);
        assert_eq!(soft.shape(), tip.shape());
        assert_eq!(soft.width(), tip.width());
        assert_eq!(soft.antialias(), tip.antialias());
    }
}

#[test]
fn hard_antialiased_coverage_matches_the_original_formula() {
    for radius in [0.5, 0.625, 1.0, 3.75, 12.0, 1000.0] {
        for step in 0..=512 {
            let distance = (radius + 1.0) * f64::from(step) / 512.0;
            let expected = ((radius + 0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u8;
            assert_eq!(
                edge_coverage(distance, radius, true, Hardness::HARD),
                expected
            );
        }
    }
}

#[test]
fn soft_coverage_falls_with_distance_and_increases_with_soft_tip_hardness() {
    for radius in [0.5, 0.625, 1.0, 3.75, 12.0, 1000.0] {
        let outer = radius + 0.5;
        let mut lower_hardness = [0; 129];
        for percent in [0, 50, 75, 99] {
            let hardness = Hardness::new(percent).unwrap();
            let mut previous = 255;
            for (step, lower) in (0..=128).zip(&mut lower_hardness) {
                let coverage =
                    edge_coverage(outer * f64::from(step) / 128.0, radius, true, hardness);
                assert!(coverage <= previous);
                assert!(coverage >= *lower);
                previous = coverage;
                *lower = coverage;
            }
            assert_eq!(edge_coverage(0.0, radius, true, hardness), 255);
            assert_eq!(edge_coverage(outer, radius, true, hardness), 0);
            assert_eq!(edge_coverage(outer + 0.25, radius, true, hardness), 0);
        }
    }
}

#[test]
fn coverage_without_antialiasing_is_binary_at_every_hardness() {
    for percent in 0..=100 {
        let hardness = Hardness::new(percent).unwrap();
        for radius in [0.5, 3.75, 1000.0] {
            assert_eq!(edge_coverage(radius - 0.25, radius, false, hardness), 255);
            assert_eq!(edge_coverage(radius, radius, false, hardness), 255);
            assert_eq!(edge_coverage(radius + 0.25, radius, false, hardness), 0);
        }
    }
}

#[test]
fn stamping_a_soft_segment_reduces_edge_coverage_and_preserves_its_center() {
    let from = Point::new(2.5, 5.5);
    let to = Point::new(8.5, 5.5);
    let tip = BrushTip::new(8.0, true).unwrap();
    let mut hard = CoverageMask::new(12, 12);
    hard.stamp_segment(from, to, tip).unwrap();
    let mut soft = CoverageMask::new(12, 12);
    soft.stamp_segment(from, to, tip.with_hardness(Hardness::new(50).unwrap()))
        .unwrap();
    for x in 2..=8 {
        assert_eq!(hard.coverage(x, 5), 255);
        assert_eq!(soft.coverage(x, 5), 255);
        assert_eq!(hard.coverage(x, 2), 255);
        assert_eq!(soft.coverage(x, 2), 165);
        assert_eq!(hard.coverage(x, 1), 128);
        assert_eq!(soft.coverage(x, 1), 27);
    }
}

#[test]
fn spacing_bounds_and_default_capsule_coverage() {
    for invalid in [0, 1001] {
        assert_eq!(Spacing::new(invalid), Err(Error::InvalidStroke));
    }
    for valid in [1, 15, 1000] {
        assert_eq!(Spacing::new(valid).unwrap().get(), valid);
    }
    assert_eq!(Spacing::DEFAULT.get(), 15);
    let points = [
        Point::new(4.0, 3.0),
        Point::new(21.5, 16.5),
        Point::new(9.5, 23.5),
    ];
    for width in [1., 10.] {
        let tip = BrushTip::new(width, true).unwrap();
        let mut mask = CoverageMask::new(32, 32);
        let mut carry = 0.;
        for segment in points.windows(2) {
            carry = mask.extend(segment[0], segment[1], tip, carry).unwrap();
        }
        for y in 0..32 {
            for x in 0..32 {
                let point = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let expected = points
                    .windows(2)
                    .map(|segment| {
                        let [from, to] = [segment[0], segment[1]];
                        let dx = to.x - from.x;
                        let dy = to.y - from.y;
                        let t = (((point.x - from.x) * dx + (point.y - from.y) * dy)
                            / (dx * dx + dy * dy))
                            .clamp(0., 1.);
                        let distance = point.distance(Point::new(from.x + t * dx, from.y + t * dy));
                        ((width / 2. + 0.5 - distance).clamp(0., 1.) * 255.).round() as u8
                    })
                    .max()
                    .unwrap();
                assert_eq!(mask.coverage(x, y), expected);
            }
        }
    }
}

#[test]
fn spaced_dabs_are_even_across_uneven_pointer_events() {
    let tip = BrushTip::new(10., true)
        .unwrap()
        .with_spacing(Spacing::new(300).unwrap());
    let render = |ends: &[f64]| {
        let mut mask = CoverageMask::new(110, 12);
        let mut from = Point::new(0.5, 5.5);
        mask.stamp_segment(from, from, tip).unwrap();
        let mut carry = 0.;
        for &x in ends {
            let to = Point::new(x, from.y);
            carry = mask.extend(from, to, tip, carry).unwrap();
            from = to;
        }
        mask
    };
    let one = render(&[100.5]);
    let split = render(&[3.5, 19.5, 22.5, 30.5, 69.5, 82.5, 100.5]);
    for y in 0..12 {
        for x in 0..110 {
            assert_eq!(one.coverage(x, y), split.coverage(x, y));
        }
    }
    for center in [0, 30, 60, 90] {
        assert_eq!(one.coverage(center, 5), 255);
        assert_eq!(one.coverage(center + 15, 5), 0);
    }
}

fn patterned_stroke(
    document: &mut crate::Document,
    tip: BrushTip,
    blend: StrokeBlend,
    offset: Point,
) {
    document
        .begin_stroke(
            StrokeStyle { tip, blend },
            Point::new(4.5 + offset.x, 8.5 + offset.y),
        )
        .unwrap();
    document
        .extend_stroke(Point::new(25.5 + offset.x, 8.5 + offset.y))
        .unwrap();
    assert!(document.commit_stroke().unwrap());
}

#[test]
fn horizontal_paint_keeps_hidden_rgb_and_uses_document_rows() {
    let background = Color::rgba(12, 34, 56, 0);
    let paint = Color::rgba(200, 30, 10, 255);
    let tip = BrushTip::new(16.0, false)
        .unwrap()
        .with_fill(FillPattern::Horizontal);

    for offset in [Point::default(), Point::new(3.0, 5.0)] {
        let mut document = crate::Document::new_with_background(32, 24, 96.0, background).unwrap();
        patterned_stroke(&mut document, tip, StrokeBlend::Paint(paint), offset);
        let pixels = document.layers()[0].pixels();
        for y in 6..=16_u32 {
            for x in 8..24 {
                let expected = if y.is_multiple_of(8) {
                    paint
                } else {
                    background
                };
                assert_eq!(pixels.get(x, y), expected, "({x}, {y}), {offset:?}");
            }
        }
    }
}

#[test]
fn checkerboard_eraser_masks_the_spaced_dabs() {
    let background = Color::rgba(12, 34, 56, 255);
    let tip = BrushTip::new(8.0, false)
        .unwrap()
        .with_spacing(Spacing::new(150).unwrap());
    let mut solid = crate::Document::new_with_background(32, 24, 96.0, background).unwrap();
    let mut masked = crate::Document::new_with_background(32, 24, 96.0, background).unwrap();
    patterned_stroke(&mut solid, tip, StrokeBlend::Erase, Point::default());
    patterned_stroke(
        &mut masked,
        tip.with_fill(FillPattern::Checkerboard),
        StrokeBlend::Erase,
        Point::default(),
    );
    let solid = solid.layers()[0].pixels();
    let masked = masked.layers()[0].pixels();
    assert_eq!(masked.get(16, 8), Color::TRANSPARENT);
    assert_eq!(solid.get(16, 6), Color::TRANSPARENT);
    assert_eq!(masked.get(16, 6), background);
    for y in 0..24_u32 {
        for x in 0..32_u32 {
            let solid_oracle = if [4, 16].into_iter().any(|center| {
                let dx = x.abs_diff(center);
                let dy = y.abs_diff(8);
                dx * dx + dy * dy <= 16
            }) {
                Color::TRANSPARENT
            } else {
                background
            };
            assert_eq!(solid.get(x, y), solid_oracle, "solid ({x}, {y})");
            let expected = if (x / 4 + y / 4).is_multiple_of(2) {
                solid_oracle
            } else {
                background
            };
            assert_eq!(masked.get(x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
fn clipped_spaced_dabs_match_a_crop_of_the_full_dab_walk() {
    let tip = BrushTip::new(4., true)
        .unwrap()
        .with_spacing(Spacing::new(125).unwrap());
    for (a, b) in [
        ((-19., 4.), (12., 4.)),
        ((37., 8.), (4., 8.)),
        ((6., -17.), (6., 10.)),
        ((10., 31.), (10., 2.)),
        ((-14., -10.), (26., 20.)),
        ((-10., 7.5), (10., -7.5)),
        ((-17., -1.), (33., -1.)),
        ((17., -17.), (17., 31.)),
    ] {
        for ((x, y), (u, v)) in [(a, b), (b, a)] {
            let from = Point::new(x, y);
            let to = Point::new(u, v);
            let mut clipped = CoverageMask::new(16, 12);
            clipped.stamp_segment(from, from, tip).unwrap();
            clipped.extend(from, to, tip, 0.).unwrap();

            // Walk every center at 125% of width (5 px), without interval clipping.
            // The 24 px border fits even the outermost dab.
            let mut full = CoverageMask::new(64, 60);
            let length = from.distance(to);
            for i in 0..=(length / 5.).floor() as u32 {
                let t = f64::from(i) * 5. / length;
                let center = Point::new(x + 24. + (u - x) * t, y + 24. + (v - y) * t);
                full.stamp_segment(center, center, tip).unwrap();
            }
            assert!(!clipped.is_empty(), "{from:?} -> {to:?}");
            for row in 0..12 {
                for col in 0..16 {
                    assert_eq!(
                        clipped.coverage(col, row),
                        full.coverage(col + 24, row + 24),
                        "{from:?} -> {to:?} at ({col},{row})"
                    );
                }
            }
        }
    }
}

#[test]
fn growing_cross_preserves_coverage_and_reports_only_occupied_tiles() {
    let n = TILE_SIZE;
    let (width, height) = (2 * n + 9, 2 * n + 7);
    let c = n + n / 2;
    let point = |x, y| Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
    let center = point(c, c);
    let tip = BrushTip::new(4., false).unwrap();
    let mut mask = CoverageMask::new(width, height);
    mask.stamp_segment(center, center, tip).unwrap();
    for end in [
        point(0, c),
        point(width - 1, c),
        point(c, 0),
        point(c, height - 1),
    ] {
        mask.extend(center, end, tip, 0.).unwrap();
    }
    // The arms span the middle tile row and column, including partial end tiles.
    let mut rects: Vec<_> = mask.covered_rects().collect();
    rects.sort_unstable();
    assert_eq!(
        rects,
        [
            (0, n, n, 2 * n),
            (n, 0, 2 * n, n),
            (n, n, 2 * n, 2 * n),
            (n, 2 * n, 2 * n, height),
            (2 * n, n, width, 2 * n)
        ]
    );
    for y in 0..height {
        for x in 0..width {
            // Distance to the nearer axis determines the binary radius-two footprint.
            let inside = x.abs_diff(c).min(y.abs_diff(c)) <= 2;
            assert_eq!(
                mask.coverage(x, y),
                if inside { 255 } else { 0 },
                "({x},{y})"
            );
            if inside {
                assert!(
                    rects
                        .iter()
                        .any(|&(l, t, r, b)| l <= x && x < r && t <= y && y < b)
                );
            }
        }
    }
}

#[test]
fn hard_and_soft_dab_alpha_across_a_pixel_boundary() {
    let center = Point::new(3., 2.5);
    // At distance 1.5 (radius), hard alpha is round(255 * 0.5).
    // The soft ramp spans 0.75 to 2, so t = 0.4 and 255 * (3t² - 2t³) ≈ 90.
    for (hardness, middle) in [(100, 128), (50, 90)] {
        let tip = BrushTip::new(3., true)
            .unwrap()
            .with_hardness(Hardness::new(hardness).unwrap());
        let mut mask = CoverageMask::new(6, 5);
        mask.stamp_segment(center, center, tip).unwrap();
        assert_eq!(
            std::array::from_fn(|x| mask.coverage(x as u32, 2)),
            [0, middle, 255, 255, middle, 0]
        );
    }
}
