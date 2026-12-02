use hoshi_core::geometry::Point;
use hoshi_core::{
    BrushTip, Color, Document, Error, HistoryLabel, ImageTransform, PixelStore, SelectionArea,
    SelectionMode, StrokeBlend, StrokeStyle, configure_memory_budget, memory_usage,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);
const CLEAR: Color = Color::TRANSPARENT;

fn fixture(selected: bool) -> Document {
    let mut pixels = PixelStore::new(20, 16, CLEAR);
    pixels.set(2, 3, RED).unwrap();
    pixels.set(3, 3, BLUE).unwrap();
    let mut doc = Document::from_pixels(20, 16, 96., pixels).unwrap();
    if selected {
        doc.select(
            SelectionArea::Rectangle {
                x: 2.,
                y: 3.,
                width: 2.,
                height: 1.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
    }
    doc
}

fn label(doc: &Document) -> HistoryLabel {
    doc.history_step(doc.history_position()).unwrap().label
}

#[test]
fn lifting_moves_the_selection_and_leaves_stored_pixels_until_finish() {
    let mut doc = fixture(true);
    assert!(!doc.finish_pixels().unwrap());
    let before = doc.undo_len();
    doc.move_pixels(10., 5., false).unwrap();
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(label(&doc), HistoryLabel::MovePixels);
    assert_eq!(doc.composite_pixel(2, 3, false), CLEAR);
    assert_eq!(doc.composite_pixel(12, 8, false), RED);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
    assert_eq!(doc.selection_bounds(), Some((12, 8, 14, 9)));
    assert_eq!(doc.floating_bounds(), Some((12, 8, 2, 1)));
    assert!(doc.finish_pixels().unwrap());
    assert!(!doc.has_floating());
    assert_eq!(doc.undo_len(), before + 2);
    assert_eq!(label(&doc), HistoryLabel::FinishPixels);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), CLEAR);
    assert_eq!(doc.layers()[0].pixels().get(12, 8), RED);
}

#[test]
fn moving_and_finishing_round_trip_through_disk_history() {
    let mut doc = fixture(true);
    let before = doc.history_position();
    doc.move_pixels(4., 0., false).unwrap();
    let first = doc.try_composite(false).unwrap();
    doc.move_pixels(13., 0., true).unwrap();
    let second = doc.try_composite(false).unwrap();
    assert_eq!(doc.floating_bounds(), Some((19, 3, 2, 1)));
    assert_eq!(doc.composite_pixel(19, 3, false), RED);
    assert_eq!(doc.composite_pixel(2, 3, false), CLEAR);
    doc.finish_pixels().unwrap();
    assert_eq!(doc.try_composite(false).unwrap(), second);
    for index in 0..12 {
        doc.rename_layer(0, format!("layer {index}")).unwrap();
    }
    let last = doc.history_position();
    doc.go_to_history_step(before + 2).unwrap();
    assert!(doc.has_floating());
    assert_eq!(doc.try_composite(false).unwrap(), second);
    assert_eq!(doc.selection_bounds(), Some((19, 3, 20, 4)));
    assert!(doc.undo().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), first);
    assert!(doc.undo().unwrap());
    assert!(!doc.has_floating());
    assert!(doc.redo().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), first);
    doc.go_to_history_step(last).unwrap();
    assert!(!doc.has_floating());
    assert_eq!(doc.layers()[0].pixels().get(19, 3), RED);
}

#[test]
fn zero_offset_copy_preserves_semitransparent_pixels() {
    let translucent = Color::rgba(200, 100, 50, 128);
    let mut doc = Document::new_with_background(3, 3, 96., translucent).unwrap();
    doc.begin_pixel_drag(true).unwrap();
    assert_eq!(doc.composite_pixel(1, 1, true), translucent);
    doc.end_pixel_drag().unwrap();
    assert_eq!(doc.composite_pixel(1, 1, false), translucent);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(1, 1), translucent);
}

#[test]
fn whole_layer_copy_keeps_original_and_uses_fractional_sampling() {
    let mut doc = fixture(false);
    doc.move_pixels(5.5, 0., true).unwrap();
    assert_eq!(doc.floating_bounds(), Some((5, 0, 21, 16)));
    assert_eq!(doc.composite_pixel(2, 3, false), RED);
    assert_eq!(
        doc.composite_pixel(7, 3, false),
        Color::rgba(255, 0, 0, 128)
    );
    assert_eq!(
        doc.composite_pixel(8, 3, false),
        Color::rgba(128, 0, 128, 255)
    );
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
}

fn stroke(doc: &mut Document) -> Result<(), Error> {
    let style = StrokeStyle {
        tip: BrushTip::DEFAULT,
        blend: StrokeBlend::Paint(RED),
    };
    doc.begin_stroke(style, Point::new(12.5, 8.5))?;
    doc.commit_stroke()?;
    Ok(())
}

