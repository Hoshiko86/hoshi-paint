use hoshi_controller::{
    Controller, EditCursor, HandleKind, HistoryLabel, InputModifiers, PointerButton, ResizeHandle,
    Tool,
};
use hoshi_core::geometry::{Affine, Point};
use hoshi_core::{SelectionArea, SelectionMode};

fn selected() -> Controller {
    let mut c = Controller::new(180, 160).unwrap();
    c.pointer_down(55., 55.).unwrap();
    c.pointer_move(65., 65.).unwrap();
    c.pointer_up().unwrap();
    c.select(
        SelectionArea::Rectangle {
            x: 50.,
            y: 50.,
            width: 40.,
            height: 20.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    c.set_tool(Tool::MoveSelection).unwrap();
    c
}

fn start_move(c: &mut Controller) {
    c.pointer_down(20., 20.).unwrap();
    c.pointer_move(22., 23.).unwrap();
    c.pointer_move(31., 26.).unwrap();
}

fn assert_rotated(c: &Controller, pivot: Point, angle: f64) {
    let rotation = Affine::rotate_about(pivot, angle);
    let contours = c.document().selection_contours();
    for (x, y) in [(50., 50.), (90., 50.), (90., 70.), (50., 70.)] {
        let expected = rotation.apply(Point::new(x, y));
        assert!(
            contours
                .iter()
                .flatten()
                .any(|p| (p.x - expected.x).hypot(p.y - expected.y) < 1e-7)
        );
    }
}

#[test]
fn ctrl_drag_moves_only_the_outline_in_one_step() {
    let mut c = selected();
    let before = c.document().layers()[0].pixels().clone();
    let history = c.history_position();
    c.set_input_modifiers(InputModifiers {
        control: true,
        ..InputModifiers::default()
    })
    .unwrap();
    start_move(&mut c);
    assert_eq!(c.selection_bounds(), Some((61, 56, 101, 76)));
    assert_eq!(c.history_position(), history);
    c.pointer_up().unwrap();
    assert_eq!(c.history_position(), history + 1);
    assert_eq!(
        c.history_steps()[history + 1].label,
        HistoryLabel::MoveSelection
    );
    assert_eq!(c.selection_bounds(), Some((61, 56, 101, 76)));
    assert_eq!(c.document().layers()[0].pixels(), &before);
    assert!(!c.document().has_floating());
}

#[test]
fn shift_corner_resize_preserves_aspect_ratio() {
    let mut c = selected();
    let corner = c
        .handle_positions()
        .into_iter()
        .find(|h| h.kind == HandleKind::Resize(ResizeHandle::BottomRight))
        .unwrap();
    assert_eq!(
        c.hover_cursor(corner.x, corner.y),
        EditCursor::ResizeDiagonalBackward
    );
    c.pointer_down(corner.x, corner.y).unwrap();
    c.pointer_move(corner.x + 45., corner.y + 10.).unwrap();
    c.set_aspect_lock(true).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.selection_bounds(), Some((50, 50, 130, 90)));
}

#[test]
fn right_drag_snaps_when_shift_is_pressed() {
    let mut c = selected();
    c.pointer_down_with_button(90., 60., PointerButton::Secondary)
        .unwrap();
    let (sin, cos) = 19_f64.to_radians().sin_cos();
    c.pointer_move(70. + 20. * cos, 60. + 20. * sin).unwrap();
    assert_eq!(c.hover_cursor(0., 0.), EditCursor::Rotate);
    assert_rotated(&c, Point::new(70., 60.), 19.);
    c.set_aspect_lock(true).unwrap();
    c.pointer_up().unwrap();
    assert_rotated(&c, Point::new(70., 60.), 15.);
}

#[test]
fn dragged_pivot_controls_the_next_rotation() {
    let mut c = selected();
    let history = c.history_position();
    assert_eq!(c.hover_cursor(70., 60.), EditCursor::Pivot);
    c.pointer_down(70., 60.).unwrap();
    c.pointer_move(40., 60.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.history_position(), history);
    assert_eq!(c.rotation_pivot(), Some(Point::new(40., 60.)));
    c.pointer_down_with_button(90., 60., PointerButton::Secondary)
        .unwrap();
    c.pointer_move(40., 110.).unwrap();
    c.pointer_up().unwrap();
    assert_rotated(&c, Point::new(40., 60.), 90.);
}

#[test]
fn escape_discards_the_preview_and_history_is_unchanged() {
    let mut c = selected();
    let history = c.history_position();
    start_move(&mut c);
    assert!(c.document().has_selection_drag());
    c.cancel();
    assert!(!c.document().has_selection_drag());
    assert!(!c.is_dragging());
    assert_eq!(c.selection_bounds(), Some((50, 50, 90, 70)));
    assert_eq!(c.history_position(), history);
}

#[test]
fn arrows_nudge_one_or_ten_pixels_per_entry() {
    let mut c = selected();
    let history = c.history_position();
    c.keyboard_transform(1, 0, false, false).unwrap();
    assert_eq!(c.selection_bounds(), Some((51, 50, 91, 70)));
    assert_eq!(c.history_position(), history + 1);
    c.keyboard_transform(0, -1, false, true).unwrap();
    assert_eq!(c.selection_bounds(), Some((51, 40, 91, 60)));
    assert_eq!(c.history_position(), history + 2);
    assert!(c.undo().unwrap());
    assert_eq!(c.selection_bounds(), Some((51, 50, 91, 70)));
}

#[test]
fn secondary_arrows_rotate_by_one_or_fifteen_degrees() {
    for (shift, angle) in [(false, 1.), (true, 15.)] {
        let mut c = selected();
        let history = c.history_position();
        c.set_aspect_lock(shift).unwrap();
        c.keyboard_transform(1, 0, true, false).unwrap();
        assert_rotated(&c, Point::new(70., 60.), angle);
        assert_eq!(c.history_position(), history + 1);
        assert!(!c.document().has_selection_drag());
    }
}

#[test]
fn no_selection_has_no_handles_or_edits() {
    let mut c = Controller::new(120, 100).unwrap();
    c.set_tool(Tool::MoveSelection).unwrap();
    let history = c.history_position();
    assert!(c.handle_positions().is_empty());
    assert_eq!(c.rotation_pivot(), None);
    assert_eq!(c.hover_cursor(20., 20.), EditCursor::Draw);
    start_move(&mut c);
    assert!(!c.is_dragging());
    c.pointer_up().unwrap();
    c.keyboard_transform(1, 0, false, false).unwrap();
    c.keyboard_transform(0, 1, true, false).unwrap();
    assert_eq!(c.history_position(), history);
    assert!(!c.has_selection());
    assert!(!c.document().has_floating());
}

#[test]
fn floating_pixels_finish_before_drag_or_nudge() {
    for keyboard in [false, true] {
        let mut c = selected();
        c.set_tool(Tool::MovePixels).unwrap();
        c.keyboard_transform(1, 0, false, false).unwrap();
        c.set_tool(Tool::MoveSelection).unwrap();
        assert!(c.undo().unwrap());
        assert!(c.document().has_floating());
        let history = c.history_position();
        if keyboard {
            c.keyboard_transform(1, 0, false, false).unwrap();
            assert_eq!(c.selection_bounds(), Some((52, 50, 92, 70)));
        } else {
            start_move(&mut c);
            c.pointer_up().unwrap();
            assert_eq!(c.selection_bounds(), Some((62, 56, 102, 76)));
        }
        assert!(!c.document().has_floating());
        assert_eq!(c.history_position(), history + 2);
        let steps = c.history_steps();
        assert_eq!(steps[history + 1].label, HistoryLabel::FinishPixels);
        assert_eq!(steps[history + 2].label, HistoryLabel::MoveSelection);
    }
}

#[test]
fn switching_tools_or_finishing_commits_the_drag() {
    for switch in [true, false] {
        let mut c = selected();
        let history = c.history_position();
        start_move(&mut c);
        if switch {
            c.set_tool(Tool::Pencil).unwrap();
        } else {
            assert!(c.commit().unwrap());
        }
        assert!(!c.document().has_selection_drag());
        assert_eq!(c.history_position(), history + 1);
        assert_eq!(c.selection_bounds(), Some((61, 56, 101, 76)));
    }
}
