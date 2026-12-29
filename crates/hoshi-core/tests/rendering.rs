use hoshi_core::geometry::{Affine, Point};
use hoshi_core::{
    BrushTip, Color, Document, Error, FillPattern, LineStyle, PixelStore, SelectionArea,
    SelectionMode, Shape, ShapeKind, ShapeStyle, StrokeBlend, StrokeStyle,
};
const RED: Color = Color::rgba(240, 30, 20, 255);
const BLUE: Color = Color::rgba(10, 40, 220, 255);
fn rectangle(style: ShapeStyle) -> Shape {
    Shape::new(ShapeKind::Rectangle, 8, 8, 32, 24, style)
}
fn render(shape: Shape) -> Vec<Color> {
    let mut doc = Document::new(48, 48).unwrap();
    doc.begin_shape(shape).unwrap();
    let preview = doc.composite(true);
    doc.commit_shape().unwrap();
    assert_eq!(
        doc.composite(false),
        preview,
        "committed pixels must match the preview"
    );
    doc.undo().unwrap();
    assert!(doc.composite(false).iter().all(|p| p.a == 0));
    doc.redo().unwrap();
    assert_eq!(doc.composite(false), preview);
    preview
}
#[test]
fn fractional_rectangle_fill_covers_each_edge_and_corner() {
    // Shape bounds are integral. A transparent inset leaves the red fill
    // spanning [2.25, 5.75] by [3.25, 8.75].
    let style = ShapeStyle::Both {
        fill: RED,
        outline: Color::TRANSPARENT,
        width: 0.25,
    };
    let pixels = render(Shape::new(ShapeKind::Rectangle, 2, 3, 4, 6, style));
    for y in 3..9 {
        for x in 2..6 {
            // Round 255 times the covered area: 3/4 on edges, 9/16 at corners.
            let a = match (x == 2 || x == 5, y == 3 || y == 8) {
                (true, true) => 143,
                (false, false) => 255,
                _ => 191,
            };
            assert_eq!(pixels[y * 48 + x], Color { a, ..RED }, "({x}, {y})");
        }
    }
}

#[test]
fn ellipse_edge_alpha_counts_covered_samples() {
    let pixels = render(Shape::new(
        ShapeKind::Ellipse,
        8,
        8,
        4,
        4,
        ShapeStyle::Fill(RED),
    ));
    // For a radius of 16 eighths, count samples with dx² + dy² <= 256.
    // At the corner both offsets range over 9, 11, 13, 15, giving
    // 3 + 2 + 1 + 0 hits. On the adjacent edge only (7, 15) misses.
    for y in [8, 11] {
        for x in [8, 11] {
            assert_eq!(pixels[y * 48 + x], Color { a: 96, ..RED });
        }
        for x in [9, 10] {
            assert_eq!(pixels[y * 48 + x], Color { a: 239, ..RED });
            assert_eq!(pixels[x * 48 + y], Color { a: 239, ..RED });
        }
    }
}

#[test]
fn rectangle_dashes_continue_clockwise_around_corners() {
    let style = ShapeStyle::Outline {
        color: RED,
        width: 1.,
    };
    let mut shape = Shape::new(ShapeKind::Rectangle, 8, 8, 10, 7, style);
    shape.rendering.line_style = LineStyle::Dash;
    shape.rendering.antialias = false;
    let pixels = render(shape);
    // Walk the centerline from the top-left, counting each corner once.
    // At unit width each fourth pixel is a gap.
    let perimeter = (8..17)
        .map(|x| (x, 8))
        .chain((8..14).map(|y| (17, y)))
        .chain((9..=17).rev().map(|x| (x, 14)))
        .chain((9..=14).rev().map(|y| (8, y)));
    for (distance, (x, y)) in perimeter.enumerate() {
        let expected = if distance % 4 == 3 {
            Color::TRANSPARENT
        } else {
            RED
        };
        assert_eq!(pixels[y * 48 + x], expected, "({x}, {y})");
    }
}

#[test]
fn ellipse_dashes_start_at_the_top_and_run_clockwise() {
    let style = ShapeStyle::Outline {
        color: RED,
        width: 1.,
    };
    let mut shape = Shape::new(ShapeKind::Ellipse, 8, 8, 13, 9, style);
    shape.rendering.line_style = LineStyle::Dash;
    shape.rendering.antialias = false;
    let pixels = render(shape);
    // Centerline radii 6 and 4. Integrating hypot(6 cos t, 4 sin t)
    // clockwise from the top gives the distances below. Each unit-width
    // dash paints [0, 3) modulo 4.
    for (x, y, expected) in [
        (14, 8, RED),                 // 0
        (17, 9, Color::TRANSPARENT),  // 3.42
        (18, 9, RED),                 // 4.16
        (20, 12, Color::TRANSPARENT), // 7.93
        (14, 16, Color::TRANSPARENT), // 15.87
        (8, 12, Color::TRANSPARENT),  // 23.80
        (10, 9, Color::TRANSPARENT),  // 27.57
        (13, 8, RED),                 // 30.74
    ] {
        assert_eq!(pixels[y * 48 + x], expected, "({x}, {y})");
    }
}

#[test]
fn checkerboard_starts_at_each_shapes_origin() {
    for (x, y, width, height) in [(3, 6, 11, 13), (19, 17, 14, 10)] {
        let mut shape = Shape::new(
            ShapeKind::Rectangle,
            x,
            y,
            width,
            height,
            ShapeStyle::Fill(RED),
        );
        shape.rendering.fill_pattern = FillPattern::Checkerboard;
        shape.rendering.pattern_color = BLUE;
        let pixels = render(shape);
        // Four-pixel tiles alternate from red at the local top-left.
        for dy in 0..height {
            for dx in 0..width {
                let expected = if (dx / 4 + dy / 4).is_multiple_of(2) {
                    RED
                } else {
                    BLUE
                };
                let index = (y as u32 + dy) * 48 + x as u32 + dx;
                assert_eq!(
                    pixels[index as usize], expected,
                    "({dx}, {dy}) in {shape:?}"
                );
            }
        }
    }
}