#[test]
fn brush_layer_and_image_commands_finish_floating_pixels_first() {
    type Edit = fn(&mut Document) -> Result<(), Error>;
    let edits: [(Edit, HistoryLabel); 3] = [
        (stroke, HistoryLabel::Brush),
        (|doc| doc.add_layer("top").map(drop), HistoryLabel::AddLayer),
        (
            |doc| doc.transform_image(ImageTransform::Rotate180),
            HistoryLabel::Rotate180,
        ),
    ];
    for (edit, expected) in edits {
        let mut doc = fixture(true);
        doc.move_pixels(10., 5., false).unwrap();
        let position = doc.history_position();
        edit(&mut doc).unwrap();
        assert!(!doc.has_floating());
        assert_eq!(
            doc.history_step(position + 1).unwrap().label,
            HistoryLabel::FinishPixels
        );
        assert_eq!(label(&doc), expected);
    }
}

#[test]
fn failed_finish_leaves_pixels_selection_and_history_unchanged() {
    const CHILD: &str = "HOSHI_FLOATING_FINISH_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "floating::failed_finish_leaves_pixels_selection_and_history_unchanged",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        return;
    }
    let mut doc = fixture(true);
    doc.move_pixels(10., 5., false).unwrap();
    let before = doc.try_composite(false).unwrap();
    let bounds = doc.selection_bounds();
    let position = doc.history_position();
    let budget = hoshi_core::memory_budget();
    configure_memory_budget(memory_usage()).unwrap();
    let result = doc.rename_layer(0, "must not run");
    configure_memory_budget(budget).unwrap();
    assert_eq!(result, Err(Error::MemoryLimit));
    assert!(doc.has_floating());
    assert_eq!(doc.try_composite(false).unwrap(), before);
    assert_eq!(doc.selection_bounds(), bounds);
    assert_eq!(doc.history_position(), position);
    assert_eq!(doc.layers()[0].name(), "Background");
}

#[test]
fn live_drag_previews_cancels_and_commits_once() {
    let mut doc = fixture(true);
    let position = doc.history_position();
    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag(4., 0.).unwrap();
    assert_eq!(doc.composite_pixel(6, 3, true), RED);
    assert_eq!(doc.composite_pixel(6, 3, false), CLEAR);
    assert_eq!(doc.history_position(), position);
    assert_eq!(doc.move_pixels(3., 0., false), Err(Error::ActivePixelDrag));
    assert_eq!(doc.finish_pixels(), Err(Error::ActivePixelDrag));
    doc.cancel_pixel_drag();
    assert_eq!(doc.composite_pixel(2, 3, true), RED);
    assert!(!doc.has_floating());
    doc.begin_pixel_drag(true).unwrap();
    doc.update_pixel_drag(6., 0.).unwrap();
    doc.update_pixel_drag(8., 0.).unwrap();
    doc.end_pixel_drag().unwrap();
    assert_eq!(doc.history_position(), position + 1);
    assert_eq!(doc.composite_pixel(10, 3, false), RED);
    assert_eq!(doc.composite_pixel(2, 3, false), RED);
}

#[test]
fn save_serializes_the_finished_pixels_without_modifying_the_document() {
    let mut doc = fixture(true);
    doc.move_pixels(-1.5, -2., false).unwrap();
    let position = doc.history_position();
    let bounds = doc.floating_bounds();
    let loaded = Document::decode_project(&doc.encode_project().unwrap()).unwrap();
    assert!(!loaded.has_floating());
    assert!(!loaded.has_selection());
    assert!(doc.has_floating());
    assert_eq!(doc.floating_bounds(), bounds);
    assert_eq!(doc.history_position(), position);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
    let flattened = doc.flattened_pixels(None).unwrap();
    let composite = doc.try_composite(false).unwrap();
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.snapshot(), loaded.snapshot());
    assert_eq!(flattened.try_to_vec().unwrap(), composite);
}

#[test]
fn an_interior_cut_reports_transparency_for_export_with_opaque_corners() {
    let mut doc = Document::new_with_background(20, 16, 96., RED).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 2.,
            y: 3.,
            width: 2.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    assert!(!doc.has_transparency());
    doc.move_pixels(10., 5., false).unwrap();
    assert!(doc.has_transparency());
    assert_eq!(doc.composite_pixel(0, 0, false), RED);
    let flattened = doc.flattened_pixels(None).unwrap();
    assert_eq!(flattened.get(2, 3), CLEAR);
    assert_eq!(flattened.get(12, 8), RED);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels(), &flattened);
}

#[test]
fn cut_can_move_off_canvas_and_return_with_the_lifted_pixels_intact() {
    let mut doc = fixture(false);
    doc.move_pixels(-23., 0., false).unwrap();
    assert_eq!(doc.floating_bounds(), Some((-23, 0, 20, 16)));
    assert!(!doc.has_selection());
    assert_eq!(doc.composite_pixel(2, 3, false), CLEAR);
    doc.move_pixels(26., 1., false).unwrap();
    assert_eq!(
        doc.move_pixels(f64::NAN, 0., false),
        Err(Error::InvalidShape)
    );
    assert_eq!(doc.composite_pixel(5, 4, false), RED);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(5, 4), RED);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), CLEAR);
}
