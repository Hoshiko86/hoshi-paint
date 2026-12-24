use hoshi_controller::{
    Color, Controller, ControllerError, EditCursor, HistoryLabel, InputModifiers, OverlayOptions,
    PointerButton, SelectSettings, SelectSize, Tool,
};
use hoshi_core::geometry::{Frame, Point};
use hoshi_core::{Error, SelectionArea, SelectionMode};

fn controller_with_live_rectangle() -> Controller {
    let mut controller = Controller::new(16, 16).unwrap();
    controller.pointer_down(2., 3.).unwrap();
    controller.pointer_move(10., 12.).unwrap();
    controller.pointer_up().unwrap();
    assert!(controller.document().active_shape().is_some());
    controller
}

#[test]
fn selecting_all_commits_the_live_rectangle_first() {
    let mut controller = controller_with_live_rectangle();
    controller.select_all().unwrap();
    assert!(controller.document().active_shape().is_none());
    assert_eq!(controller.document().undo_len(), 2);
    assert_eq!(controller.history_steps()[1].label, HistoryLabel::Rectangle);
    assert_eq!(controller.history_steps()[2].label, HistoryLabel::SelectAll);
    assert!(controller.has_selection());
    assert_eq!(controller.selection_bounds(), Some((0, 0, 16, 16)));
    assert_eq!(controller.selection_contours().len(), 1);
}

#[test]
fn selection_edits_leave_an_unselected_layer_untouched() {
    let mut controller = Controller::new(16, 16).unwrap();
    controller.fill_selection().unwrap();
    controller.erase_selection().unwrap();
    controller.crop_to_selection().unwrap();
    assert_eq!(controller.document().undo_len(), 0);
    assert_eq!(
        controller.document().layers()[0].pixels().get(0, 0),
        Color::TRANSPARENT
    );
}

#[test]
fn selection_edits_commit_the_live_shape_as_a_separate_step() {
    for (command, label) in [
        (
            Controller::erase_selection as fn(&mut Controller) -> _,
            HistoryLabel::EraseSelection,
        ),
        (Controller::fill_selection, HistoryLabel::FillSelection),
        (Controller::crop_to_selection, HistoryLabel::CropToSelection),
    ] {
        let mut controller = Controller::new(16, 16).unwrap();
        controller
            .select(rectangle(1., 2., 12., 12.), SelectionMode::Replace)
            .unwrap();
        controller.pointer_down(2., 3.).unwrap();
        controller.pointer_move(10., 12.).unwrap();
        controller.pointer_up().unwrap();
        assert!(controller.document().active_shape().is_some());
        let before = controller.document().undo_len();
        command(&mut controller).unwrap();
        assert!(controller.document().active_shape().is_none());
        assert_eq!(controller.document().undo_len(), before + 2);
        assert_eq!(
            controller.history_steps()[before + 1].label,
            HistoryLabel::Rectangle
        );
        assert_eq!(controller.history_steps()[before + 2].label, label);
    }
}

#[test]
fn invalid_selection_area_preserves_the_live_rectangle() {
    let mut controller = controller_with_live_rectangle();
    let area = SelectionArea::Rectangle {
        x: f64::NAN,
        y: 0.,
        width: 4.,
        height: 4.,
    };
    assert_eq!(
        controller.select(area, SelectionMode::Replace),
        Err(ControllerError::Core(Error::InvalidShape))
    );
    assert!(controller.document().active_shape().is_some());
    assert_eq!(controller.document().undo_len(), 0);
}

fn ellipse(x: f64, y: f64, width: f64, height: f64, angle_degrees: f64) -> SelectionArea<'static> {
    SelectionArea::Ellipse(Frame {
        center: Point::new(x, y),
        width,
        height,
        angle_degrees,
        flip_horizontal: false,
        flip_vertical: false,
    })
}

#[test]
fn zero_width_or_height_replaces_the_selection_with_an_empty_area() {
    // A shape with either extent zero encloses no pixels.
    for (w, h) in [(0., 4.), (4., 0.), (0., 0.)] {
        for area in [rectangle(6., 6., w, h), ellipse(6., 6., w, h, 0.)] {
            let mut controller = Controller::new(16, 16).unwrap();
            controller.select_all().unwrap();
            controller.select(area, SelectionMode::Replace).unwrap();
            assert_eq!(controller.selection_bounds(), None);
            assert_eq!(controller.document().undo_len(), 2);
        }
    }
}

#[test]
fn invalid_fields_are_rejected_before_committing_the_live_edit() {
    // A core error after finish_edit would leave a history entry.
    let reject = |area: SelectionArea<'_>| {
        let mut controller = controller_with_live_rectangle();
        assert_eq!(
            controller.select(area, SelectionMode::Replace),
            Err(ControllerError::Core(Error::InvalidShape)),
            "{area:?}"
        );
        assert!(controller.document().active_shape().is_some(), "{area:?}");
        assert_eq!(controller.document().undo_len(), 0, "{area:?}");
    };
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        reject(rectangle(bad, 6., 4., 4.));
        reject(rectangle(6., bad, 4., 4.));
        reject(ellipse(bad, 6., 4., 4., 0.));
        reject(ellipse(6., bad, 4., 4., 0.));
        reject(ellipse(6., 6., 4., 4., bad));
        for point in [Point::new(bad, 6.), Point::new(6., bad)] {
            let points = [Point::new(1., 1.), point, Point::new(1., 8.)];
            reject(SelectionArea::Lasso(&points));
        }
    }
    for bad in [-1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        reject(rectangle(6., 6., bad, 4.));
        reject(rectangle(6., 6., 4., bad));
        reject(ellipse(6., 6., bad, 4., 0.));
        reject(ellipse(6., 6., 4., bad, 0.));
    }
    // Finite fields can still overflow the right or bottom edge.
    reject(rectangle(f64::MAX, 6., f64::MAX, 4.));
    reject(rectangle(6., f64::MAX, 4., f64::MAX));
}