#[test]
fn solid_outline_surrounds_antialiased_checkerboard() {
    let style = ShapeStyle::Both {
        fill: RED,
        outline: Color::rgba(0, 0, 0, 255),
        width: 2.,
    };
    let mut shape = Shape::new(ShapeKind::Rectangle, 8, 8, 13, 12, style);
    shape.rotation_degrees = 90;
    shape.rendering.fill_pattern = FillPattern::Checkerboard;
    shape.rendering.pattern_color = BLUE;
    let pixels = render(shape);
    // After a quarter turn local x = y - 7.5 and local y = 20.5 - x.
    // The tile boundary at y = 11.5 splits the pixel evenly.
    assert_eq!(pixels[8 * 48 + 15], Color::rgba(0, 0, 0, 255));
    assert_eq!(pixels[10 * 48 + 15], BLUE);
    assert_eq!(pixels[11 * 48 + 15], Color::rgba(125, 35, 120, 255));
    assert_eq!(pixels[12 * 48 + 15], RED);
}

#[test]
fn dashed_outline_antialiases_gaps_above_solid_fill() {
    let mut shape = rectangle(ShapeStyle::Both {
        fill: BLUE,
        outline: RED,
        width: 3.,
    });
    shape.rendering.line_style = LineStyle::Dash;
    let pixels = render(shape);
    // The centerline starts at x = 9.5. Nine painted units then three
    // clear units leave half-covered pixels at x = 18 and 21.
    let half = Color { a: 128, ..RED };
    assert_eq!(
        &pixels[9 * 48 + 17..9 * 48 + 23],
        &[RED, half, Color::TRANSPARENT, Color::TRANSPARENT, half, RED]
    );
    assert_eq!(pixels[12 * 48 + 19], BLUE);
}

#[test]
fn fractional_strokes_have_exact_coverage_and_no_dark_fringe() {
    let pixels = render(rectangle(ShapeStyle::Outline {
        color: RED,
        width: 1.25,
    }));
    assert_eq!(pixels[16 * 48 + 8], RED);
    assert_eq!(pixels[16 * 48 + 9], Color::rgba(240, 30, 20, 64));
    assert_eq!(pixels[16 * 48 + 10], Color::TRANSPARENT);
    let thin = render(rectangle(ShapeStyle::Outline {
        color: RED,
        width: 0.01,
    }));
    assert_eq!(thin[16 * 48 + 8], Color::rgba(240, 30, 20, 3));
}
#[test]
fn antialiasing_preserves_translucent_edge_hue_and_can_be_disabled() {
    for kind in [ShapeKind::Rectangle, ShapeKind::Ellipse] {
        let color = Color::rgba(230, 40, 90, 128);
        let mut shape = rectangle(ShapeStyle::Fill(color));
        shape.kind = kind;
        shape.rotation_degrees = 27;
        let smooth = render(shape);
        assert!(smooth.iter().any(|p| p.a > 0 && p.a < 128));
        assert!(
            smooth
                .iter()
                .filter(|p| p.a > 0)
                .all(|p| (p.r, p.g, p.b) == (230, 40, 90))
        );
        shape.rendering.antialias = false;
        let aliased = render(shape);
        assert!(aliased.iter().all(|p| p.a == 0 || *p == color));
        assert_ne!(aliased, smooth);
    }
}
#[test]
fn dash_patterns_have_gaps_and_gaps_stay_transparent_in_both_mode() {
    // Paint.NET 5.2 draws the outline inside the shape and paints no fill under
    // the outline band, so dash gaps are transparent in Fill & Outline (#73).
    for kind in [ShapeKind::Rectangle, ShapeKind::Ellipse] {
        for rotation in [0, 27] {
            for antialias in [true, false] {
                let shape_with = |style, line_style| {
                    let mut s = rectangle(style);
                    s.kind = kind;
                    s.rotation_degrees = rotation;
                    s.rendering.antialias = antialias;
                    s.rendering.line_style = line_style;
                    s
                };
                let outline = ShapeStyle::Outline {
                    color: RED,
                    width: 2.,
                };
                let both = ShapeStyle::Both {
                    fill: BLUE,
                    outline: RED,
                    width: 2.,
                };
                let alpha = |pixels: &[Color]| pixels.iter().map(|p| u64::from(p.a)).sum::<u64>();
                let solid_outline = render(shape_with(outline, LineStyle::Solid));
                let solid_both = render(shape_with(both, LineStyle::Solid));
                for style in [
                    LineStyle::Dash,
                    LineStyle::Dot,
                    LineStyle::DashDot,
                    LineStyle::DashDotDot,
                ] {
                    let case = format!("{kind:?} {rotation}° aa={antialias} {style:?}");
                    let dashed = render(shape_with(outline, style));
                    assert!(alpha(&dashed) < alpha(&solid_outline), "{case}");
                    assert!(dashed.iter().any(|p| p.a > 0), "{case}");
                    let dashed_both = render(shape_with(both, style));
                    assert!(dashed_both.contains(&BLUE), "{case}: fill inside the band");
                    assert!(
                        alpha(&dashed_both) < alpha(&solid_both),
                        "{case}: gaps add no fill"
                    );
                    assert!(
                        solid_both
                            .iter()
                            .zip(&dashed_both)
                            .any(|(solid, dashed)| solid.a == 255 && dashed.a == 0),
                        "{case}: a gap pixel is transparent"
                    );
                    // Wherever the dashed outline paints nothing, Both mode
                    // shows only fill or nothing: never outline color.
                    assert!(
                        dashed
                            .iter()
                            .zip(&dashed_both)
                            .filter(|(o, _)| o.a == 0)
                            .all(|(_, b)| b.a == 0 || (b.r, b.g, b.b) == (BLUE.r, BLUE.g, BLUE.b)),
                        "{case}"
                    );
                    if kind == ShapeKind::Rectangle && rotation == 0 {
                        // Top band row: identical to Outline mode, gaps included.
                        assert!(
                            (8..40).all(|x| dashed_both[8 * 48 + x] == dashed[8 * 48 + x]),
                            "{case}"
                        );
                    }
                }
            }
        }
    }
}
#[test]
fn patterns_use_both_colors_even_when_every_canvas_corner_has_the_same_color() {
    for pattern in [
        FillPattern::Horizontal,
        FillPattern::Vertical,
        FillPattern::ForwardDiagonal,
        FillPattern::BackwardDiagonal,
        FillPattern::Cross,
        FillPattern::DiagonalCross,
        FillPattern::Checkerboard,
    ] {
        // Uniform-corner optimizations must not erase the pattern's interior.
        let mut doc = Document::new(9, 9).unwrap();
        let mut shape = Shape::new(ShapeKind::Rectangle, 0, 0, 9, 9, ShapeStyle::Fill(RED));
        shape.rendering.fill_pattern = pattern;
        shape.rendering.pattern_color = BLUE;
        doc.begin_shape(shape).unwrap();
        let before = doc.composite(true);
        assert!(before.contains(&RED) && before.contains(&BLUE));
        doc.commit_shape().unwrap();
        assert_eq!(doc.composite(false), before);
    }
}
#[test]
fn transparent_pattern_color_is_detected_when_opaque_corners_hide_it() {
    let mut doc = Document::new(9, 9).unwrap();
    let mut shape = Shape::new(ShapeKind::Rectangle, 0, 0, 9, 9, ShapeStyle::Fill(RED));
    shape.rendering.fill_pattern = FillPattern::Cross;
    shape.rendering.pattern_color = Color::TRANSPARENT;
    doc.begin_shape(shape).unwrap();
    assert!(doc.has_transparency_fast());
    let before = doc.composite(true);
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false), before);
    assert!(doc.has_transparency_fast());
}
#[test]
fn invalid_widths_fail_without_mutating_the_active_shape() {
    let mut doc = Document::new(48, 48).unwrap();
    let good = rectangle(ShapeStyle::Fill(RED));
    doc.begin_shape(good).unwrap();
    for width in [
        0.,
        -1.,
        0.001,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        65537.,
    ] {
        let invalid = rectangle(ShapeStyle::Outline { color: RED, width });
        assert_eq!(doc.adjust_shape(invalid), Err(Error::InvalidShape));
        assert_eq!(doc.active_shape(), Some(good));
    }
}
#[test]
fn raster_coverage_is_conserved_when_a_solid_rectangle_rotates() {
    for angle in [1, 17, 45, 89, 90, 137] {
        let mut shape = rectangle(ShapeStyle::Fill(RED));
        shape.rotation_degrees = angle;
        let pixels = render(shape);
        let area = pixels.iter().map(|p| f64::from(p.a) / 255.).sum::<f64>();
        assert!((area - 32. * 24.).abs() < 1., "angle {angle}: area {area}");
    }
}

