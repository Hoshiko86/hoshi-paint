use hoshi_controller::{
    Color, Controller, EditCursor, HandleKind, HistoryLabel, InputModifiers, PointerButton,
    Resampling, ResizeHandle, Tool, ToolSettings,
};
use hoshi_core::geometry::Point;
use hoshi_core::{PixelStore, SelectionArea, SelectionMode};

fn selected_pixels() -> Controller {
    let mut c = Controller::new(160, 120).unwrap();
    c.new_image(160, 120, 96., Color::TRANSPARENT).unwrap();
    move_drag(&mut c, (40., 40.), (55., 53.));
    c.commit().unwrap();
    c.select(
        SelectionArea::Rectangle {
            x: 30.,
            y: 30.,
            width: 40.,
            height: 24.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    c.set_tool(Tool::MovePixels).unwrap();
    c
}

fn move_drag(c: &mut Controller, from: (f64, f64), to: (f64, f64)) {
    c.pointer_down(from.0, from.1).unwrap();
    c.pointer_move(to.0, to.1).unwrap();
    c.pointer_up().unwrap();
}

fn rotate_drag(c: &mut Controller, from: (f64, f64), to: (f64, f64)) {
    c.pointer_down_with_button(from.0, from.1, PointerButton::Secondary)
        .unwrap();
    c.pointer_move(to.0, to.1).unwrap();
    c.pointer_up().unwrap();
}

fn handle(c: &Controller, kind: HandleKind) -> (f64, f64) {
    let handle = c
        .handle_positions()
        .into_iter()
        .find(|h| h.kind == kind)
        .unwrap();
    (handle.x, handle.y)
}

fn resize(c: &Controller, handle_kind: ResizeHandle) -> (f64, f64) {
    handle(c, HandleKind::Resize(handle_kind))
}

fn assert_near(actual: (f64, f64), expected: (f64, f64)) {
    assert!(
        (actual.0 - expected.0).hypot(actual.1 - expected.1) < 1e-8,
        "{actual:?} != {expected:?}"
    );
}

fn last(c: &Controller) -> HistoryLabel {
    c.history_steps()[c.history_position()].label
}

#[test]
fn drag_uses_document_units_and_first_drag_can_copy() {
    let mut c = selected_pixels();
    c.zoom_at(0., 0., 2.).unwrap();
    c.set_input_modifiers(InputModifiers {
        control: true,
        ..InputModifiers::default()
    })
    .unwrap();
    let history = c.history_position();
    c.pointer_down(80., 84.).unwrap();
    c.pointer_move(90., 90.).unwrap();
    c.pointer_move(100., 94.).unwrap();
    assert_eq!(c.history_position(), history);
    assert_near(resize(&c, ResizeHandle::TopLeft), (80., 70.));
    c.pointer_up().unwrap();
    assert_eq!(c.document().floating_bounds(), Some((40, 35, 40, 24)));
    assert_eq!(c.history_position(), history + 1);
    assert_eq!(last(&c), HistoryLabel::MovePixels);
    let sampler = c.document().sampler(true);
    assert_eq!(sampler.pixel(42, 42).a, 255);
    assert_eq!(sampler.pixel(62, 52).a, 255);
}

#[test]
fn ctrl_on_a_later_drag_does_not_change_cut_into_copy() {
    let mut c = selected_pixels();
    move_drag(&mut c, (40., 42.), (70., 42.));
    c.set_input_modifiers(InputModifiers {
        control: true,
        ..InputModifiers::default()
    })
    .unwrap();
    move_drag(&mut c, (70., 42.), (100., 42.));
    let sampler = c.document().sampler(true);
    assert_eq!(sampler.pixel(42, 42).a, 0);
    assert_eq!(sampler.pixel(72, 42).a, 0);
    assert_eq!(sampler.pixel(102, 42).a, 255);
}

#[test]
fn scaling_pins_the_opposite_corner_and_reacts_to_live_modifiers() {
    let mut c = selected_pixels();
    let (x, y) = resize(&c, ResizeHandle::BottomRight);
    c.pointer_down(x, y).unwrap();
    c.pointer_move(x + 40., y + 12.).unwrap();
    assert_near(resize(&c, ResizeHandle::TopLeft), (30., 30.));
    assert_near(resize(&c, ResizeHandle::BottomRight), (110., 66.));
    c.set_aspect_lock(true).unwrap();
    let (right, bottom) = resize(&c, ResizeHandle::BottomRight);
    assert_near(resize(&c, ResizeHandle::TopLeft), (30., 30.));
    assert!(((right - 30.) / (bottom - 30.) - 40. / 24.).abs() < 1e-8);
    c.set_input_modifiers(InputModifiers {
        alt: true,
        ..InputModifiers::default()
    })
    .unwrap();
    assert_near(resize(&c, ResizeHandle::TopLeft), (-10., 18.));
    assert_near(resize(&c, ResizeHandle::BottomRight), (110., 66.));
    c.pointer_up().unwrap();
    assert_eq!(last(&c), HistoryLabel::MovePixels);
}

#[test]
fn right_drag_rotates_handles_and_shift_snaps_motion() {
    let mut c = selected_pixels();
    let history = c.history_position();
    rotate_drag(&mut c, (70., 42.), (50., 62.));
    assert_near(resize(&c, ResizeHandle::TopLeft), (62., 22.));
    assert_near(resize(&c, ResizeHandle::Right), (50., 62.));
    assert_eq!(c.hover_cursor(50., 62.), EditCursor::ResizeVertical);
    assert_eq!(c.history_position(), history + 1);
    let (sin, cos) = 7_f64.to_radians().sin_cos();
    rotate_drag(&mut c, (70., 42.), (50. + 20. * cos, 42. + 20. * sin));
    c.set_aspect_lock(true).unwrap();
    let (sin, cos) = 22_f64.to_radians().sin_cos();
    rotate_drag(&mut c, (70., 42.), (50. + 20. * cos, 42. + 20. * sin));
    let (sin, cos) = 120_f64.to_radians().sin_cos();
    assert_near(
        resize(&c, ResizeHandle::Right),
        (50. + 20. * cos, 42. + 20. * sin),
    );
}

#[test]
fn moving_the_pivot_requires_no_history_and_changes_rotation_center() {
    let mut c = selected_pixels();
    let history = c.history_position();
    move_drag(&mut c, (50., 42.), (40., 42.));
    assert_eq!(c.rotation_pivot(), Some(Point::new(40., 42.)));
    assert_eq!(c.history_position(), history);
    assert!(!c.has_floating());
    rotate_drag(&mut c, (60., 42.), (40., 62.));
    assert_near(resize(&c, ResizeHandle::TopLeft), (52., 32.));
    assert_near(handle(&c, HandleKind::Pivot), (40., 42.));
}

#[test]
fn arrows_move_or_rotate_in_separate_history_entries() {
    let mut c = selected_pixels();
    let history = c.history_position();
    c.keyboard_transform(1, 0, false, false).unwrap();
    assert_eq!(c.document().floating_bounds(), Some((31, 30, 40, 24)));
    c.keyboard_transform(1, 0, false, true).unwrap();
    assert_eq!(c.document().floating_bounds(), Some((41, 30, 40, 24)));
    c.pointer_down_with_button(81., 42., PointerButton::Secondary)
        .unwrap();
    c.keyboard_transform(1, 0, true, false).unwrap();
    c.set_aspect_lock(true).unwrap();
    c.keyboard_transform(1, 0, true, false).unwrap();
    c.pointer_up().unwrap();
    let (sin, cos) = 16_f64.to_radians().sin_cos();
    assert_near(
        resize(&c, ResizeHandle::Right),
        (61. + 20. * cos, 42. + 20. * sin),
    );
    assert_eq!(c.history_position(), history + 4);
    assert!(
        c.history_steps()[history + 1..]
            .iter()
            .all(|step| step.label == HistoryLabel::MovePixels)
    );
}

#[test]
fn handles_use_the_canvas_without_a_selection() {
    let mut c = Controller::new(160, 120).unwrap();
    for tool in [
        Tool::Rectangle,
        Tool::Pan,
        Tool::Eyedropper,
        Tool::Brush,
        Tool::Eraser,
    ] {
        c.set_tool(tool).unwrap();
        assert!(c.handle_positions().is_empty());
    }
    c.set_tool(Tool::MovePixels).unwrap();
    let expected = ResizeHandle::ALL
        .into_iter()
        .map(HandleKind::Resize)
        .chain([HandleKind::Pivot]);
    assert!(
        c.handle_positions()
            .into_iter()
            .map(|h| h.kind)
            .eq(expected)
    );
    assert_near(resize(&c, ResizeHandle::TopLeft), (0., 0.));
    assert_near(resize(&c, ResizeHandle::BottomRight), (160., 120.));
    assert_eq!(c.hover_cursor(80., 60.), EditCursor::Pivot);
    assert_eq!(c.hover_cursor(40., 60.), EditCursor::Move);
    assert_eq!(c.hover_cursor(-40., 60.), EditCursor::Draw);
}

#[test]
fn capture_loss_commits_while_escape_cancels_only_the_live_drag() {
    let mut c = selected_pixels();
    let history = c.history_position();
    c.pointer_down(40., 42.).unwrap();
    c.pointer_move(50., 47.).unwrap();
    c.cancel_pointer().unwrap();
    assert!(!c.is_dragging());
    c.cancel_pointer().unwrap();
    assert_eq!(c.document().floating_bounds(), Some((40, 35, 40, 24)));
    assert_eq!(c.history_position(), history + 1);
    c.pointer_down(50., 47.).unwrap();
    c.pointer_move(70., 67.).unwrap();
    c.cancel();
    assert!(!c.is_dragging());
    assert_eq!(c.document().floating_bounds(), Some((40, 35, 40, 24)));
    assert_eq!(c.history_position(), history + 1);
    c.cancel();
    assert!(!c.has_floating());
    assert_eq!(c.history_position(), history + 2);
    assert_eq!(last(&c), HistoryLabel::FinishPixels);
}

#[test]
fn finish_and_switching_tools_bake_the_latest_placement() {
    let mut c = selected_pixels();
    c.pointer_down(40., 42.).unwrap();
    c.pointer_move(50., 47.).unwrap();
    assert!(c.commit().unwrap());
    assert!(!c.is_dragging());
    assert!(!c.has_floating());
    assert_eq!(last(&c), HistoryLabel::FinishPixels);
    assert!(!c.commit().unwrap());
    c.keyboard_transform(1, 0, false, false).unwrap();
    let history = c.history_position();
    c.set_tool(Tool::Brush).unwrap();
    assert!(!c.has_floating());
    assert_eq!(c.history_position(), history + 1);
    assert_eq!(last(&c), HistoryLabel::FinishPixels);
    assert!(c.handle_positions().is_empty());
}

#[test]
fn resampling_updates_the_composite_and_applies_to_replaced_documents() {
    let mut c = selected_pixels();
    assert_eq!(c.document().pixel_resampling(), Resampling::Bicubic);
    move_drag(&mut c, (40., 42.), (40.4, 42.));
    let before = c.document().composite(true);
    let history = c.history_position();
    c.set_settings(ToolSettings {
        pixel_resampling: Resampling::Nearest,
        ..c.settings()
    })
    .unwrap();
    assert_eq!(c.history_position(), history);
    assert_ne!(c.document().composite(true), before);
    c.replace_document(hoshi_core::Document::new(20, 20).unwrap());
    assert_eq!(c.document().pixel_resampling(), Resampling::Nearest);
    c.new_image(20, 20, 96., Color::TRANSPARENT).unwrap();
    assert_eq!(c.document().pixel_resampling(), Resampling::Nearest);
}

#[test]
fn pixel_resize_cursors_follow_both_axes_of_a_rotated_selection() {
    use EditCursor::{
        ResizeDiagonalBackward as Back, ResizeDiagonalForward as Forward,
        ResizeHorizontal as Horizontal, ResizeVertical as Vertical,
    };
    let mut c = selected_pixels();
    // Starting at top left, opposite handles share a cursor. The diagonal
    // bisects the axes regardless of side lengths, switching only after 22.5°.
    for (angle, cursors) in [
        (0, [Back, Vertical, Forward, Horizontal]),
        (15, [Back, Vertical, Forward, Horizontal]),
        (30, [Vertical, Forward, Horizontal, Back]),
    ] {
        if angle != 0 {
            c.set_aspect_lock(true).unwrap();
            c.keyboard_transform(0, 1, true, false).unwrap();
        }
        for (i, kind) in ResizeHandle::ALL.into_iter().enumerate() {
            let (x, y) = resize(&c, kind);
            assert_eq!(c.hover_cursor(x, y), cursors[i % 4], "{kind:?} at {angle}°");
        }
    }
}

#[test]
fn pixel_rotation_and_pivot_cursors_persist_during_the_drag() {
    let mut c = selected_pixels();
    // The frame spans (30,30)..(70,54). Just outside a corner, pixels
    // require the secondary button to rotate, unlike editable shapes.
    assert_eq!(c.hover_cursor(40., 42.), EditCursor::Move);
    assert_eq!(c.hover_cursor(50., 42.), EditCursor::Pivot);
    assert_eq!(c.hover_cursor(79., 63.), EditCursor::Draw);
    c.pointer_down_with_button(79., 63., PointerButton::Secondary)
        .unwrap();
    assert_eq!(c.hover_cursor(40., 42.), EditCursor::Rotate);
    c.pointer_up().unwrap();
    c.pointer_down(50., 42.).unwrap();
    assert_eq!(c.hover_cursor(70., 54.), EditCursor::Pivot);
    c.pointer_up().unwrap();
    assert_eq!(c.hover_cursor(70., 54.), EditCursor::ResizeDiagonalBackward);
}

#[test]
fn each_pixel_handle_reflects_past_its_opposite_with_and_without_shift() {
    use ResizeHandle::*;
    // Hand-computed (origin x, origin y, signed width, signed height).
    // Drag 16 beyond the opposite x and 48 beyond the opposite y. Shift
    // projects (16,48) onto the 2:1 diagonal, giving (32,16). An edge
    // instead determines the scale alone and pins the opposite midpoint.
    for (kind, [tx, ty], free, locked) in [
        (
            TopLeft,
            [112, 112],
            [112, 112, -16, -48],
            [128, 80, -32, -16],
        ),
        (Top, [72, 112], [32, 112, 64, -48], [16, 112, 96, -48]),
        (TopRight, [16, 112], [32, 112, -16, -48], [32, 80, -32, -16]),
        (Right, [16, 56], [32, 32, -16, 32], [32, 44, -16, 8]),
        (
            BottomRight,
            [16, -16],
            [32, 32, -16, -48],
            [32, 32, -32, -16],
        ),
        (Bottom, [72, -16], [32, 32, 64, -48], [16, 32, 96, -48]),
        (
            BottomLeft,
            [112, -16],
            [112, 32, -16, -48],
            [128, 32, -32, -16],
        ),
        (Left, [112, 56], [112, 32, -16, 32], [112, 44, -16, 8]),
    ] {
        for (shift, [x, y, w, h]) in [(false, free), (true, locked)] {
            let mut c = selected_pixels();
            c.select(
                SelectionArea::Rectangle {
                    x: 32.,
                    y: 32.,
                    width: 64.,
                    height: 32.,
                },
                SelectionMode::Replace,
            )
            .unwrap();
            c.set_aspect_lock(shift).unwrap();
            let start = resize(&c, kind);
            move_drag(&mut c, start, (f64::from(tx), f64::from(ty)));
            assert_eq!(
                c.document().floating_frame().unwrap().coefficients(),
                [w, 0, 0, h, x, y].map(f64::from),
                "{kind:?} shift={shift}"
            );
        }
    }
}

#[test]
fn pixel_arrows_translate_the_raster_in_document_units() {
    let original = selected_pixels();
    let before = original.document().sampler(true);
    for (shift, control, step) in [(false, false, 1), (true, false, 1), (false, true, 10)] {
        let mut c = selected_pixels();
        c.zoom_at(0., 0., 4.).unwrap();
        c.set_aspect_lock(shift).unwrap();
        c.keyboard_transform(0, 0, false, control).unwrap();
        assert!(!c.has_floating());
        // Compare the translated patch to the original, including its transparent
        // border. Only Ctrl changes the one-pixel step to ten.
        c.keyboard_transform(0, -1, false, control).unwrap();
        assert_eq!(
            c.document().floating_bounds(),
            Some((30, 30 - step, 40, 24))
        );
        c.keyboard_transform(1, 0, false, control).unwrap();
        assert_eq!(
            c.document().floating_bounds(),
            Some((30 + step, 30 - step, 40, 24))
        );
        let after = c.document().sampler(true);
        let step = u32::try_from(step).unwrap();
        for y in 30..54 {
            for x in 30..70 {
                assert_eq!(after.pixel(x + step, y - step), before.pixel(x, y));
            }
        }
    }
}

#[test]
fn paste_switches_to_move_pixels_and_drag_then_finish_places_the_image() {
    let mut c = Controller::new(160, 120).unwrap();
    c.new_image(160, 120, 96., Color::TRANSPARENT).unwrap();
    let ink = Color::rgba(20, 60, 90, 255);
    c.paste(&PixelStore::new(40, 40, ink)).unwrap();
    assert_eq!(c.tool(), Tool::MovePixels);
    assert_eq!(last(&c), HistoryLabel::Paste);
    assert_eq!(c.document().floating_bounds(), Some((0, 0, 40, 40)));
    move_drag(&mut c, (12., 12.), (62., 42.));
    assert_eq!(c.document().floating_bounds(), Some((50, 30, 40, 40)));
    assert_eq!(
        c.document().composite_pixel(12, 12, false),
        Color::TRANSPARENT
    );
    assert_eq!(c.document().composite_pixel(62, 42, false), ink);
    assert!(c.commit().unwrap());
    assert!(!c.has_floating());
    assert_eq!(c.document().layers()[0].pixels().get(62, 42), ink);
}

#[test]
fn rejected_paste_keeps_the_tool_and_finishes_the_live_edit_only() {
    let mut c = Controller::new(160, 120).unwrap();
    c.set_tool(Tool::Brush).unwrap();
    let position = c.history_position();
    c.pointer_down(20., 20.).unwrap();
    c.pointer_move(40., 40.).unwrap();
    let oversized = PixelStore::new(c.document().width() + 1, 1, Color::TRANSPARENT);
    assert!(c.paste(&oversized).is_err());
    assert_eq!(c.tool(), Tool::Brush);
    assert_eq!(c.history_position(), position + 1);
    assert_eq!(last(&c), HistoryLabel::Brush);
    assert!(!c.has_floating());
    let before = c.document().snapshot();
    assert!(c.paste(&oversized).is_err());
    assert_eq!(c.document().snapshot(), before);
    assert_eq!(c.history_position(), position + 1);
}

#[test]
fn oversized_paste_preserves_floating_placement_and_redo() {
    let mut c = Controller::new(160, 120).unwrap();
    let ink = Color::rgba(20, 60, 90, 255);
    c.paste(&PixelStore::new(40, 40, ink)).unwrap();
    move_drag(&mut c, (12., 12.), (62., 42.));
    assert!(c.undo().unwrap());

    assert!(c.paste(&PixelStore::new(161, 1, ink)).is_err());
    assert_eq!(c.document().floating_bounds(), Some((0, 0, 40, 40)));
    assert_eq!(last(&c), HistoryLabel::Paste);
    assert!(c.redo().unwrap());
    assert_eq!(c.document().floating_bounds(), Some((50, 30, 40, 40)));
}

#[test]
fn paste_uses_visible_corner_and_clamps_to_canvas_after_pan_and_zoom() {
    let mut c = Controller::new(160, 120).unwrap();
    c.zoom_at(0., 0., 2.).unwrap();
    c.pan(-81., -211.).unwrap();
    let image = PixelStore::new(30, 20, Color::rgba(20, 60, 90, 255));
    c.paste(&image).unwrap();
    assert_eq!(c.document().floating_bounds(), Some((40, 100, 30, 20)));

    c.pan(100., 220.).unwrap();
    c.paste(&image).unwrap();
    assert_eq!(c.document().floating_bounds(), Some((0, 0, 30, 20)));
    assert!(c.undo().unwrap());
    assert_eq!(c.document().floating_bounds(), Some((40, 100, 30, 20)));
}

#[test]
fn paste_into_new_layer_selects_it_and_finishes_at_the_visible_corner() {
    let mut c = Controller::new(160, 120).unwrap();
    c.zoom_at(0., 0., 2.).unwrap();
    c.pan(-81., -211.).unwrap();
    let ink = Color::rgba(20, 60, 90, 255);
    c.paste_into_new_layer(&PixelStore::new(30, 20, ink), "new")
        .unwrap();
    assert_eq!(c.tool(), Tool::MovePixels);
    assert_eq!(last(&c), HistoryLabel::PasteIntoNewLayer);
    assert_eq!(c.document().selected_layer(), 1);
    assert_eq!(c.document().layers()[1].name(), "new");
    assert_eq!(c.document().floating_bounds(), Some((40, 100, 30, 20)));
    assert!(c.commit().unwrap());
    assert!(!c.has_floating());
    assert_eq!(c.document().layers()[1].pixels().get(40, 100), ink);
}

#[test]
fn invalid_paste_layer_names_preserve_preview_history_and_redo() {
    let mut c = Controller::new(160, 120).unwrap();
    c.add_layer("redo").unwrap();
    assert!(c.undo().unwrap());
    let position = c.history_position();
    c.set_tool(Tool::Rectangle).unwrap();
    move_drag(&mut c, (20., 20.), (40., 40.));
    let preview = c.document().active_shape().unwrap();
    let pixels = PixelStore::new(1, 1, Color::TRANSPARENT);

    for name in ["   ", &"a".repeat(129)] {
        assert_eq!(
            c.paste_into_new_layer(&pixels, name),
            Err(hoshi_controller::ControllerError::InvalidLayerName)
        );
        assert_eq!(c.document().active_shape(), Some(preview));
        assert_eq!(c.history_position(), position);
    }
    c.cancel();
    assert!(c.redo().unwrap());
    assert_eq!(c.document().layers()[1].name(), "redo");
}

#[test]
fn oversized_paste_ends_the_committed_rectangle_drag() {
    let mut c = Controller::new(160, 120).unwrap();
    c.set_tool(Tool::Rectangle).unwrap();
    let position = c.history_position();
    c.pointer_down(20., 20.).unwrap();
    c.pointer_move(40., 40.).unwrap();
    assert!(c.document().active_shape().is_some());

    let oversized = PixelStore::new(161, 1, Color::TRANSPARENT);
    assert!(c.paste(&oversized).is_err());
    assert_eq!(c.tool(), Tool::Rectangle);
    assert_eq!(c.history_position(), position + 1);
    assert!(c.document().active_shape().is_none());

    c.pointer_move(60., 60.).unwrap();
    c.pointer_up().unwrap();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.history_position(), position + 1);
}