#[test]
fn controller_combines_selection_areas_and_inverts_or_clears_them() {
    let mut controller = Controller::new(16, 16).unwrap();
    let ellipse = SelectionArea::Ellipse(Frame {
        center: Point::new(7., 7.),
        width: 6.,
        height: 4.,
        angle_degrees: 0.,
        flip_horizontal: false,
        flip_vertical: false,
    });
    controller.select(ellipse, SelectionMode::Replace).unwrap();
    assert_eq!(controller.selection_bounds(), Some((4, 5, 10, 9)));
    let vertices = [Point::new(1., 1.), Point::new(3., 1.), Point::new(1., 3.)];
    controller
        .select(SelectionArea::Lasso(&vertices), SelectionMode::Add)
        .unwrap();
    assert_eq!(controller.selection_contours().len(), 2);
    controller.invert_selection().unwrap();
    assert_eq!(controller.selection_contours().len(), 3);
    controller.deselect_all().unwrap();
    assert!(!controller.has_selection());
    assert_eq!(controller.document().undo_len(), 4);
}

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> SelectionArea<'static> {
    SelectionArea::Rectangle {
        x,
        y,
        width,
        height,
    }
}

fn overlay(controller: &Controller, phase: u32) -> hoshi_controller::PreviewImage {
    controller.canvas_overlay_into(
        50,
        50,
        1.,
        OverlayOptions {
            clone_marks: false,
            ants_phase: Some(phase),
            grid: None,
        },
    )
}

fn overlay_pixel(image: &hoshi_controller::PreviewImage, x: u32, y: u32) -> [u8; 4] {
    image.rgba.as_chunks::<4>().0[(y * image.width + x) as usize]
}

#[test]
fn pixel_grid_is_clipped_and_tracks_pan_and_device_scale() {
    let mut controller = Controller::new(4, 4).unwrap();
    let options = OverlayOptions {
        clone_marks: false,
        grid: Some(Color::rgba(40, 60, 80, 100)),
        ants_phase: None,
    };
    let grid = |c: &Controller, scale| {
        c.canvas_overlay_into::<hoshi_controller::PreviewImage>(40, 40, scale, options)
    };
    controller.zoom_at(0., 0., 3.).unwrap();
    assert!(grid(&controller, 1.).rgba.is_empty());
    controller.reset_view();
    controller.zoom_at(0., 0., 2.).unwrap();
    assert_eq!(
        overlay_pixel(&grid(&controller, 2.), 4, 1),
        [40, 60, 80, 100]
    );
    controller.zoom_at(0., 0., 4.).unwrap();
    for (dx, dy) in [(0, 0), (3, 5), (-10, -4)] {
        controller.pan(dx as f64, dy as f64).unwrap();
        let image = grid(&controller, 1.);
        for y in 0..40 {
            for x in 0..40 {
                let (u, v) = (x - dx, y - dy);
                let line = (0..32).contains(&u)
                    && (0..32).contains(&v)
                    && (matches!(u, 8 | 16 | 24) || matches!(v, 8 | 16 | 24));
                assert_eq!(
                    overlay_pixel(&image, x as u32, y as u32),
                    if line { [40, 60, 80, 100] } else { [0; 4] }
                );
            }
        }
        controller.pan(-dx as f64, -dy as f64).unwrap();
    }
}

#[test]
fn selection_dashes_cover_grid_lines() {
    let mut controller = Controller::new(4, 4).unwrap();
    controller
        .select(rectangle(1., 1., 2., 2.), SelectionMode::Replace)
        .unwrap();
    controller.zoom_at(0., 0., 8.).unwrap();
    let combined = controller.canvas_overlay_into(
        50,
        50,
        1.,
        OverlayOptions {
            clone_marks: false,
            ants_phase: Some(0),
            grid: Some(Color::rgba(40, 60, 80, 100)),
        },
    );
    assert_eq!(overlay_pixel(&combined, 8, 4)[3], 100);
    assert_eq!(overlay_pixel(&combined, 8, 12)[3], 255);
    assert_eq!(
        overlay_pixel(&combined, 8, 12),
        overlay_pixel(&overlay(&controller, 0), 8, 12)
    );
}

#[test]
fn selection_overlay_draws_one_pixel_dashes_and_swaps_colors() {
    let mut controller = Controller::new(24, 24).unwrap();
    controller
        .select(rectangle(2., 3., 10., 10.), SelectionMode::Replace)
        .unwrap();
    let first = overlay(&controller, 0);
    let swapped = overlay(&controller, 4);
    for y in 0..50 {
        for x in 0..50 {
            let pixel = overlay_pixel(&first, x, y);
            let on_outline = ((2..=12).contains(&x) && matches!(y, 3 | 13))
                || ((3..=13).contains(&y) && matches!(x, 2 | 12));
            if on_outline {
                assert!(matches!(pixel, [0, 0, 0, 255] | [255, 255, 255, 255]));
                let inverse = 255 - pixel[0];
                assert_eq!(
                    overlay_pixel(&swapped, x, y),
                    [inverse, inverse, inverse, 255]
                );
            } else {
                assert_eq!(pixel, [0; 4]);
            }
        }
    }
    let top: Vec<_> = (2..12).map(|x| overlay_pixel(&first, x, 3)[0]).collect();
    assert_eq!(
        top[..6],
        top[4..].iter().map(|v| 255 - v).collect::<Vec<_>>()
    );
    assert!(
        top.windows(5)
            .any(|run| run[0] != run[4] && run[..4] == [run[0]; 4])
    );
}