#[test]
fn unused_line_settings_do_not_disable_constant_size_huge_fills() {
    let size = hoshi_core::MAX_DIMENSION;
    let mut doc = Document::new(size, size).unwrap();
    let mut shape = Shape::new(
        ShapeKind::Rectangle,
        0,
        0,
        size,
        size,
        ShapeStyle::Fill(RED),
    );
    shape.rendering.line_style = LineStyle::DashDotDot;
    doc.begin_shape(shape).unwrap();
    doc.commit_shape().unwrap();
    assert_eq!(doc.layers()[0].pixels().allocated_bytes(), 0);
    assert_eq!(doc.composite_pixel(size / 2, size / 2, false), RED);
}

#[test]
fn unused_style_settings_never_change_pixel_coverage() {
    let mut outline = rectangle(ShapeStyle::Outline {
        color: RED,
        width: 0.01,
    });
    let expected = render(outline);
    outline.rendering.fill_pattern = FillPattern::Cross;
    assert_eq!(
        render(outline),
        expected,
        "unused hatches must not erase thin outlines"
    );
    let mut fill = rectangle(ShapeStyle::Fill(RED));
    fill.rotation_degrees = 27;
    let expected = render(fill);
    fill.rendering.line_style = LineStyle::Dash;
    assert_eq!(
        render(fill),
        expected,
        "unused line styles must not change fill antialiasing"
    );
}
#[test]
fn equal_pattern_colors_keep_huge_fills_uniform() {
    let size = hoshi_core::MAX_DIMENSION;
    let mut doc = Document::new(size, size).unwrap();
    let mut shape = Shape::new(
        ShapeKind::Rectangle,
        0,
        0,
        size,
        size,
        ShapeStyle::Fill(RED),
    );
    shape.rendering.fill_pattern = FillPattern::Cross;
    shape.rendering.pattern_color = RED;
    doc.begin_shape(shape).unwrap();
    doc.commit_shape().unwrap();
    assert_eq!(doc.layers()[0].pixels().allocated_bytes(), 0);
}

#[test]
fn matching_fill_and_outline_colors_do_not_change_coverage_with_dash_style() {
    let mut shape = rectangle(ShapeStyle::Both {
        fill: RED,
        outline: RED,
        width: 2.25,
    });
    shape.rotation_degrees = 27;
    let expected = render(shape);
    shape.rendering.line_style = LineStyle::DashDot;
    assert_eq!(render(shape), expected);
}

#[test]
fn thick_ellipse_dash_count_uses_the_stroke_centerline() {
    let width = 8.;
    let (rx, ry) = (32. - width / 2., 20. - width / 2.);
    let mut shape = Shape::new(
        ShapeKind::Ellipse,
        8,
        8,
        64,
        40,
        ShapeStyle::Outline { color: RED, width },
    );
    shape.rendering.line_style = LineStyle::Dash;
    shape.rendering.antialias = false;
    let mut doc = Document::new(80, 56).unwrap();
    doc.begin_shape(shape).unwrap();
    let pixels = doc.composite(true);
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false), pixels);

    let steps = 4096;
    let point = |i| {
        let angle = i as f64 * std::f64::consts::TAU / steps as f64;
        (40. + rx * angle.sin(), 28. - ry * angle.cos())
    };
    let painted = |i| {
        let (x, y) = point(i);
        pixels[y.floor() as usize * 80 + x.floor() as usize].a > 0
    };
    let perimeter = (0..steps)
        .map(|i| {
            let (x, y) = point(i);
            let (next_x, next_y) = point(i + 1);
            (next_x - x).hypot(next_y - y)
        })
        .sum::<f64>();
    // Dash repeats 3w on / 1w off. The last partial dash joins the first
    // across the closed path's seam, so only complete cycles start new runs.
    let expected = (perimeter / (4. * width)).floor() as usize;
    let runs = (0..steps)
        .filter(|&i| painted(i) && !painted((i + steps - 1) % steps))
        .count();
    assert_eq!(runs, expected, "centerline perimeter {perimeter}");
}

