use hoshi_controller::{
    Color, Controller, EditCursor, FillPattern, HistoryLabel, InputModifiers, PointerButton, Tool,
};
use hoshi_core::{BrushTip, Pressure, StrokeBlend, StrokeStyle, TipShape, geometry::Point};

fn painter(tool: Tool) -> Controller {
    let mut c = Controller::new(32, 32).unwrap();
    c.set_tool(tool).unwrap();
    c.set_antialiasing(false).unwrap();
    c.set_brush_width(3.).unwrap();
    c
}

fn drag(c: &mut Controller) {
    c.pointer_down(4.5, 8.5).unwrap();
    for x in [8.5, 12.5, 20.5] {
        c.pointer_move(x, 8.5).unwrap();
    }
}

#[test]
fn stroke_preview_is_isolated_and_release_records_one_brush_entry() {
    let mut c = painter(Tool::Brush);
    drag(&mut c);
    assert_eq!(
        c.document().layers()[0].pixels().get(12, 8),
        Color::TRANSPARENT
    );
    assert_eq!(c.composite()[8 * 32 + 12], c.primary_color());
    assert_eq!(c.document().undo_len(), 0);
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(c.history_steps().last().unwrap().label, HistoryLabel::Brush);
    assert!(!c.is_dragging());
}

#[test]
fn outside_drag_keeps_unclipped_segments_and_release_commits() {
    let mut c = painter(Tool::Brush);
    c.pointer_down(4.5, 8.5).unwrap();
    c.pointer_move(1000., 8.5).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(
        c.document().composite(false)[8 * 32 + 31],
        c.primary_color()
    );
    assert_eq!(c.document().undo_len(), 1);
}

#[test]
fn secondary_button_uses_secondary_even_when_primary_is_selected() {
    let mut c = painter(Tool::Brush);
    let red = Color::rgba(255, 0, 0, 255);
    c.set_secondary_color(red).unwrap();
    c.pointer_down_with_button(4.5, 8.5, PointerButton::Secondary)
        .unwrap();
    c.pointer_move(20.5, 8.5).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().composite(false)[8 * 32 + 12], red);
}

#[test]
fn eraser_removes_opaque_background() {
    let mut c = painter(Tool::Eraser);
    c.new_image(32, 32, 96., Color::rgba(255, 255, 255, 255))
        .unwrap();
    c.set_tool(Tool::Eraser).unwrap();
    drag(&mut c);
    c.pointer_up().unwrap();
    assert_eq!(c.document().composite(false)[8 * 32 + 12].a, 0);
    assert_eq!(
        c.history_steps().last().unwrap().label,
        HistoryLabel::Eraser
    );
}

#[test]
fn capture_loss_commits_once_and_resets_drag() {
    let mut c = painter(Tool::Brush);
    drag(&mut c);
    c.cancel_pointer().unwrap();
    c.cancel_pointer().unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(
        c.document().composite(false)[8 * 32 + 12],
        c.primary_color()
    );
    assert!(!c.document().has_active_stroke());
    assert!(!c.is_dragging());
}

#[test]
fn capture_loss_still_discards_shape_gesture() {
    let mut c = painter(Tool::Rectangle);
    c.pointer_down(4., 4.).unwrap();
    c.pointer_move(20., 20.).unwrap();
    c.cancel_pointer().unwrap();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn brush_commits_existing_shape_then_its_own_entry() {
    let mut c = painter(Tool::Rectangle);
    c.pointer_down(4., 4.).unwrap();
    c.pointer_move(20., 20.).unwrap();
    c.pointer_up().unwrap();
    c.set_tool(Tool::Brush).unwrap();
    assert_eq!(c.hover_cursor(4., 4.), EditCursor::Draw);
    assert!(c.document().active_shape().is_some());
    c.pointer_down(24.5, 24.5).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 2);
}

