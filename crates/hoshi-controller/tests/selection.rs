use hoshi_controller::{Controller, ControllerError, HistoryLabel};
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