fn fingerprint(pixels: &[Color]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for pixel in pixels {
        for byte in [pixel.r, pixel.g, pixel.b, pixel.a] {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    hash
}

/// Protects rectangles in every line style and solid ellipses, with fill,
/// outline and both, fractional and thick widths, 0° and 27° rotation, and
/// antialiasing on and off. Update these hashes only when a PR intentionally
/// changes those pixels; its body must explain the change and link the issue.
/// To regenerate, run `cargo test -p hoshi-core --locked
/// rectangle_and_solid_ellipse_rendering_remain_byte_identical` and copy the
/// actual Rust array printed by the failing assertion.
#[test]
fn rectangle_and_solid_ellipse_rendering_remain_byte_identical() {
    let cases = [
        (ShapeKind::Rectangle, LineStyle::Solid),
        (ShapeKind::Rectangle, LineStyle::Dash),
        (ShapeKind::Rectangle, LineStyle::Dot),
        (ShapeKind::Rectangle, LineStyle::DashDot),
        (ShapeKind::Rectangle, LineStyle::DashDotDot),
        (ShapeKind::Ellipse, LineStyle::Solid),
    ];
    let actual: Vec<_> = cases
        .into_iter()
        .map(|(kind, line_style)| {
            let mut pixels = Vec::new();
            for width in [2.75, 8.] {
                for style in [
                    ShapeStyle::Fill(BLUE),
                    ShapeStyle::Outline { color: RED, width },
                    ShapeStyle::Both {
                        fill: BLUE,
                        outline: RED,
                        width,
                    },
                ] {
                    for rotation in [0, 27] {
                        for antialias in [false, true] {
                            let mut shape = rectangle(style);
                            shape.kind = kind;
                            shape.rendering.line_style = line_style;
                            shape.rotation_degrees = rotation;
                            shape.rendering.antialias = antialias;
                            pixels.extend(render(shape));
                        }
                    }
                }
            }
            fingerprint(&pixels)
        })
        .collect();
    // Fingerprints captured from main before the ellipse dash-centerline fix.
    assert_eq!(
        actual,
        [
            9429211239380135253,
            13972128942793766380,
            9503033119333196172,
            18408558443046301532,
            5384846963200107273,
            1307527761561294205,
        ],
        "actual fingerprints: {actual:?}"
    );
}

/// Protects dashed ellipses in every dash style, with outline and both,
/// fractional and collapsed centerline widths, 0° and 27° rotation, and
/// antialiasing on and off. Update these hashes only when a PR intentionally
/// changes those pixels; its body must explain the change and link the issue.
/// To regenerate, run `cargo test -p hoshi-core --locked
/// dashed_ellipse_rendering_remains_byte_identical` and copy the actual Rust
/// array printed by the failing assertion.
#[test]
fn dashed_ellipse_rendering_remains_byte_identical() {
    let actual: Vec<_> = [
        LineStyle::Dash,
        LineStyle::Dot,
        LineStyle::DashDot,
        LineStyle::DashDotDot,
    ]
    .into_iter()
    .map(|line_style| {
        let mut pixels = Vec::new();
        for width in [2.75, 8., 24., 32.] {
            for style in [
                ShapeStyle::Outline { color: RED, width },
                ShapeStyle::Both {
                    fill: BLUE,
                    outline: RED,
                    width,
                },
            ] {
                for rotation in [0, 27] {
                    for antialias in [false, true] {
                        let mut shape = rectangle(style);
                        shape.kind = ShapeKind::Ellipse;
                        // 40x24 exposes the fallback; at 32x24 it does not affect output.
                        if width == 24. {
                            shape.width = 40;
                        }
                        shape.rendering.line_style = line_style;
                        shape.rotation_degrees = rotation;
                        shape.rendering.antialias = antialias;
                        pixels.extend(render(shape));
                    }
                }
            }
        }
        fingerprint(&pixels)
    })
    .collect();
    assert_eq!(
        actual,
        // Fingerprints captured from main commit df1aeba06fa6f143ceb9d40dfc8f4bb2e3ac4c5d.
        [
            2398738346836043759,
            10067259991201750647,
            576268918866072041,
            3683496273523748462,
        ],
        "actual fingerprints: {actual:?}"
    );
}

#[test]
fn ellipse_dash_angle_remains_finite_when_the_centerline_collapses() {
    for width in [41., 65., 80.] {
        let mut shape = Shape::new(
            ShapeKind::Ellipse,
            8,
            8,
            65,
            41,
            ShapeStyle::Outline { color: RED, width },
        );
        shape.rendering.line_style = LineStyle::Dash;
        shape.rendering.antialias = false;
        let mut doc = Document::new(80, 64).unwrap();
        doc.begin_shape(shape).unwrap();
        let dashed = doc.composite(true);
        // One or both centerline radii are zero, and the entire degenerate
        // perimeter fits in the first 3w painted interval. No gap is expected,
        // including the pixel exactly at the ellipse center (40.5, 28.5).
        assert_eq!(doc.composite_pixel(40, 28, true), RED);
        shape.rendering.line_style = LineStyle::Solid;
        doc.adjust_shape(shape).unwrap();
        assert_eq!(doc.composite(true), dashed, "width {width}");
    }
}

fn assert_live_edit_bounds(doc: &Document, changes_expected: bool) {
    let bounds = doc.live_edit_bounds();
    if let Some((left, top, width, height)) = bounds {
        assert!(width > 0 && height > 0);
        assert!(left + width <= doc.width() && top + height <= doc.height());
    }
    let mut changed = false;
    for y in 0..doc.height() {
        for x in 0..doc.width() {
            if doc.composite_pixel(x, y, true) != doc.composite_pixel(x, y, false) {
                changed = true;
                assert!(
                    bounds.is_some_and(|(left, top, width, height)| {
                        (left..left + width).contains(&x) && (top..top + height).contains(&y)
                    }),
                    "changed pixel ({x}, {y}) outside {bounds:?}"
                );
            }
        }
    }
    assert_eq!(changed, changes_expected);
}

fn select_rectangle(doc: &mut Document, x: f64, y: f64, width: f64, height: f64) {
    doc.select(
        SelectionArea::Rectangle {
            x,
            y,
            width,
            height,
        },
        SelectionMode::Replace,
    )
    .unwrap();
}

#[test]
fn live_edit_bounds_cover_rotated_shapes_at_canvas_edges() {
    let mut doc = Document::new(48, 48).unwrap();
    assert_eq!(doc.live_edit_bounds(), None);
    let mut shape = rectangle(ShapeStyle::Outline {
        color: RED,
        width: 1.25,
    });
    shape.rotation_degrees = 30;
    shape.x = -5;
    doc.begin_shape(shape).unwrap();
    assert_live_edit_bounds(&doc, true);
    assert_eq!(doc.live_edit_bounds().unwrap().0, 0);

    shape.kind = ShapeKind::Ellipse;
    shape.style = ShapeStyle::Fill(BLUE);
    shape.x = 25;
    doc.adjust_shape(shape).unwrap();
    assert_live_edit_bounds(&doc, true);
    let (left, _, width, _) = doc.live_edit_bounds().unwrap();
    assert_eq!(left + width, doc.width());

    shape.x = -40;
    doc.adjust_shape(shape).unwrap();
    assert_live_edit_bounds(&doc, false);
    assert_eq!(doc.live_edit_bounds(), None);
}

#[test]
fn live_edit_bounds_intersect_the_shape_selection_clip() {
    let mut doc = Document::new(48, 48).unwrap();
    select_rectangle(&mut doc, 12., 12., 6., 5.);
    let mut shape = rectangle(ShapeStyle::Fill(RED));
    doc.begin_shape(shape).unwrap();
    assert_live_edit_bounds(&doc, true);
    assert_eq!(doc.live_edit_bounds(), Some((12, 12, 6, 5)));

    shape.y = 21;
    doc.adjust_shape(shape).unwrap();
    assert_live_edit_bounds(&doc, false);
    assert_eq!(doc.live_edit_bounds(), None);
}

#[test]
fn live_edit_bounds_cover_brush_and_eraser_strokes() {
    let pixels = PixelStore::new(48, 48, BLUE);
    let mut doc = Document::from_pixels(48, 48, 96., pixels).unwrap();
    for blend in [StrokeBlend::Paint(RED), StrokeBlend::Erase] {
        if blend == StrokeBlend::Erase {
            select_rectangle(&mut doc, 10., 9., 7., 6.);
        }
        let style = StrokeStyle {
            tip: BrushTip::new(5., true).unwrap(),
            blend,
        };
        doc.begin_stroke(style, Point::new(60., 12.)).unwrap();
        assert_eq!(doc.live_edit_bounds(), None);
        for (x, y) in [(28., 12.), (14., 12.), (8., 12.)] {
            doc.extend_stroke(Point::new(x, y)).unwrap();
        }
        assert_live_edit_bounds(&doc, true);
        if blend == StrokeBlend::Erase {
            assert_eq!(doc.live_edit_bounds(), Some((10, 9, 7, 6)));
        }
        doc.cancel_stroke();
    }
}

#[test]
fn live_edit_bounds_cover_both_move_pixels_placements() {
    let mut pixels = PixelStore::new(48, 48, Color::TRANSPARENT);
    for x in 4..12 {
        pixels.set(x, 8, RED).unwrap();
    }
    let mut doc = Document::from_pixels(48, 48, 96., pixels).unwrap();
    select_rectangle(&mut doc, 4., 8., 8., 1.);
    doc.move_pixels(12., 8., true).unwrap();
    assert_eq!(doc.live_edit_bounds(), None);

    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag(14., 7.).unwrap();
    assert_eq!(doc.live_edit_bounds(), Some((16, 16, 22, 8)));
    assert_live_edit_bounds(&doc, true);

    doc.update_pixel_drag_transform(Affine::rotate_about(Point::new(20., 16.5), 30.))
        .unwrap();
    assert_live_edit_bounds(&doc, true);
}

#[test]
fn live_edit_bounds_cover_the_cut_origin_when_dragging_off_canvas() {
    let pixels = PixelStore::new(48, 48, BLUE);
    let mut doc = Document::from_pixels(48, 48, 96., pixels).unwrap();
    select_rectangle(&mut doc, 4., 8., 8., 1.);

    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag(60., 0.).unwrap();
    assert_eq!(doc.live_edit_bounds(), Some((4, 8, 8, 1)));
    assert_live_edit_bounds(&doc, true);
}

fn check_shape_preview(mut doc: Document, shape: Shape) {
    doc.begin_shape(shape).unwrap();
    // The full composite samples every pixel independently of the shortcuts.
    // With one normal layer at full opacity it also gives the expected layer.
    let preview = doc.composite(true);
    assert_eq!(
        doc.has_transparency_fast(),
        preview.iter().any(|p| p.a < 255),
        "{shape:?}"
    );
    doc.commit_shape().unwrap();
    for (i, expected) in preview.into_iter().enumerate() {
        let x = i as u32 % doc.width();
        let y = i as u32 / doc.width();
        assert_eq!(
            doc.layers()[0].pixels().get(x, y),
            expected,
            "({x},{y}) {shape:?}"
        );
    }
}

#[test]
fn shape_shortcuts_match_full_preview() {
    for color in [RED, Color::rgba(240, 30, 20, 128)] {
        for style in [
            ShapeStyle::Fill(color),
            ShapeStyle::Outline { color, width: 1. },
            ShapeStyle::Outline { color, width: 5. },
            ShapeStyle::Both {
                fill: color,
                outline: color,
                width: 1.,
            },
            ShapeStyle::Both {
                fill: color,
                outline: BLUE,
                width: 1.,
            },
        ] {
            for pattern in [
                FillPattern::Solid,
                FillPattern::Horizontal,
                FillPattern::Vertical,
                FillPattern::ForwardDiagonal,
                FillPattern::BackwardDiagonal,
                FillPattern::Cross,
                FillPattern::DiagonalCross,
                FillPattern::Checkerboard,
            ] {
                for line in [
                    LineStyle::Solid,
                    LineStyle::Dash,
                    LineStyle::Dot,
                    LineStyle::DashDot,
                    LineStyle::DashDotDot,
                ] {
                    for angle in [0, 30] {
                        let mut shape = Shape::new(ShapeKind::Rectangle, 0, 0, 10, 10, style);
                        shape.rotation_degrees = angle;
                        shape.rendering.fill_pattern = pattern;
                        shape.rendering.pattern_color = Color::TRANSPARENT;
                        shape.rendering.line_style = line;
                        check_shape_preview(Document::new(10, 10).unwrap(), shape);
                    }
                }
            }
        }
    }
}

#[test]
fn transparency_without_edit_and_with_clipped_preview_matches_scan() {
    let mut doc = Document::new(10, 10).unwrap();
    for width in [9, 10] {
        assert_eq!(
            doc.has_transparency_fast(),
            doc.composite(true).iter().any(|p| p.a < 255)
        );
        doc.begin_shape(Shape::new(
            ShapeKind::Rectangle,
            0,
            0,
            width,
            10,
            ShapeStyle::Fill(RED),
        ))
        .unwrap();
        doc.commit_shape().unwrap();
    }
    assert_eq!(
        doc.has_transparency_fast(),
        doc.composite(true).iter().any(|p| p.a < 255)
    );
    let mut doc = Document::new(10, 10).unwrap();
    doc.select_all().unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 3.,
            y: 3.,
            width: 4.,
            height: 4.,
        },
        SelectionMode::Subtract,
    )
    .unwrap();
    check_shape_preview(
        doc,
        Shape::new(ShapeKind::Rectangle, 0, 0, 10, 10, ShapeStyle::Fill(RED)),
    );
}