#[test]
fn selection_overlay_tracks_zoom_pan_and_holes() {
    let mut controller = Controller::new(24, 24).unwrap();
    assert!(overlay(&controller, 0).rgba.is_empty());
    controller
        .select(rectangle(2., 3., 10., 10.), SelectionMode::Replace)
        .unwrap();
    controller
        .select(rectangle(4., 5., 4., 4.), SelectionMode::Subtract)
        .unwrap();
    controller.zoom_at(0., 0., 2.).unwrap();
    controller.pan(3., 4.).unwrap();
    let image = overlay(&controller, 0);
    assert_eq!(overlay_pixel(&image, 6, 10)[3], 0);
    assert_eq!(overlay_pixel(&image, 7, 10)[3], 255);
    assert_eq!(overlay_pixel(&image, 27, 30)[3], 255);
    assert_eq!(overlay_pixel(&image, 28, 30)[3], 0);
    assert_eq!(overlay_pixel(&image, 12, 14)[3], 255);
    assert_eq!(overlay_pixel(&image, 12, 15)[3], 0);

    let hidpi = controller.canvas_overlay_into(
        50,
        50,
        2.,
        OverlayOptions {
            clone_marks: false,
            ants_phase: Some(0),
            grid: None,
        },
    );
    assert_eq!(overlay_pixel(&hidpi, 24, 28)[3], 255);
    assert_eq!(overlay_pixel(&hidpi, 24, 29)[3], 0);
    assert_eq!(overlay_pixel(&hidpi, 24, 27)[3], 0);
    controller.deselect_all().unwrap();
    assert!(overlay(&controller, 0).rgba.is_empty());
}

#[test]
fn selection_overlay_clips_segments_without_resetting_dashes() {
    let mut controller = Controller::new(24, 24).unwrap();
    controller
        .select(rectangle(2., 3., 10., 10.), SelectionMode::Replace)
        .unwrap();
    let original = overlay(&controller, 0);
    controller.pan(-5., 0.).unwrap();
    let clipped = overlay(&controller, 0);
    for y in 0..50 {
        for x in 0..45 {
            assert_eq!(
                overlay_pixel(&clipped, x, y),
                overlay_pixel(&original, x + 5, y)
            );
        }
    }
}

#[test]
fn selection_overlay_on_a_large_document_needs_no_document_sized_allocation() {
    crate::support::run_isolated(
        "selection::selection_overlay_on_a_large_document_needs_no_document_sized_allocation",
        || {
            let mut controller = Controller::new(16_384, 16_384).unwrap();
            controller
                .select(rectangle(2., 3., 10., 10.), SelectionMode::Replace)
                .unwrap();
            let available = hoshi_core::memory_budget() - hoshi_core::memory_usage();
            let _reservation = hoshi_core::MemoryReservation::new(available).unwrap();
            let image = overlay(&controller, 0);
            assert_eq!(image.rgba.len(), 50 * 50 * 4);
            assert_eq!(overlay_pixel(&image, 2, 3)[3], 255);
            assert_eq!(hoshi_core::memory_usage(), hoshi_core::memory_budget());
        },
    );
}

#[test]
fn selection_overlay_keeps_diagonals_thin_and_tiny_selections_visible() {
    let mut controller = Controller::new(24, 24).unwrap();
    let points = [
        Point::new(2., 2.),
        Point::new(12., 12.),
        Point::new(2., 12.),
    ];
    controller
        .select(SelectionArea::Lasso(&points), SelectionMode::Replace)
        .unwrap();
    let image = overlay(&controller, 0);
    assert_eq!(overlay_pixel(&image, 7, 7)[3], 255);
    assert_eq!(overlay_pixel(&image, 7, 6)[3], 0);
    assert_eq!(overlay_pixel(&image, 7, 8)[3], 0);

    controller.zoom_at(0., 0., 0.01).unwrap();
    let tiny = overlay(&controller, 0);
    assert_eq!(
        tiny.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] != 0)
            .count(),
        1
    );

    controller.pan(0., -60.).unwrap();
    assert!(overlay(&controller, 0).rgba.iter().all(|&byte| byte == 0));
}

fn rectangle_select_controller() -> Controller {
    let mut controller = Controller::new(40, 32).unwrap();
    controller.set_tool(Tool::RectangleSelect).unwrap();
    controller
}

#[test]
fn rectangle_select_previews_and_commits_clipped_drags_in_every_direction() {
    // Hand-computed (x, y, width, height) from (14, 11) on a 40 x 32 canvas.
    // Shift grows the shorter side until either side reaches an edge.
    for (end, plain, square) in [
        ((45., 16.), (14., 11., 26., 5.), (14., 11., 21., 21.)),
        ((9., 38.), (9., 11., 5., 21.), (0., 11., 14., 14.)),
        ((-4., 8.), (0., 8., 14., 3.), (3., 0., 11., 11.)),
        ((19., -3.), (14., 0., 5., 11.), (14., 0., 11., 11.)),
    ] {
        for (shift, (x, y, w, h)) in [(false, plain), (true, square)] {
            for alt in [false, true] {
                let mut controller = rectangle_select_controller();
                let mut expected = rectangle_select_controller();
                // Apply the known rectangle directly to obtain the combined outline.
                let mode = if alt {
                    controller.select_all().unwrap();
                    expected.select_all().unwrap();
                    SelectionMode::Subtract
                } else {
                    SelectionMode::Replace
                };
                expected.select(rectangle(x, y, w, h), mode).unwrap();
                let outline = expected.selection_contours();
                let before = controller.document().undo_len();
                controller
                    .set_input_modifiers(InputModifiers {
                        shift,
                        alt,
                        control: false,
                    })
                    .unwrap();
                controller.pointer_down(14., 11.).unwrap();
                controller.pointer_move(end.0, end.1).unwrap();
                assert_eq!(controller.selection_contours(), outline);
                assert_eq!(controller.document().undo_len(), before);
                controller.pointer_up().unwrap();
                assert!(!controller.is_dragging());
                assert_eq!(controller.selection_contours(), outline);
                assert_eq!(controller.selection_bounds(), expected.selection_bounds());
                assert_eq!(controller.document().undo_len(), before + 1);
            }
        }
    }
}

