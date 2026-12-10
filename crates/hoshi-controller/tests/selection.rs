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

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> SelectionArea<'static> {
    SelectionArea::Rectangle {
        x,
        y,
        width,
        height,
    }
}

fn overlay(controller: &Controller, phase: u32) -> hoshi_controller::PreviewImage {
    controller.selection_overlay_into(50, 50, 1., phase)
}

fn overlay_pixel(image: &hoshi_controller::PreviewImage, x: u32, y: u32) -> [u8; 4] {
    image.rgba.as_chunks::<4>().0[(y * image.width + x) as usize]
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

    let hidpi = controller.selection_overlay_into(50, 50, 2., 0);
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