#[test]
fn opaque_corners_do_not_guarantee_an_opaque_interior() {
    let mut shape = Shape::new(
        ShapeKind::Rectangle,
        -2,
        0,
        16,
        16,
        ShapeStyle::Both {
            fill: RED,
            outline: BLUE,
            width: 1.,
        },
    );
    shape.rendering.line_style = LineStyle::Dash;
    check_shape_preview(Document::new(9, 9).unwrap(), shape);
}

#[test]
fn rotated_fill_checks_each_corner() {
    for x in [-5, -1] {
        for y in [-5, -1] {
            let mut shape = Shape::new(ShapeKind::Rectangle, x, y, 16, 16, ShapeStyle::Fill(RED));
            shape.rotation_degrees = 30;
            check_shape_preview(Document::new(10, 10).unwrap(), shape);
        }
    }
}

fn rounded_rectangle(style: ShapeStyle) -> Shape {
    let mut shape = Shape::new(ShapeKind::RoundedRectangle, 0, 0, 20, 12, style);
    shape.corner_radius = 4.0;
    shape
}

#[test]
fn rounded_rectangle_fill_clips_all_four_corners() {
    let pixels = render(rounded_rectangle(ShapeStyle::Fill(RED)));
    // Each corner pixel is at least 3 units away on both axes from its
    // arc center, so even its closest point has 3² + 3² > 4².
    for y in [0, 11] {
        for x in [0, 19] {
            assert_eq!(pixels[y * 48 + x], Color::TRANSPARENT);
        }
    }
    // All samples lie in the full-height strip x=4..16 or full-width strip y=4..8.
    for (x, y) in [(10, 0), (10, 11), (0, 6), (19, 6), (10, 6)] {
        assert_eq!(pixels[y * 48 + x], RED);
    }
}

