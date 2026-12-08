use hoshi_controller::{
    Color, Controller, EditCursor, HandleKind, HistoryLabel, InputModifiers, PointerButton,
    Resampling, ResizeHandle, Tool, ToolSettings,
};
use hoshi_core::geometry::Point;
use hoshi_core::{SelectionArea, SelectionMode};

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