#[test]
fn undo_mid_drag_finishes_then_undoes_stroke() {
    let mut c = painter(Tool::Brush);
    drag(&mut c);
    assert!(c.undo().unwrap());
    assert_eq!(c.document().redo_len(), 1);
    assert!(!c.document().has_active_stroke());
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn width_is_shared_and_invalid_values_leave_it_unchanged() {
    let mut c = painter(Tool::Brush);
    c.set_brush_width(7.).unwrap();
    assert_eq!(c.stroke_width_pixels(), 7.);
    for width in [f64::NAN, f64::INFINITY, -1., 0., 0.5, 2001.] {
        assert!(c.set_brush_width(width).is_err());
        assert_eq!(c.brush_width(), 7.);
    }
    c.set_stroke_width_pixels(9.).unwrap();
    assert_eq!(c.brush_width(), 9.);
}

#[test]
fn dot_diameter_follows_shared_width() {
    for width in [1., 3., 7.] {
        let mut c = painter(Tool::Brush);
        c.set_brush_width(width).unwrap();
        c.pointer_down(16.5, 16.5).unwrap();
        c.pointer_up().unwrap();
        let pixels = c.document().composite(false);
        let diameter = (0..32).filter(|x| pixels[16 * 32 + x].a != 0).count();
        assert_eq!(diameter, width as usize);
    }
}

#[test]
fn tool_switch_commit_and_redo_finish_active_strokes() {
    let mut c = painter(Tool::Brush);
    drag(&mut c);
    c.set_tool(Tool::Pan).unwrap();
    assert_eq!(c.document().undo_len(), 1);
    c.set_tool(Tool::Brush).unwrap();
    c.pointer_down(24.5, 24.5).unwrap();
    assert!(c.commit().unwrap());
    c.pointer_down(28.5, 28.5).unwrap();
    assert!(!c.redo().unwrap());
    assert_eq!(c.document().undo_len(), 3);
    assert!(!c.document().has_active_stroke());
}

#[test]
fn capture_loss_reports_commit_failure_and_resets_drag() {
    // Budget reservations are global: isolate exhaustion from parallel tests.
    crate::support::run_isolated(
        "painting::capture_loss_reports_commit_failure_and_resets_drag",
        || {
            let mut c = painter(Tool::Brush);
            drag(&mut c);
            let reservation = hoshi_core::MemoryReservation::new(
                hoshi_core::memory_budget() - hoshi_core::memory_usage(),
            )
            .unwrap();
            assert_eq!(
                c.cancel_pointer(),
                Err(hoshi_controller::ControllerError::Core(
                    hoshi_core::Error::MemoryLimit
                ))
            );
            drop(reservation);
            assert_eq!(c.document().undo_len(), 0);
            assert!(!c.document().has_active_stroke());
            assert!(!c.is_dragging());
            assert_eq!(
                c.document().layers()[0].pixels().get(12, 8),
                Color::TRANSPARENT
            );
            c.cancel_pointer().unwrap();
            c.pointer_up().unwrap();
            assert_eq!(c.document().undo_len(), 0);
        },
    );
}

#[test]
#[should_panic(expected = "ran no test")]
fn isolation_helper_rejects_a_name_that_matches_no_test() {
    crate::support::run_isolated("no_such_test_in_this_binary", || {
        unreachable!("the parent never runs the body");
    });
}

#[test]
fn brush_settings_default_and_validation() {
    let mut c = Controller::new(32, 32).unwrap();
    let defaults = c.brush_settings();
    assert_eq!(defaults.width.get(), 2.);
    assert_eq!(defaults.shape, TipShape::Round);
    assert_eq!(defaults.hardness.get(), 75);
    assert_eq!(defaults.spacing.get(), 15);
    assert_eq!(defaults.fill, FillPattern::Solid);
    assert!(!defaults.smoothing);

    c.set_brush_hardness(50).unwrap();
    c.set_brush_spacing(300).unwrap();
    c.set_brush_fill(FillPattern::Horizontal);
    c.set_path_smoothing(true);
    let settings = c.brush_settings();
    assert_eq!(settings.hardness.get(), 50);
    assert_eq!(settings.spacing.get(), 300);
    assert_eq!(settings.fill, FillPattern::Horizontal);
    assert!(settings.smoothing);
    assert_eq!(c.settings().fill, FillPattern::Solid);
    assert!(c.set_brush_hardness(101).is_err());
    assert!(c.set_brush_spacing(0).is_err());
    assert!(c.set_brush_spacing(1001).is_err());
    assert_eq!(c.brush_settings(), settings);
    c.set_stroke_width_pixels(8.).unwrap();
    assert_eq!(c.brush_settings().width.get(), 8.);
    assert_eq!(
        c.brush_settings(),
        hoshi_controller::BrushSettings {
            width: c.brush_settings().width,
            ..settings
        }
    );
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn brush_hardness_changes_edge_coverage() {
    let edge_alpha = |hardness| {
        let mut c = painter(Tool::Brush);
        c.set_antialiasing(true).unwrap();
        c.set_brush_width(8.).unwrap();
        c.set_brush_hardness(hardness).unwrap();
        drag(&mut c);
        c.pointer_up().unwrap();
        c.document().composite(false)[11 * 32 + 12].a
    };
    assert!((1..edge_alpha(100)).contains(&edge_alpha(50)));
}

#[test]
fn brush_spacing_leaves_gaps() {
    let mut c = painter(Tool::Brush);
    c.set_brush_spacing(300).unwrap();
    drag(&mut c);
    c.pointer_up().unwrap();
    let pixels = c.document().composite(false);
    for x in [4, 13] {
        assert_eq!(pixels[8 * 32 + x], c.primary_color());
    }
    for x in [8, 18] {
        assert_eq!(pixels[8 * 32 + x], Color::TRANSPARENT);
    }
}

#[test]
fn brush_and_eraser_apply_fill_only_on_pattern_rows() {
    let mut c = painter(Tool::Brush);
    c.set_brush_width(7.).unwrap();
    c.set_brush_fill(FillPattern::Horizontal);
    drag(&mut c);
    c.pointer_up().unwrap();
    let pixels = c.document().composite(false);
    assert_eq!(pixels[8 * 32 + 12], c.primary_color());
    for y in [6, 7, 9, 10] {
        assert_eq!(pixels[y * 32 + 12], Color::TRANSPARENT);
    }

    c.set_brush_fill(FillPattern::Solid);
    drag(&mut c);
    c.pointer_up().unwrap();
    c.set_brush_fill(FillPattern::Horizontal);
    let settings = c.brush_settings();
    c.set_tool(Tool::Eraser).unwrap();
    assert_eq!(c.brush_settings(), settings);
    drag(&mut c);
    c.pointer_up().unwrap();
    let pixels = c.document().composite(false);
    assert_eq!(pixels[8 * 32 + 12], Color::TRANSPARENT);
    for y in [6, 7, 9, 10] {
        assert_eq!(pixels[y * 32 + 12], c.primary_color());
    }
}

#[test]
fn settings_changes_apply_only_to_the_next_stroke() {
    let paint = |change| {
        let mut c = painter(Tool::Brush);
        c.set_antialiasing(true).unwrap();
        c.pointer_down(4.5, 8.5).unwrap();
        c.pointer_move(8.5, 8.5).unwrap();
        if change {
            c.set_brush_hardness(0).unwrap();
            c.set_brush_spacing(300).unwrap();
            c.set_brush_fill(FillPattern::Horizontal);
            c.set_path_smoothing(true);
        }
        c.pointer_move(12.5, 11.5).unwrap();
        c.pointer_move(20.5, 8.5).unwrap();
        c.pointer_up().unwrap();
        assert_eq!(c.document().undo_len(), 1);
        let first = c.document().composite(false);
        c.undo().unwrap();
        drag(&mut c);
        c.pointer_up().unwrap();
        (first, c.document().composite(false))
    };
    let (original, next_original) = paint(false);
    let (changed, next_changed) = paint(true);
    assert_eq!(changed, original);
    assert_ne!(next_changed, next_original);
}

#[test]
fn smoothing_off_matches_direct_core_stroke() {
    let mut c = painter(Tool::Brush);
    c.set_antialiasing(true).unwrap();
    // Baseline from before controller brush settings, with the original hard tip.
    c.set_brush_hardness(100).unwrap();
    let mut reference = hoshi_core::Document::new(32, 32).unwrap();
    let style = StrokeStyle {
        tip: BrushTip::new(3., true).unwrap(),
        blend: StrokeBlend::Paint(c.primary_color()),
    };
    let start = Point::new(4.5, 8.5);
    c.pointer_down(start.x, start.y).unwrap();
    reference.begin_stroke(style, start).unwrap();
    for (x, y) in [(10.5, 14.5), (18.5, 8.5), (22.5, 14.5), (29.5, 8.5)] {
        c.pointer_move(x, y).unwrap();
        reference.extend_stroke(Point::new(x, y)).unwrap();
        assert_eq!(c.composite(), reference.composite(true));
    }
    c.pointer_up().unwrap();
    reference.commit_stroke().unwrap();
    assert_eq!(c.document().composite(false), reference.composite(false));
}

#[test]
fn smoothing_rounds_sharp_turns_and_preserves_pointer_endpoints() {
    let samples = [(8, 16), (26, 28), (44, 16), (62, 28), (80, 16)];
    let paint = |smoothing| {
        let mut c = Controller::new(96, 48).unwrap();
        c.set_tool(Tool::Brush).unwrap();
        c.set_antialiasing(false).unwrap();
        c.set_brush_width(3.).unwrap();
        c.set_path_smoothing(smoothing);
        c.pointer_down(8.5, 16.5).unwrap();
        for (x, y) in samples.into_iter().skip(1) {
            c.pointer_move(f64::from(x) + 0.5, f64::from(y) + 0.5)
                .unwrap();
        }
        c.pointer_up().unwrap();
        let pixels = c.document().composite(false);
        for (x, y) in samples {
            assert_eq!(pixels[y as usize * 96 + x as usize], c.primary_color());
        }
        pixels
    };
    let sharp_turns = |pixels: Vec<Color>| {
        // Use the average of each painted column as the rasterized centerline;
        // a three-pixel baseline filters most one-pixel raster stair steps.
        let centerline: Vec<_> = (8..=80)
            .map(|x| {
                let ys: Vec<_> = (0..48)
                    .filter(|y| pixels[y * 96 + x].a != 0)
                    .map(|y| y as f64)
                    .collect();
                assert!(!ys.is_empty());
                ys.iter().sum::<f64>() / ys.len() as f64
            })
            .collect();
        centerline
            .windows(7)
            .filter(|window| (window[0] - 2. * window[3] + window[6]).abs() > 3.)
            .count()
    };
    assert!(sharp_turns(paint(true)) < sharp_turns(paint(false)));
}

#[test]
fn smoothing_flushes_a_pending_endpoint_on_capture_loss() {
    let mut c = painter(Tool::Brush);
    c.set_path_smoothing(true);
    c.pointer_down(4.5, 8.5).unwrap();
    c.pointer_move(8.5, 8.5).unwrap();
    c.pointer_move(12.5, 8.5).unwrap();
    assert_eq!(c.composite()[8 * 32 + 8], c.primary_color());
    assert_eq!(c.composite()[8 * 32 + 12], Color::TRANSPARENT);
    c.cancel_pointer().unwrap();
    assert_eq!(
        c.document().composite(false)[8 * 32 + 12],
        c.primary_color()
    );
    assert_eq!(c.document().undo_len(), 1);
    assert!(!c.is_dragging());
}

fn horizontal_stroke(tool: Tool, smoothing: bool, pressures: Option<[f32; 4]>) -> Vec<Color> {
    let mut c = Controller::new(128, 48).unwrap();
    if tool == Tool::Eraser {
        c.new_image(128, 48, 96., Color::rgba(255, 255, 255, 255))
            .unwrap();
    }
    c.set_tool(tool).unwrap();
    c.set_antialiasing(false).unwrap();
    c.set_brush_hardness(100).unwrap();
    c.set_brush_width(24.).unwrap();
    c.set_path_smoothing(smoothing);
    if let Some([first, a, b, last]) = pressures {
        c.pointer_down_with_pressure(
            16.5,
            24.,
            PointerButton::Primary,
            Pressure::new(first).unwrap(),
        )
        .unwrap();
        for (x, pressure) in [(48.5, a), (80.5, b), (112.5, last)] {
            c.pointer_move_with_pressure(x, 24., Pressure::new(pressure).unwrap())
                .unwrap();
        }
    } else {
        c.pointer_down(16.5, 24.).unwrap();
        for x in [48.5, 80.5, 112.5] {
            c.pointer_move(x, 24.).unwrap();
        }
    }
    c.pointer_up().unwrap();
    c.document().composite(false)
}

#[test]
fn brush_and_eraser_taper_with_and_without_smoothing() {
    for tool in [Tool::Brush, Tool::Eraser] {
        for smoothing in [false, true] {
            let pixels = horizontal_stroke(tool, smoothing, Some([1., 0.75, 0.5, 0.25]));
            let height = |x: usize| {
                pixels
                    .as_chunks::<128>()
                    .0
                    .iter()
                    .filter(|row| row[x] != pixels[0])
                    .count()
            };
            for (x, expected) in [(16, 24), (48, 18), (64, 15), (80, 12), (112, 6)] {
                assert!(
                    height(x).abs_diff(expected) <= 1,
                    "{tool:?} smoothing={smoothing} x={x} height={}",
                    height(x)
                );
            }
            assert_eq!(
                horizontal_stroke(tool, smoothing, None),
                horizontal_stroke(tool, smoothing, Some([1.; 4]))
            );
        }
    }
}

#[test]
fn smoothing_interpolates_pressure_using_neighboring_samples() {
    // With equally spaced points the spline dips below the two middle samples.
    let pixels = horizontal_stroke(Tool::Brush, true, Some([1., 0.25, 0.25, 1.]));
    let height = pixels
        .as_chunks::<128>()
        .0
        .iter()
        .filter(|row| row[64].a != 0)
        .count();
    assert_eq!(height, 4);
}

#[test]
fn pencil_ignores_pressure_on_down_and_move() {
    let pixels = horizontal_stroke(Tool::Pencil, true, Some([0., 1., 0.5, 0.25]));
    assert_eq!(pixels, horizontal_stroke(Tool::Pencil, true, None));
    assert_eq!(pixels.iter().filter(|pixel| pixel.a != 0).count(), 97);
}

#[test]
fn initial_dab_uses_pointer_down_pressure() {
    let mut c = painter(Tool::Brush);
    c.set_brush_width(12.).unwrap();
    c.set_brush_hardness(100).unwrap();
    c.pointer_down_with_pressure(
        16.5,
        16.5,
        PointerButton::Secondary,
        Pressure::new(0.25).unwrap(),
    )
    .unwrap();
    let pixels = c.composite();
    assert_eq!(pixels[16 * 32 + 16], c.secondary_color());
    assert_eq!(
        pixels
            .as_chunks::<32>()
            .0
            .iter()
            .filter(|row| row[16].a != 0)
            .count(),
        3
    );
}

fn bucket_controller() -> Controller {
    let mut c = Controller::new(5, 1).unwrap();
    c.set_tool(Tool::Pencil).unwrap();
    c.pointer_down(2.5, 0.5).unwrap();
    c.pointer_up().unwrap();
    c.set_primary_color(Color::rgba(255, 0, 0, 255)).unwrap();
    c.set_tool(Tool::PaintBucket).unwrap();
    c
}

#[test]
fn bucket_fills_contiguous_pixels_once_on_press_and_undo_restores_them() {
    let mut c = bucket_controller();
    let before = c.composite();
    let entries = c.document().undo_len();
    c.pointer_down(1.9, 0.5).unwrap();
    assert!(!c.is_dragging());
    assert_eq!(&c.composite()[..2], &[c.primary_color(); 2]);
    c.pointer_move(4., 0.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(&c.composite()[2..], &before[2..]);
    assert_eq!(c.document().undo_len(), entries + 1);
    assert_eq!(
        c.history_steps().last().unwrap().label,
        HistoryLabel::PaintBucket
    );
    assert!(c.undo().unwrap());
    assert_eq!(c.composite(), before);
}

#[test]
fn bucket_shift_fills_globally_with_secondary_on_right_click() {
    let mut c = bucket_controller();
    let middle = c.composite()[2];
    let color = Color::rgba(0, 255, 0, 255);
    c.set_secondary_color(color).unwrap();
    let flood = c.settings().flood;
    c.set_input_modifiers(InputModifiers {
        shift: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_down_with_button(4., 0., PointerButton::Secondary)
        .unwrap();
    assert_eq!(c.composite(), [color, color, middle, color, color]);
    assert_eq!(c.settings().flood, flood);
}

#[test]
fn bucket_control_samples_the_image_and_paints_only_the_active_layer() {
    let mut c = bucket_controller();
    let top = c.add_layer("top").unwrap();
    let flood = c.settings().flood;
    c.set_input_modifiers(InputModifiers {
        control: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_down(4., 0.).unwrap();
    let pixels = c.document().layers()[top].pixels();
    assert_eq!(pixels.get(1, 0), Color::TRANSPARENT);
    assert_eq!(pixels.get(2, 0), Color::TRANSPARENT);
    assert_eq!(pixels.get(3, 0), c.primary_color());
    assert_eq!(c.settings().flood, flood);
}

#[test]
fn bucket_clips_to_selection_and_keeps_it_on_focus_loss_and_commit() {
    let mut c = painter(Tool::RectangleSelect);
    c.pointer_down(2., 2.).unwrap();
    c.pointer_move(6., 6.).unwrap();
    c.pointer_up().unwrap();
    c.set_tool(Tool::PaintBucket).unwrap();
    c.pointer_down(3., 3.).unwrap();
    c.cancel_pointer().unwrap();
    assert!(!c.commit().unwrap());
    assert_eq!(c.selection_bounds(), Some((2, 2, 6, 6)));
    let pixels = c.document().layers()[0].pixels();
    assert_eq!(pixels.get(5, 5), c.primary_color());
    assert_eq!(pixels.get(6, 5), Color::TRANSPARENT);
}

#[test]
fn bucket_outside_and_unchanged_fills_add_no_history() {
    let mut c = bucket_controller();
    c.pointer_down(0., 0.).unwrap();
    c.pointer_up().unwrap();
    let entries = c.document().undo_len();
    for (x, y) in [(-0.1, 0.), (5., 0.), (4., 1.), (1., 0.)] {
        c.pointer_down(x, y).unwrap();
        c.pointer_up().unwrap();
    }
    assert_eq!(c.document().undo_len(), entries);
}

#[test]
fn bucket_swaps_hatch_colors_on_secondary_click() {
    let primary = Color::rgba(255, 0, 0, 255);
    let secondary = Color::rgba(0, 0, 255, 255);
    for (button, expected) in [
        (PointerButton::Primary, [primary, secondary]),
        (PointerButton::Secondary, [secondary, primary]),
    ] {
        let mut c = Controller::new(1, 2).unwrap();
        c.set_tool(Tool::PaintBucket).unwrap();
        c.set_primary_color(primary).unwrap();
        c.set_secondary_color(secondary).unwrap();
        let mut settings = c.settings();
        settings.flood.fill = FillPattern::Horizontal;
        c.set_settings(settings).unwrap();
        c.pointer_down_with_button(0.5, 1.5, button).unwrap();
        assert_eq!(c.composite(), expected);
    }
}

fn set_clone_source(c: &mut Controller, x: f64, y: f64) {
    let before = c.document().undo_len();
    c.set_input_modifiers(InputModifiers {
        control: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_down(x, y).unwrap();
    assert!(!c.is_dragging());
    assert!(!c.document().has_active_stroke());
    c.pointer_up().unwrap();
    c.set_input_modifiers(InputModifiers::default()).unwrap();
    assert_eq!(c.document().undo_len(), before);
    assert_eq!(c.clone_offset(), None);
}

fn clone_painter() -> Controller {
    let mut c = painter(Tool::Pencil);
    for x in 2..=6 {
        c.set_primary_color(Color::rgba(x * 30, 10, 20, 255))
            .unwrap();
        c.pointer_down(f64::from(x), 2.).unwrap();
        c.pointer_up().unwrap();
    }
    c.set_tool(Tool::CloneStamp).unwrap();
    set_clone_source(&mut c, 2., 2.);
    c
}

#[test]
fn clone_without_source_is_idle() {
    let mut c = painter(Tool::CloneStamp);
    drag(&mut c);
    assert!(!c.is_dragging());
    assert!(!c.document().has_active_stroke());
    c.pointer_up().unwrap();
    assert_eq!(c.clone_source(), None);
    assert_eq!(c.clone_offset(), None);
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn clone_drag_copies_the_row_in_one_entry_ignoring_fill() {
    let mut c = clone_painter();
    assert_eq!(c.clone_source(), Some(Point::new(2., 2.)));
    c.set_brush_fill(FillPattern::Horizontal);
    c.set_path_smoothing(true);
    let before = c.document().undo_len();
    c.pointer_down(20., 2.).unwrap();
    assert_eq!(c.clone_offset(), Some((-18, 0)));
    c.pointer_move(22., 2.).unwrap();
    c.pointer_move(24., 2.).unwrap();
    assert_eq!(c.document().undo_len(), before);
    c.pointer_up().unwrap();
    let pixels = c.document().layers()[0].pixels();
    for x in 2..=6 {
        assert_ne!(pixels.get(x, 2), Color::TRANSPARENT);
        assert_eq!(pixels.get(x + 18, 2), pixels.get(x, 2));
    }
    assert_eq!(c.document().undo_len(), before + 1);
    assert_eq!(
        c.history_steps().last().unwrap().label,
        HistoryLabel::CloneStamp
    );
}

#[test]
fn clone_keeps_offset_across_edits_and_tool_changes_until_control_click() {
    let mut c = clone_painter();
    c.pointer_down(20., 2.).unwrap();
    c.pointer_up().unwrap();
    c.set_tool(Tool::Brush).unwrap();
    c.pointer_down(12., 12.).unwrap();
    c.pointer_up().unwrap();
    c.set_tool(Tool::CloneStamp).unwrap();
    assert_eq!(c.clone_source(), Some(Point::new(2., 2.)));
    assert_eq!(c.clone_offset(), Some((-18, 0)));
    let before = c.document().undo_len();
    c.pointer_down_with_button(24., 2., PointerButton::Secondary)
        .unwrap();
    c.cancel_pointer().unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), before + 1);
    let pixels = c.document().layers()[0].pixels();
    assert_eq!(pixels.get(24, 2), pixels.get(6, 2));
    assert_ne!(pixels.get(24, 2), pixels.get(2, 2));

    c.zoom_at(0., 0., 2.).unwrap();
    set_clone_source(&mut c, 12., 4.);
    assert_eq!(c.clone_source(), Some(Point::new(6., 2.)));
    c.pointer_down(5., 11.).unwrap();
    assert_eq!(c.clone_offset(), Some((4, -4)));
    c.pointer_up().unwrap();
}

#[test]
fn clone_samples_the_original_layer_after_adding_a_destination() {
    let mut c = clone_painter();
    assert_eq!(c.add_layer("destination").unwrap(), 1);
    c.pointer_down(20., 2.).unwrap();
    c.pointer_up().unwrap();
    let layers = c.document().layers();
    assert_eq!(layers[1].pixels().get(20, 2), layers[0].pixels().get(2, 2));
    assert_ne!(layers[1].pixels().get(20, 2), Color::TRANSPARENT);
    assert_eq!(layers[0].pixels().get(20, 2), Color::TRANSPARENT);
}

#[test]
fn clone_ignores_a_deleted_source_layer_until_reselected() {
    let mut c = painter(Tool::CloneStamp);
    c.add_layer("source").unwrap();
    set_clone_source(&mut c, 2., 2.);
    c.delete_layer().unwrap();
    let before = c.document().undo_len();
    c.pointer_down(20., 2.).unwrap();
    assert!(!c.document().has_active_stroke());
    assert!(!c.is_dragging());
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), before);
    c.add_layer("replacement").unwrap();
    c.pointer_down(20., 2.).unwrap();
    assert!(!c.document().has_active_stroke());
    c.pointer_up().unwrap();
    set_clone_source(&mut c, 2., 2.);
    c.pointer_down(20., 2.).unwrap();
    assert!(c.document().has_active_stroke());
    c.pointer_up().unwrap();
}