#[test]
fn huge_rounded_outlines_fit_the_default_budget() {
    let size = 32_768;
    assert_eq!(hoshi_core::memory_budget(), 1 << 30);
    for radius in [0., 64.] {
        let mut doc = Document::new(size, size).unwrap();
        let mut shape = Shape::new(
            ShapeKind::RoundedRectangle,
            0,
            0,
            size,
            size,
            ShapeStyle::Outline {
                color: RED,
                width: 1.,
            },
        );
        shape.corner_radius = radius;
        doc.begin_shape(shape).unwrap();
        assert!(doc.commit_shape().unwrap());
        assert_eq!(doc.composite_pixel(0, size / 2, false), RED);
        assert_eq!(
            doc.composite_pixel(size / 2, size / 2, false),
            Color::TRANSPARENT
        );
    }
}

#[test]
fn rounded_outline_strips_match_full_preview() {
    for (radius, rotation, width) in [(0., 0, 1.), (64., 0, 1.), (145.5, 90, 2.5), (500., 180, 1.)]
    {
        let mut shape = Shape::new(
            ShapeKind::RoundedRectangle,
            -11,
            7,
            351,
            320,
            ShapeStyle::Outline {
                color: Color { a: 128, ..RED },
                width,
            },
        );
        shape.corner_radius = radius;
        shape.rotation_degrees = rotation;
        check_shape_preview(Document::new(350, 335).unwrap(), shape);
    }
}

#[test]
fn rounded_rectangle_zero_radius_matches_rotated_rectangle() {
    for style in [
        ShapeStyle::Fill(RED),
        ShapeStyle::Outline {
            color: BLUE,
            width: 1.5,
        },
        ShapeStyle::Both {
            fill: RED,
            outline: BLUE,
            width: 1.5,
        },
    ] {
        let mut shape = rectangle(style);
        shape.rotation_degrees = 30;
        let expected = render(shape);
        shape.kind = ShapeKind::RoundedRectangle;
        assert_eq!(render(shape), expected);
    }
}

#[test]
fn rounded_rectangle_clamps_to_a_circle() {
    let mut shape = Shape::new(
        ShapeKind::RoundedRectangle,
        8,
        8,
        10,
        10,
        ShapeStyle::Fill(RED),
    );
    shape.corner_radius = 50.0;
    let pixels = render(shape);
    shape.kind = ShapeKind::Ellipse;
    assert_eq!(pixels, render(shape));
}

#[test]
fn rounded_rectangle_inner_arc_shrinks_by_outline_width() {
    let outline = render(rounded_rectangle(ShapeStyle::Outline {
        color: BLUE,
        width: 2.0,
    }));
    let both = render(rounded_rectangle(ShapeStyle::Both {
        fill: RED,
        outline: BLUE,
        width: 2.0,
    }));
    // The inner arc stays centered at (4,4) with radius 2. In pixel (2,2),
    // offsets in eighths are 9,11,13,15 on each axis. Exactly 3+2+1+0
    // samples satisfy dx² + dy² <= 16², leaving 10/16 blue outline.
    let corner = 2 * 48 + 2;
    assert_eq!(outline[corner], Color { a: 159, ..BLUE });
    assert_eq!(both[corner], Color::rgba(96, 36, 145, 255));
    assert_eq!(outline[3 * 48 + 3], Color::TRANSPARENT);
    assert_eq!(both[3 * 48 + 3], RED);
}

#[test]
fn rounded_rectangle_commits_one_undoable_step() {
    let mut doc = Document::new(20, 12).unwrap();
    let before = doc.composite(false);
    let steps = doc.history_steps().len();
    doc.begin_shape(rounded_rectangle(ShapeStyle::Fill(RED)))
        .unwrap();
    assert!(doc.commit_shape().unwrap());
    assert_eq!(doc.history_steps().len(), steps + 1);
    assert_eq!(
        doc.history_steps()[steps].label,
        hoshi_core::HistoryLabel::RoundedRectangle
    );
    doc.undo().unwrap();
    assert_eq!(doc.composite(false), before);
}

#[test]
fn invalid_rounded_rectangle_radius_preserves_document_and_preview() {
    let mut doc = Document::new(20, 12).unwrap();
    let valid = rounded_rectangle(ShapeStyle::Fill(RED));
    doc.begin_shape(valid).unwrap();
    let before = doc.composite(false);
    let history = doc.history_steps();
    for corner_radius in [-1.0, f64::NAN, f64::INFINITY] {
        let invalid = Shape {
            corner_radius,
            ..valid
        };
        assert_eq!(doc.begin_shape(invalid), Err(Error::InvalidShape));
        assert_eq!(doc.adjust_shape(invalid), Err(Error::InvalidShape));
        assert_eq!(doc.active_shape(), Some(valid));
        assert_eq!(doc.composite(false), before);
        assert_eq!(doc.history_steps(), history);
    }
}