fn sized_selection(tool: Tool, size: SelectSize) -> Controller {
    let mut controller = Controller::new(40, 32).unwrap();
    controller.set_tool(tool).unwrap();
    let mut settings = controller.settings();
    settings.select = SelectSettings::new(size).unwrap();
    controller.set_settings(settings).unwrap();
    controller
}

fn check_sized_selection(mut controller: Controller, bounds: (f64, f64, f64, f64)) {
    let (x, y, w, h) = bounds;
    let area = match controller.tool() {
        Tool::EllipseSelect => ellipse(x + w / 2., y + h / 2., w, h, 0.),
        _ => rectangle(x, y, w, h),
    };
    let mut expected = rectangle_select_controller();
    expected.select(area, SelectionMode::Replace).unwrap();
    let outline = expected.selection_contours();
    assert_eq!(controller.selection_contours(), outline);
    assert_eq!(controller.document().undo_len(), 0);
    controller.pointer_up().unwrap();
    assert_eq!(controller.selection_contours(), outline);
    assert_eq!(controller.selection_bounds(), expected.selection_bounds());
    assert_eq!(controller.document().undo_len(), 1);
}

#[test]
fn fixed_ratio_uses_the_larger_extent_and_caps_at_either_edge() {
    let ratio = SelectSize::FixedRatio {
        width: 2.,
        height: 1.,
    };
    for tool in [Tool::RectangleSelect, Tool::EllipseSelect] {
        for (end, bounds) in [
            ((30., 13.), (14., 11., 16., 8.)),
            ((12., 17.), (2., 11., 12., 6.)),
            ((-5., 8.), (0., 4., 14., 7.)),
            ((42., 9.), (14., 0., 22., 11.)),
            ((16., 35.), (14., 11., 26., 13.)),
        ] {
            let mut controller = sized_selection(tool, ratio);
            controller.pointer_down(14., 11.).unwrap();
            controller.pointer_move(end.0, end.1).unwrap();
            let preview = controller.selection_contours();
            controller.set_aspect_lock(true).unwrap();
            assert_eq!(controller.selection_contours(), preview);
            check_sized_selection(controller, bounds);
        }
    }
}

#[test]
fn fixed_size_places_on_press_tracks_the_pointer_and_fits_each_axis() {
    for tool in [Tool::RectangleSelect, Tool::EllipseSelect] {
        for (width, height, end, bounds) in [
            (10, 5, None, (3., 6., 10., 5.)),
            (10, 5, Some((12., 13.)), (12., 13., 10., 5.)),
            (10, 5, Some((39., 31.)), (30., 27., 10., 5.)),
            (10, 5, Some((-4., -2.)), (0., 0., 10., 5.)),
            (50, 5, None, (0., 6., 40., 5.)),
            (50, 50, None, (0., 0., 40., 32.)),
        ] {
            let mut controller = sized_selection(tool, SelectSize::FixedSize { width, height });
            controller.pointer_down(3.5, 6.5).unwrap();
            if let Some((x, y)) = end {
                controller.pointer_move(x, y).unwrap();
            }
            check_sized_selection(controller, bounds);
        }
    }
}

#[test]
fn lasso_ignores_selection_sizing() {
    let mut expected = sized_selection(Tool::LassoSelect, SelectSize::Normal);
    trace_triangle(&mut expected);
    for size in [
        SelectSize::FixedSize {
            width: 10,
            height: 5,
        },
        SelectSize::FixedRatio {
            width: 2.,
            height: 1.,
        },
    ] {
        let mut controller = sized_selection(Tool::LassoSelect, size);
        trace_triangle(&mut controller);
        controller.pointer_up().unwrap();
        assert_eq!(
            controller.selection_contours(),
            expected.selection_contours()
        );
    }
}

#[test]
fn rectangle_select_requires_an_inside_anchor_on_both_axes() {
    // The 40 x 32 canvas excludes its right and bottom edges.
    for (x, y) in [(-1., 8.), (40., 8.), (8., -1.), (8., 32.)] {
        let mut controller = rectangle_select_controller();
        controller.pointer_down(x, y).unwrap();
        controller.pointer_move(15., 12.).unwrap();
        assert!(controller.selection_contours().is_empty());
        controller.pointer_up().unwrap();
        assert_eq!(controller.selection_bounds(), None);
        assert_eq!(controller.document().undo_len(), 0);
    }
}

