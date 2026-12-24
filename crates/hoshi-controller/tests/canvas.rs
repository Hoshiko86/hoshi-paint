use hoshi_controller::{
    Anchor, Color, ColorSlot, Controller, ControllerError, HistoryLabel, ImageTransform,
    Resampling, Tool,
};
use hoshi_core::{Error, MAX_DIMENSION, PixelStore};

#[test]
fn rejected_image_edits_preserve_preview_and_successful_edits_commit_before_transforming() {
    let mut c = Controller::new(80, 40).unwrap();
    c.pointer_down(10., 10.).unwrap();
    c.pointer_move(30., 20.).unwrap();
    c.pointer_up().unwrap();
    let preview = c.document().active_shape();
    let pixels = c.composite();
    assert!(c.resize_image(0, 40, 96., Resampling::Nearest).is_err());
    assert!(
        c.resize_canvas(
            80,
            40,
            Anchor { row: 4, column: 1 },
            Color::rgba(0, 0, 0, 0)
        )
        .is_err()
    );
    assert_eq!(c.document().active_shape(), preview);
    assert_eq!(c.document().undo_len(), 0);
    c.resize_image(40, 20, 300., Resampling::Nearest).unwrap();
    assert_eq!(c.document().undo_len(), 2);
    assert!(c.document().active_shape().is_none());
    c.undo().unwrap();
    assert_eq!(
        (
            c.document().width(),
            c.document().height(),
            c.document().resolution()
        ),
        (80, 40, 96.)
    );
    assert_eq!(c.composite(), pixels);
    c.redo().unwrap();
    c.transform_image(ImageTransform::RotateClockwise).unwrap();
    assert_eq!((c.document().width(), c.document().height()), (20, 40));
}
#[test]
fn creating_an_image_clears_document_history_but_preserves_workspace_colors() {
    let mut c = Controller::new(20, 20).unwrap();
    c.set_primary_color(Color::rgba(10, 20, 30, 40)).unwrap();
    c.set_secondary_color(Color::rgba(100, 120, 130, 200))
        .unwrap();
    c.set_color_slot(ColorSlot::Secondary);
    c.pointer_down(2., 2.).unwrap();
    c.pointer_move(8., 8.).unwrap();
    c.pointer_up().unwrap();
    c.commit().unwrap();
    c.new_image(40, 30, 144., Color::rgba(255, 255, 255, 255))
        .unwrap();
    assert_eq!(
        (
            c.document().width(),
            c.document().height(),
            c.document().resolution()
        ),
        (40, 30, 144.)
    );
    assert_eq!(c.primary_color(), Color::rgba(10, 20, 30, 40));
    assert_eq!(c.color_slot(), ColorSlot::Secondary);
    assert_eq!(c.document().undo_len(), 0);
    assert!(
        c.composite()
            .iter()
            .all(|c| *c == Color::rgba(255, 255, 255, 255))
    );
}

#[test]
fn unavailable_flatten_does_not_commit_an_editable_shape() {
    let mut c = Controller::new(40, 40).unwrap();
    c.pointer_down(5., 5.).unwrap();
    c.pointer_move(20., 20.).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape();
    c.flatten().unwrap();
    assert_eq!(c.document().active_shape(), shape);
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn expanding_paste_preserves_the_layer_and_undo_keeps_the_growth() {
    let mut c = Controller::new(20, 20).unwrap();
    c.set_tool(Tool::Brush).unwrap();
    c.pointer_down(5., 5.).unwrap();
    c.pointer_move(9., 9.).unwrap();
    c.pointer_up().unwrap();
    let before = c.composite();
    let position = c.history_position();
    c.pan(-4., -6.).unwrap();
    let ink = Color::rgba(20, 60, 90, 255);
    c.paste_expanding_canvas(&PixelStore::new(30, 10, ink))
        .unwrap();

    assert_eq!((c.document().width(), c.document().height()), (30, 20));
    let layer = c.document().layers()[0].pixels();
    for y in 0..20 {
        for x in 0..20 {
            assert_eq!(layer.get(x, y), before[(y * 20 + x) as usize]);
        }
        for x in 20..30 {
            assert_eq!(layer.get(x, y), Color::TRANSPARENT);
        }
    }
    assert_eq!(c.tool(), Tool::MovePixels);
    assert_eq!(c.document().floating_bounds(), Some((0, 0, 30, 10)));
    assert_eq!(c.document().composite_pixel(29, 9, false), ink);
    assert_eq!(c.history_position(), position + 2);
    let steps = c.history_steps();
    assert_eq!(steps[position + 1].label, HistoryLabel::CanvasSize);
    assert_eq!(steps[position + 2].label, HistoryLabel::Paste);

    assert!(c.undo().unwrap());
    assert!(!c.has_floating());
    assert_eq!((c.document().width(), c.document().height()), (30, 20));
}

#[test]
fn fitting_paste_matches_normal_paste_in_a_panned_view() {
    let mut normal = Controller::new(20, 20).unwrap();
    let mut expanding = Controller::new(20, 20).unwrap();
    let pixels = PixelStore::new(10, 8, Color::rgba(20, 60, 90, 255));
    normal.pan(-4., -6.).unwrap();
    expanding.pan(-4., -6.).unwrap();
    normal.paste(&pixels).unwrap();
    expanding.paste_expanding_canvas(&pixels).unwrap();

    assert_eq!(
        expanding.document().snapshot(),
        normal.document().snapshot()
    );
    assert_eq!(
        expanding.document().floating_bounds(),
        normal.document().floating_bounds()
    );
    assert_eq!(expanding.tool(), normal.tool());
    assert_eq!(expanding.history_steps(), normal.history_steps());
}

#[test]
fn invalid_paste_size_preserves_live_shape_and_history() {
    let mut c = Controller::new(20, 20).unwrap();
    c.pointer_down(2., 2.).unwrap();
    c.pointer_move(12., 12.).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape();
    let before = c.document().snapshot();
    let steps = c.history_steps();
    let pixels = PixelStore::new(1, MAX_DIMENSION + 1, Color::TRANSPARENT);

    assert!(c.paste_expanding_canvas(&pixels).is_err());
    assert_eq!(c.document().active_shape(), shape);
    assert_eq!(c.document().snapshot(), before);
    assert_eq!(c.history_steps(), steps);
}

#[test]
fn failed_paste_undoes_canvas_growth() {
    let mut c = Controller::new(20, 20).unwrap();
    let before = c.document().snapshot();
    let pixels = PixelStore::new(0, 30, Color::TRANSPARENT);
    assert_eq!(
        c.paste_expanding_canvas(&pixels),
        Err(ControllerError::Core(Error::InvalidDimensions))
    );
    assert_eq!(c.document().snapshot(), before);
    assert_eq!(c.history_position(), 0);
}