const POLYGON_KINDS: [ShapeKind; 5] = [
    ShapeKind::Diamond,
    ShapeKind::Trapezoid,
    ShapeKind::Parallelogram,
    ShapeKind::Triangle,
    ShapeKind::RightTriangle,
];

#[test]
fn polygon_fills_match_pixel_center_inequalities() {
    for kind in POLYGON_KINDS {
        let mut shape = Shape::new(kind, 8, 8, 8, 6, ShapeStyle::Fill(RED));
        shape.rendering.antialias = false;
        for (i, pixel) in render(shape).into_iter().enumerate() {
            // Twice the local pixel centers, in a 16 by 12 box.
            let x = 2 * (i as i32 % 48 - 8) + 1;
            let y = 2 * (i as i32 / 48 - 8) + 1;
            let inside = (0..16).contains(&x)
                && (0..12).contains(&y)
                && match kind {
                    ShapeKind::Diamond => 3 * (x - 8).abs() + 4 * (y - 6).abs() <= 24,
                    ShapeKind::Trapezoid => 3 * (x - 8).abs() <= 12 + y,
                    ShapeKind::Parallelogram => (12..=48).contains(&(3 * x + y)),
                    ShapeKind::Triangle => 3 * (x - 8).abs() <= 2 * y,
                    ShapeKind::RightTriangle => 3 * x <= 4 * y,
                    _ => unreachable!(),
                };
            assert_eq!(
                pixel,
                if inside { RED } else { Color::TRANSPARENT },
                "{kind:?} at {x},{y}"
            );
        }
    }
}

#[test]
fn diamond_outline_reaches_all_tips_and_leaves_center_clear() {
    let pixels = render(Shape::new(
        ShapeKind::Diamond,
        0,
        0,
        9,
        9,
        ShapeStyle::Outline {
            color: RED,
            width: 1.,
        },
    ));
    assert_eq!(pixels[4 * 48 + 4].a, 0);
    for (x, y) in [(4, 0), (8, 4), (4, 8), (0, 4)] {
        assert!(pixels[y * 48 + x].a > 0);
    }
}

#[test]
fn right_triangle_mirrors_and_preserves_coverage_on_quarter_turn() {
    let mut shape = Shape::new(
        ShapeKind::RightTriangle,
        8,
        12,
        32,
        24,
        ShapeStyle::Fill(RED),
    );
    let original = render(shape);
    shape.flip_horizontal = true;
    let mirrored = render(shape);
    for (row, flipped) in original
        .as_chunks::<48>()
        .0
        .iter()
        .zip(mirrored.as_chunks::<48>().0)
    {
        assert!(row.iter().eq(flipped.iter().rev()));
    }
    shape.flip_horizontal = false;
    shape.rotation_degrees = 90;
    let coverage = |pixels: &[Color]| pixels.iter().map(|p| u32::from(p.a)).sum::<u32>();
    let total = coverage(&original);
    assert!(total.abs_diff(coverage(&render(shape))) * 100 <= total);
}

#[test]
fn hard_triangle_outline_includes_mirrored_half_pixel_centers() {
    let mut shape = Shape::new(
        ShapeKind::Triangle,
        0,
        0,
        60,
        40,
        ShapeStyle::Outline {
            color: RED,
            width: 0.5,
        },
    );
    shape.rendering.antialias = false;
    let mut doc = Document::new(60, 40).unwrap();
    doc.begin_shape(shape).unwrap();
    doc.commit_shape().unwrap();
    let pixels = doc.composite(false);
    for (y, row) in pixels.as_chunks::<60>().0.iter().enumerate() {
        for x in 0..30 {
            assert_eq!(row[x], row[59 - x], "mirror mismatch at {x},{y}");
        }
    }
    // The center at (29.5, 1.5) lies exactly half a pixel inside the left edge.
    assert_eq!(pixels[60 + 29], RED);
}

#[test]
fn triangle_dashes_follow_the_solid_inside_band() {
    let mut shape = Shape::new(
        ShapeKind::Triangle,
        0,
        0,
        30,
        20,
        ShapeStyle::Outline {
            color: RED,
            width: 1.,
        },
    );
    shape.rendering.antialias = false;
    let solid = render(shape);
    shape.rendering.line_style = LineStyle::Dash;
    let dashed = render(shape);
    let mut gaps = 0;
    for (i, pixel) in solid.iter().enumerate() {
        // Slopes ±4/3 make the perpendicular distance to the closer side
        // (3y - 4|x - 15|) / 5. The base runs clockwise from right to left.
        let x = i as f64 % 48. + 0.5;
        let y = (i / 48) as f64 + 0.5;
        let side = (3. * y - 4. * (x - 15.).abs()) / 5.;
        let base = 20. - y;
        let distance = side.min(base);
        assert_eq!(pixel.a != 0, (0.0..=1.).contains(&distance));
        if dashed[i].a != 0 {
            assert_eq!(*pixel, RED);
        } else if pixel.a != 0 {
            gaps += 1;
        }
        if base == 0.5 && side > base {
            assert_eq!(dashed[i].a != 0, (25. + 30. - x) % 4. < 3.);
        }
    }
    assert!(gaps > 0);
}

#[test]
fn wide_polygon_outlines_consume_the_fill() {
    for kind in POLYGON_KINDS {
        let mut shape = Shape::new(kind, 8, 8, 24, 16, ShapeStyle::Fill(RED));
        let filled = render(shape);
        shape.style = ShapeStyle::Outline {
            color: RED,
            width: 8.,
        };
        assert_eq!(render(shape), filled, "{kind:?}");
    }
}

#[test]
fn rotated_polygon_pattern_supersamples_even_far_from_the_edges() {
    let mut shape = Shape::new(ShapeKind::Diamond, 8, 8, 32, 32, ShapeStyle::Fill(RED));
    shape.rotation_degrees = 45;
    shape.rendering.fill_pattern = FillPattern::Vertical;
    shape.rendering.pattern_color = Color::TRANSPARENT;
    // Local x is 16 + (dx + dy) / sqrt(2). Three of the sixteen samples
    // cross into column 17, beyond the foreground stripe.
    assert_eq!(render(shape)[24 * 48 + 24], Color { a: 207, ..RED });
}

