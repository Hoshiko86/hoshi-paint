use hoshi_controller::{
    Controller, ControllerError, EditCursor, HistoryLabel, InputModifiers, PointerButton, Tool,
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

fn rectangle_select_controller() -> Controller {
    let mut controller = Controller::new(40, 32).unwrap();
    controller.set_tool(Tool::RectangleSelect).unwrap();
    controller
}

fn selection_rectangle(x: f64, y: f64, width: f64, height: f64) -> SelectionArea<'static> {
    SelectionArea::Rectangle {
        x,
        y,
        width,
        height,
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
fn rectangle_select_latches_all_five_modes_and_previews_the_combined_outline() {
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
        let mut controller = rectangle_select_controller();
        let mut expected = Controller::new(40, 32).unwrap();
        let original = selection_rectangle(2., 4., 10., 10.);
        controller.select(original, Replace).unwrap();
        expected.select(original, Replace).unwrap();
        expected
            .select(selection_rectangle(8., 2., 12., 10.), mode)
            .unwrap();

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