#[test]
fn rectangle_select_shift_expands_axis_aligned_drags_right_or_down() {
    // A six-pixel line encloses nothing until Shift makes it a 6 x 6 square.
    for (x, y) in [(14., 17.), (20., 11.)] {
        let mut controller = rectangle_select_controller();
        controller.pointer_down(14., 11.).unwrap();
        controller.pointer_move(x, y).unwrap();
        assert!(controller.selection_contours().is_empty());
        controller.set_aspect_lock(true).unwrap();
        let preview = controller.selection_contours();
        assert_eq!(controller.document().undo_len(), 0);
        controller.pointer_up().unwrap();
        assert_eq!(controller.selection_bounds(), Some((14, 11, 20, 17)));
        assert_eq!(controller.selection_contours(), preview);
        assert_eq!(controller.document().undo_len(), 1);
    }
}

#[test]
fn rectangle_select_uses_document_pixels_and_commits_one_undoable_edit() {
    let mut controller = rectangle_select_controller();
    controller.zoom_at(0., 0., 2.).unwrap();
    controller.pan(12., -4.).unwrap();
    assert_eq!(controller.hover_cursor(32., 16.), EditCursor::Draw);
    controller.pointer_down(32., 16.).unwrap();
    controller.pointer_move(72., 36.).unwrap();
    assert_eq!(controller.selection_bounds(), None);
    assert_eq!(controller.document().undo_len(), 0);
    let preview = controller.selection_contours();

    assert_eq!(
        controller.pointer_move(f64::INFINITY, 36.),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(controller.selection_contours(), preview);
    controller.pointer_up().unwrap();
    assert_eq!(controller.selection_bounds(), Some((10, 10, 30, 20)));
    assert_eq!(controller.selection_contours(), preview);
    assert_eq!(controller.document().undo_len(), 1);
    assert_eq!(
        controller.history_steps()[1].label,
        HistoryLabel::RectangleSelect
    );
    assert!(controller.undo().unwrap());
    assert_eq!(controller.selection_bounds(), None);
    assert!(controller.redo().unwrap());
    assert_eq!(controller.selection_contours(), preview);
}

#[test]
fn ellipse_select_previews_and_commits_an_ellipse_or_shift_circle() {
    for (shift, height) in [(false, 20.), (true, 40.)] {
        let mut controller = Controller::new(60, 60).unwrap();
        controller.set_tool(Tool::EllipseSelect).unwrap();
        controller.pointer_down(10., 10.).unwrap();
        controller.pointer_move(50., 30.).unwrap();
        controller.set_aspect_lock(shift).unwrap();

        let mut expected = Controller::new(60, 60).unwrap();
        expected
            .select(
                ellipse(30., 10. + height / 2., 40., height, 0.),
                SelectionMode::Replace,
            )
            .unwrap();
        let preview = controller.selection_contours();
        assert_eq!(preview, expected.selection_contours());
        assert_eq!(controller.document().undo_len(), 0);
        controller.pointer_up().unwrap();
        assert!(!controller.is_dragging());
        assert_eq!(controller.selection_contours(), preview);
        assert_eq!(controller.document().undo_len(), 1);
        assert_eq!(
            controller.history_steps()[1].label,
            HistoryLabel::EllipseSelect
        );
        assert!(controller.commit().unwrap());
        assert!(!controller.has_selection());
        assert!(!controller.commit().unwrap());
    }
}

#[test]
fn ellipse_select_includes_interior_pixel_centres_and_excludes_corners() {
    let mut controller = Controller::new(60, 40).unwrap();
    controller.set_tool(Tool::EllipseSelect).unwrap();
    controller.pointer_down(10., 10.).unwrap();
    controller.pointer_move(50., 30.).unwrap();
    controller.pointer_up().unwrap();

    // Pencil strokes expose the selected pixels through the public composite.
    controller.set_tool(Tool::Pencil).unwrap();
    for y in [10, 19, 29] {
        controller.pointer_down(10., f64::from(y)).unwrap();
        controller.pointer_move(49., f64::from(y)).unwrap();
        controller.pointer_up().unwrap();
    }
    let pixels = controller.document().composite(false);
    for (x, y) in [(10, 10), (49, 10), (10, 29), (49, 29)] {
        assert_eq!(pixels[y * 60 + x], Color::TRANSPARENT);
    }
    for (x, y) in [(30, 10), (10, 19), (30, 19), (49, 19), (30, 29)] {
        assert_ne!(pixels[y * 60 + x].a, 0);
    }
}

fn lasso_controller() -> Controller {
    let mut controller = Controller::new(16, 16).unwrap();
    controller.set_tool(Tool::LassoSelect).unwrap();
    controller
}

fn trace_triangle(controller: &mut Controller) {
    controller.pointer_down(2., 2.).unwrap();
    controller.pointer_move(14., 2.).unwrap();
    controller.pointer_move(2., 14.).unwrap();
}

#[test]
fn lasso_closes_the_triangle_and_commits_the_preview_once() {
    let mut controller = lasso_controller();
    trace_triangle(&mut controller);
    let preview = controller.selection_contours();
    assert_eq!(preview.len(), 1);
    assert_eq!(controller.document().undo_len(), 0);
    controller.pointer_up().unwrap();
    assert_eq!(controller.selection_contours(), preview);
    assert_eq!(controller.document().undo_len(), 1);
    assert_eq!(
        controller.history_steps()[1].label,
        HistoryLabel::LassoSelect
    );

    controller.fill_selection().unwrap();
    let pixels = controller.document().layers()[0].pixels();
    for (x, y) in [(3, 3), (10, 3), (3, 10)] {
        assert_ne!(pixels.get(x, y).a, 0);
    }
    for (x, y) in [(1, 1), (10, 10), (13, 13)] {
        assert_eq!(pixels.get(x, y).a, 0);
    }
}

#[test]
fn lasso_needs_three_distinct_vertices_and_only_replace_clears() {
    for moves in [vec![], vec![(12., 2.)], vec![(12., 2.), (2., 2.)]] {
        let mut controller = lasso_controller();
        controller.select_all().unwrap();
        for control in [true, false] {
            controller
                .set_input_modifiers(InputModifiers {
                    control,
                    ..Default::default()
                })
                .unwrap();
            controller.pointer_down(2., 2.).unwrap();
            for &(x, y) in &moves {
                controller.pointer_move(x, y).unwrap();
            }
            controller.pointer_up().unwrap();
            assert_eq!(controller.has_selection(), control);
            assert_eq!(
                controller.document().undo_len(),
                if control { 1 } else { 2 }
            );
        }
        assert_eq!(
            controller.history_steps()[2].label,
            HistoryLabel::DeselectAll
        );
    }
}

#[test]
fn lasso_thins_from_the_last_kept_point_in_document_pixels() {
    for (offset, kept) in [(0.49, false), (0.5, true)] {
        let mut controller = lasso_controller();
        controller.zoom_at(0., 0., 2.).unwrap();
        controller.pointer_down(4.5, 4.).unwrap();
        controller.pointer_move(5., 4.).unwrap();
        controller.pointer_move(4.5 + offset * 2., 4.).unwrap();
        controller.pointer_move(4.5, 28.).unwrap();
        controller.pointer_up().unwrap();
        assert_eq!(controller.has_selection(), kept);
    }
}

#[test]
fn lasso_discards_on_focus_loss_finishes_on_escape_and_deselects_on_idle_commit() {
    let mut controller = lasso_controller();
    controller.select_all().unwrap();
    let original = controller.selection_contours();
    trace_triangle(&mut controller);
    let preview = controller.selection_contours();
    assert_ne!(preview, original);
    controller.cancel_pointer().unwrap();
    assert!(!controller.is_dragging());
    assert_eq!(controller.selection_contours(), original);
    assert_eq!(controller.document().undo_len(), 1);

    trace_triangle(&mut controller);
    controller.cancel();
    assert!(!controller.is_dragging());
    assert_eq!(controller.selection_contours(), preview);
    assert_eq!(controller.document().undo_len(), 2);
    assert!(controller.commit().unwrap());
    assert!(!controller.has_selection());
    assert!(!controller.commit().unwrap());
}

#[test]
fn lasso_latches_all_five_modes_and_previews_the_combined_outline() {
    let points = [
        Point::new(8., 2.),
        Point::new(20., 2.),
        Point::new(20., 12.),
    ];
    check_selection_modes(Tool::LassoSelect, SelectionArea::Lasso(&points));
}

#[test]
fn rectangle_select_latches_all_five_modes_and_previews_the_combined_outline() {
    check_selection_modes(Tool::RectangleSelect, rectangle(8., 2., 12., 10.));
}

#[test]
fn ellipse_select_latches_all_five_modes_and_previews_the_combined_outline() {
    check_selection_modes(Tool::EllipseSelect, ellipse(14., 7., 12., 10., 0.));
}

fn check_selection_modes(tool: Tool, area: SelectionArea<'_>) {
    use PointerButton::{Primary, Secondary};
    use SelectionMode::{Add, Intersect, Invert, Replace, Subtract};

    for (button, control, alt, mode) in [
        (Primary, false, false, Replace),
        (Secondary, false, false, Replace),
        (Primary, true, false, Add),
        (Primary, false, true, Subtract),
        (Secondary, true, false, Invert),
        (Secondary, false, true, Intersect),
    ] {
        let mut controller = Controller::new(40, 32).unwrap();
        controller.set_tool(tool).unwrap();
        let mut expected = Controller::new(40, 32).unwrap();
        let original = rectangle(2., 4., 10., 10.);
        controller.select(original, Replace).unwrap();
        expected.select(original, Replace).unwrap();
        expected.select(area, mode).unwrap();

        controller
            .set_input_modifiers(InputModifiers {
                control,
                alt,
                shift: false,
            })
            .unwrap();
        controller.pointer_down_with_button(8., 2., button).unwrap();
        controller
            .set_input_modifiers(InputModifiers::default())
            .unwrap();
        if tool == Tool::LassoSelect {
            controller.pointer_move(20., 2.).unwrap();
        }
        controller.pointer_move(20., 12.).unwrap();

        assert_eq!(controller.selection_bounds(), Some((2, 4, 12, 14)));
        assert_eq!(controller.document().undo_len(), 1);
        assert_eq!(
            controller.selection_contours(),
            expected.selection_contours()
        );
        controller.pointer_up().unwrap();
        assert_eq!(
            controller.selection_contours(),
            expected.selection_contours()
        );
        assert_eq!(controller.document().undo_len(), 2);
    }
}

#[test]
fn rectangle_select_snaps_and_clamps_with_live_square_lock() {
    let mut controller = rectangle_select_controller();
    controller.pointer_down(30.2, 25.7).unwrap();
    controller.pointer_move(21.4, 60.).unwrap();
    let rectangle = controller.selection_contours();
    controller.set_aspect_lock(true).unwrap();
    assert_ne!(controller.selection_contours(), rectangle);
    controller.pointer_up().unwrap();
    assert_eq!(controller.selection_bounds(), Some((24, 25, 31, 32)));

    controller.set_aspect_lock(false).unwrap();
    controller.pointer_down(3.2, 4.7).unwrap();
    controller.pointer_move(-12., 8.1).unwrap();
    controller.pointer_up().unwrap();
    assert_eq!(controller.selection_bounds(), Some((0, 4, 4, 9)));
}

#[test]
fn rectangle_select_discards_cancelled_input_and_commits_on_interruption_or_escape() {
    let mut controller = rectangle_select_controller();
    controller.select_all().unwrap();
    let original = controller.selection_contours();
    controller.pointer_down(4., 6.).unwrap();
    controller.pointer_move(22., 25.).unwrap();
    let preview = controller.selection_contours();
    assert_ne!(preview, original);
    controller.cancel_pointer().unwrap();
    assert!(!controller.is_dragging());
    assert_eq!(controller.selection_contours(), original);
    assert_eq!(controller.document().undo_len(), 1);

    controller.pointer_down(4., 6.).unwrap();
    controller.pointer_move(22., 25.).unwrap();
    // Navigation interrupts the drag through the same release path as capture loss.
    controller.begin_temporary_pan(22., 25.).unwrap();
    controller.end_temporary_pan().unwrap();
    assert_eq!(controller.selection_contours(), preview);
    assert_eq!(controller.document().undo_len(), 2);

    controller.pointer_down(2., 3.).unwrap();
    controller.pointer_move(7., 11.).unwrap();
    controller.cancel();
    assert!(!controller.is_dragging());
    assert_eq!(controller.selection_bounds(), Some((2, 3, 7, 11)));
    assert_eq!(controller.document().undo_len(), 3);
}

#[test]
fn rectangle_select_click_and_enter_deselect_only_when_needed() {
    let mut controller = rectangle_select_controller();
    controller.select_all().unwrap();
    for (button, control, alt) in [
        (PointerButton::Primary, true, false),
        (PointerButton::Primary, false, true),
        (PointerButton::Secondary, true, false),
        (PointerButton::Secondary, false, true),
    ] {
        controller
            .set_input_modifiers(InputModifiers {
                control,
                alt,
                shift: false,
            })
            .unwrap();
        controller
            .pointer_down_with_button(7.5, 8.5, button)
            .unwrap();
        controller.pointer_move(7.5, 8.5).unwrap();
        controller.pointer_up().unwrap();
        assert!(controller.has_selection());
        assert_eq!(controller.document().undo_len(), 1);
    }

    controller
        .set_input_modifiers(InputModifiers::default())
        .unwrap();
    controller.pointer_down(7.5, 8.5).unwrap();
    controller.pointer_up().unwrap();
    assert!(!controller.has_selection());
    assert_eq!(
        controller.history_steps()[2].label,
        HistoryLabel::DeselectAll
    );
    controller.pointer_down(7.5, 8.5).unwrap();
    controller.pointer_up().unwrap();
    assert_eq!(controller.document().undo_len(), 2);

    assert!(controller.undo().unwrap());
    controller.pointer_down(-1., 8.5).unwrap();
    controller.pointer_up().unwrap();
    assert!(!controller.has_selection());
    assert!(controller.undo().unwrap());
    assert!(controller.commit().unwrap());
    assert!(!controller.has_selection());
    assert!(!controller.commit().unwrap());
}

#[test]
fn switching_to_rectangle_select_finishes_floating_pixels() {
    let mut controller = Controller::new(160, 120).unwrap();
    controller.pointer_down(40., 40.).unwrap();
    controller.pointer_move(55., 53.).unwrap();
    controller.pointer_up().unwrap();
    controller.select_all().unwrap();
    controller.set_tool(Tool::MovePixels).unwrap();
    controller.pointer_down(45., 46.).unwrap();
    controller.pointer_move(47., 48.).unwrap();
    controller.pointer_up().unwrap();
    assert!(controller.has_floating());
    controller.set_tool(Tool::RectangleSelect).unwrap();
    assert!(!controller.has_floating());
}

#[test]
fn failed_rectangle_select_commit_keeps_document_and_preview_available_for_retry() {
    let directory = std::env::temp_dir().join(format!(
        "hoshi-rectangle-select-history-{}",
        std::process::id()
    ));
    std::fs::create_dir(&directory).unwrap();
    let mut document = hoshi_core::Document::new(40, 32).unwrap();
    document.set_history_directory(&directory).unwrap();
    std::fs::remove_dir(&directory).unwrap();

    let mut controller = Controller::default();
    controller.replace_document(document);
    controller.set_tool(Tool::RectangleSelect).unwrap();
    controller.pointer_down(4., 6.).unwrap();
    controller.pointer_move(22., 25.).unwrap();
    let preview = controller.selection_contours();

    assert_eq!(
        controller.pointer_up(),
        Err(ControllerError::Core(Error::HistoryIo))
    );
    assert_eq!(controller.selection_bounds(), None);
    assert_eq!(controller.document().undo_len(), 0);
    assert_eq!(controller.selection_contours(), preview);

    std::fs::create_dir(&directory).unwrap();
    controller.pointer_up().unwrap();
    assert_eq!(controller.selection_contours(), preview);
    assert_eq!(controller.document().undo_len(), 1);
    drop(controller);
    std::fs::remove_dir(&directory).unwrap();
}

#[test]
fn clipboard_commands_finish_live_edits_and_only_cut_adds_history() {
    let mut controller = controller_with_live_rectangle();
    let whole = controller.copy().unwrap();
    assert!(controller.document().active_shape().is_none());
    assert_eq!(controller.document().undo_len(), 1);
    assert_eq!(&whole, controller.document().layers()[0].pixels());

    controller
        .select(rectangle(1., 2., 10., 11.), SelectionMode::Replace)
        .unwrap();
    let before = controller.document().undo_len();
    let copied = controller.copy().unwrap();
    assert!(copied.iter().any(|pixel| pixel.a > 0));
    assert_eq!(controller.copy_flattened().unwrap(), copied);
    assert_eq!(controller.document().undo_len(), before);
    assert_eq!(controller.cut().unwrap(), copied);
    assert_eq!(controller.document().undo_len(), before + 1);
    assert_eq!(
        controller.history_steps()[before + 1].label,
        HistoryLabel::Cut
    );
    assert!(!controller.has_selection());
    let layer = controller.document().layers()[0].pixels();
    for y in 2..13 {
        for x in 1..11 {
            assert_eq!(layer.get(x, y), Color::rgba(255, 255, 255, 0));
        }
    }
    assert_eq!(layer.get(0, 0), whole.get(0, 0));
    assert!(controller.undo().unwrap());
    assert_eq!(controller.copy().unwrap(), copied);
}

fn wand_controller() -> Controller {
    // One opaque pixel separates two transparent regions.
    let mut c = Controller::new(5, 1).unwrap();
    c.set_tool(Tool::Pencil).unwrap();
    c.pointer_down(2.5, 0.5).unwrap();
    c.pointer_up().unwrap();
    c.set_tool(Tool::MagicWand).unwrap();
    c
}

#[test]
fn wand_selects_once_on_press_and_idle_commit_deselects() {
    let mut c = wand_controller();
    let before = c.document().undo_len();
    c.pointer_down(1.9, 0.5).unwrap();
    assert_eq!(c.selection_bounds(), Some((0, 0, 2, 1)));
    assert_eq!(c.document().undo_len(), before + 1);
    assert_eq!(
        c.history_steps().last().unwrap().label,
        HistoryLabel::MagicWand
    );
    assert!(!c.is_dragging());
    c.pointer_move(4., 0.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.selection_bounds(), Some((0, 0, 2, 1)));
    c.pointer_down(0., 0.).unwrap();
    c.cancel_pointer().unwrap();
    assert_eq!(c.document().undo_len(), before + 1);
    assert_eq!(c.selection_bounds(), Some((0, 0, 2, 1)));
    assert!(c.commit().unwrap());
    assert!(!c.has_selection());
}

#[test]
fn wand_shift_overrides_mode_for_one_click() {
    let mut c = wand_controller();
    c.set_input_modifiers(InputModifiers {
        shift: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_down(4., 0.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.selection_bounds(), Some((0, 0, 5, 1)));
    assert_eq!(c.selection_contours().len(), 2);
    c.set_input_modifiers(InputModifiers::default()).unwrap();
    c.pointer_down(4., 0.).unwrap();
    assert_eq!(c.selection_bounds(), Some((3, 0, 5, 1)));
}

#[test]
fn wand_combines_regions_with_control_and_alt() {
    let mut c = wand_controller();
    c.pointer_down(0., 0.).unwrap();
    c.pointer_up().unwrap();
    c.set_input_modifiers(InputModifiers {
        control: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_down(4., 0.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.selection_contours().len(), 2);
    c.set_input_modifiers(InputModifiers {
        alt: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_down(0., 0.).unwrap();
    assert_eq!(c.selection_bounds(), Some((3, 0, 5, 1)));
}

#[test]
fn wand_ignores_outside_clicks_and_finishes_live_edits_before_sampling() {
    let mut c = controller_with_live_rectangle();
    c.set_tool(Tool::MagicWand).unwrap();
    for (x, y) in [(-0.1, 0.), (0., -0.1), (16., 0.), (0., 16.)] {
        c.pointer_down(x, y).unwrap();
        c.pointer_up().unwrap();
    }
    assert!(c.document().active_shape().is_some());
    assert_eq!(c.document().undo_len(), 0);
    c.pointer_down(4., 5.).unwrap();
    assert_eq!(c.selection_bounds(), Some((2, 3, 10, 12)));
    assert_eq!(c.document().undo_len(), 2);
}

#[test]
fn wand_full_tolerance_selects_the_entire_canvas() {
    let mut c = wand_controller();
    let mut settings = c.settings();
    settings.flood.tolerance = hoshi_core::Tolerance::new(100).unwrap();
    c.set_settings(settings).unwrap();
    c.pointer_down(2., 0.).unwrap();
    assert_eq!(c.selection_bounds(), Some((0, 0, 5, 1)));
    assert_eq!(c.selection_contours().len(), 1);
}

#[test]
fn pasting_selection_commits_the_live_rectangle_before_one_paste_step() {
    let mut controller = controller_with_live_rectangle();
    for invalid in [
        vec![Point::new(0., 0.); 2],
        vec![
            Point::new(0., 0.),
            Point::new(1., 0.),
            Point::new(0., f64::MAX),
        ],
    ] {
        assert_eq!(
            controller.paste_selection(&[invalid], SelectionMode::Replace),
            Err(ControllerError::Core(Error::InvalidShape))
        );
        assert!(controller.document().active_shape().is_some());
        assert_eq!(controller.document().undo_len(), 0);
    }

    let mut source = Controller::new(16, 16).unwrap();
    source
        .select(rectangle(1., 2., 5., 6.), SelectionMode::Replace)
        .unwrap();
    let polygons = source.selection_polygons();
    controller
        .paste_selection(&polygons, SelectionMode::Replace)
        .unwrap();
    assert!(controller.document().active_shape().is_none());
    assert_eq!(controller.document().undo_len(), 2);
    assert_eq!(controller.history_steps()[1].label, HistoryLabel::Rectangle);
    assert_eq!(
        controller.history_steps()[2].label,
        HistoryLabel::PasteSelection
    );
    assert_eq!(controller.selection_polygons(), polygons);
}