#[test]
fn polygon_commits_record_one_named_step() {
    use hoshi_core::HistoryLabel;
    for (kind, label) in [
        (ShapeKind::Diamond, HistoryLabel::Diamond),
        (ShapeKind::Trapezoid, HistoryLabel::Trapezoid),
        (ShapeKind::Parallelogram, HistoryLabel::Parallelogram),
        (ShapeKind::Triangle, HistoryLabel::Triangle),
        (ShapeKind::RightTriangle, HistoryLabel::RightTriangle),
        (ShapeKind::Pentagon, HistoryLabel::Pentagon),
        (ShapeKind::Hexagon, HistoryLabel::Hexagon),
        (ShapeKind::Heptagon, HistoryLabel::Heptagon),
        (ShapeKind::Octagon, HistoryLabel::Octagon),
        (ShapeKind::ThreePointStar, HistoryLabel::ThreePointStar),
        (ShapeKind::FourPointStar, HistoryLabel::FourPointStar),
        (ShapeKind::FivePointStar, HistoryLabel::FivePointStar),
        (ShapeKind::SixPointStar, HistoryLabel::SixPointStar),
        (ShapeKind::Arrow, HistoryLabel::Arrow),
        (ShapeKind::NotchedArrow, HistoryLabel::NotchedArrow),
        (ShapeKind::PentagonArrow, HistoryLabel::PentagonArrow),
        (ShapeKind::ChevronArrow, HistoryLabel::ChevronArrow),
    ] {
        let mut doc = Document::new(16, 16).unwrap();
        doc.begin_shape(Shape::new(kind, 0, 0, 16, 16, ShapeStyle::Fill(RED)))
            .unwrap();
        doc.commit_shape().unwrap();
        assert_eq!(doc.undo_len(), 1);
        assert_eq!(doc.history_steps().last().unwrap().label, label);
        match kind {
            ShapeKind::NotchedArrow => assert_eq!(doc.composite(false)[8 * 16].a, 0),
            ShapeKind::Arrow => assert_eq!(doc.composite(false)[8 * 16].a, 255),
            ShapeKind::PentagonArrow => assert_eq!(doc.composite(false)[0].a, 255),
            _ => {}
        }
    }
}

#[test]
fn opaque_star_corners_leave_the_notch_transparent() {
    // Crop across the two lower arms, with the notch entering the bottom row.
    let mut doc = Document::new(24, 4).unwrap();
    let mut shape = Shape::new(
        ShapeKind::ThreePointStar,
        -8,
        -34,
        40,
        40,
        ShapeStyle::Fill(RED),
    );
    shape.rendering.antialias = false;
    doc.begin_shape(shape).unwrap();
    let preview = doc.composite(true);
    for i in [0, 23, 3 * 24, 4 * 24 - 1] {
        assert_eq!(preview[i], RED);
    }
    let notch = 3 * 24 + 12;
    assert_eq!(preview[notch], Color::TRANSPARENT);
    assert!(doc.has_transparency_fast());
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false)[notch], Color::TRANSPARENT);
    assert!(doc.has_transparency_fast());
}

#[test]
fn hard_hexagon_fill_matches_pixel_centers() {
    let mut shape = Shape::new(ShapeKind::Hexagon, 8, 8, 12, 10, ShapeStyle::Fill(RED));
    shape.rendering.antialias = false;
    for (i, pixel) in render(shape).into_iter().enumerate() {
        let x = (i % 48) as f64 + 0.5 - 8.;
        let y = (i / 48) as f64 + 0.5 - 8.;
        // Each slanted side cuts three pixels off the width over five rows.
        let inside = (0.0..=10.).contains(&y) && 5. * (x - 6.).abs() + 3. * (y - 5.).abs() <= 30.;
        assert_eq!(
            pixel,
            if inside { RED } else { Color::TRANSPARENT },
            "{x},{y}"
        );
    }
}

#[test]
fn dashed_five_point_star_has_gaps_and_stays_inside() {
    let mut shape = Shape::new(
        ShapeKind::FivePointStar,
        4,
        4,
        40,
        40,
        ShapeStyle::Fill(RED),
    );
    shape.rendering.antialias = false;
    let filled = render(shape);
    shape.style = ShapeStyle::Outline {
        color: RED,
        width: 2.,
    };
    let solid = render(shape);
    shape.rendering.line_style = LineStyle::Dash;
    let dashed = render(shape);
    assert!(dashed.contains(&RED));
    assert!(
        solid
            .iter()
            .zip(&dashed)
            .any(|(&s, &d)| s == RED && d == Color::TRANSPARENT)
    );
    for (i, pixel) in dashed.iter().enumerate() {
        if pixel.a != 0 {
            assert_eq!(solid[i], RED);
            assert_eq!(filled[i], RED);
        }
    }
}

#[test]
fn opaque_chevron_corners_leave_the_notch_transparent() {
    let mut doc = Document::new(50, 60).unwrap();
    let shape = Shape::new(
        ShapeKind::ChevronArrow,
        -15,
        -20,
        100,
        100,
        ShapeStyle::Fill(RED),
    );
    doc.begin_shape(shape).unwrap();
    let preview = doc.composite(true);
    for corner in [0, 49, 59 * 50, 60 * 50 - 1] {
        assert_eq!(preview[corner], RED);
    }
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false)[30 * 50], Color::TRANSPARENT);
    assert!(doc.has_transparency_fast());
}

#[test]
fn hard_arrow_fill_matches_pixel_centers() {
    let mut shape = Shape::new(ShapeKind::Arrow, 14, 19, 20, 10, ShapeStyle::Fill(RED));
    shape.rendering.antialias = false;
    for (i, pixel) in render(shape).into_iter().enumerate() {
        let x = (i % 48) as f64 + 0.5 - 14.;
        let y = (i / 48) as f64 + 0.5 - 19.;
        // Include centers on the shaft edges. The head narrows by five
        // pixels on either side over its eight-pixel length.
        let shaft = (0.0..=12.).contains(&x) && (2.5..=7.5).contains(&y);
        let head = x >= 12. && 8. * (y - 5.).abs() <= 5. * (20. - x);
        assert_eq!(
            pixel,
            if shaft || head {
                RED
            } else {
                Color::TRANSPARENT
            },
            "{x},{y}"
        );
    }
}

#[test]
fn horizontally_flipped_arrow_mirrors_every_pixel() {
    let mut shape = Shape::new(ShapeKind::Arrow, 14, 19, 20, 10, ShapeStyle::Fill(RED));
    let original = render(shape);
    shape.flip_horizontal = true;
    let flipped = render(shape);
    for (row, mirror) in original
        .as_chunks::<48>()
        .0
        .iter()
        .zip(flipped.as_chunks::<48>().0)
    {
        assert!(row.iter().eq(mirror.iter().rev()));
    }
}
