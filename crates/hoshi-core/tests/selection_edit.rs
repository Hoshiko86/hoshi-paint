use hoshi_core::{
    Color, CopySource, Document, Error, HistoryLabel, MemoryReservation, SelectionArea,
    SelectionMode,
    geometry::{Affine, Frame, Point},
    memory_budget, memory_usage,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);
const CLEAR_WHITE: Color = Color::rgba(255, 255, 255, 0);

// Both shapes cover eight of sixteen samples at (32, 16).
const RECTANGLE: SelectionArea<'static> = SelectionArea::Rectangle {
    x: 16.,
    y: 16.5,
    width: 32.,
    height: 32.,
};
const ELLIPSE: SelectionArea<'static> = SelectionArea::Ellipse(Frame {
    center: Point::new(32., 32.5),
    width: 32.,
    height: 32.,
    angle_degrees: 0.,
    flip_horizontal: false,
    flip_vertical: false,
});

fn layers() -> Document {
    let mut doc = Document::new_with_background(64, 64, 144., RED).unwrap();
    doc.add_layer("ink").unwrap();
    assert!(doc.fill_selection(BLUE).unwrap());
    doc
}

type Command = fn(&mut Document) -> Result<bool, Error>;

const COMMANDS: [(Command, HistoryLabel, Color, Color); 3] = [
    (
        Document::erase_selection,
        HistoryLabel::EraseSelection,
        Color::TRANSPARENT,
        Color::rgba(0, 0, 255, 127),
    ),
    (
        Document::cut_selection,
        HistoryLabel::Cut,
        CLEAR_WHITE,
        Color::rgba(0, 0, 255, 127),
    ),
    (
        |doc| doc.fill_selection(RED),
        HistoryLabel::FillSelection,
        RED,
        Color::rgba(128, 0, 127, 255),
    ),
];

fn check_edit(
    doc: &mut Document,
    command: Command,
    label: HistoryLabel,
    check: impl FnOnce(&Document),
) {
    let before = doc.snapshot();
    let selection = doc.selection_contours();
    let position = doc.undo_len();
    assert!(command(doc).unwrap());
    assert_eq!(doc.undo_len(), position + 1);
    assert_eq!(doc.history_step(position + 1).unwrap().label, label);
    check(doc);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.snapshot(), before);
    assert_eq!(doc.selection_contours(), selection);
}

#[test]
fn active_layer_commands_blend_edges_and_restore_selection_on_undo() {
    for area in [RECTANGLE, ELLIPSE] {
        let mut doc = layers();
        doc.select(area, SelectionMode::Replace).unwrap();
        let selection = doc.selection_contours();
        for (command, label, inside, edge) in COMMANDS {
            check_edit(&mut doc, command, label, |doc| {
                let pixels = doc.layers()[1].pixels();
                assert_eq!(pixels.get(32, 32), inside);
                assert_eq!(pixels.get(32, 16), edge);
                assert_eq!(pixels.get(15, 32), BLUE);
                assert_eq!(doc.layers()[0].pixels().get(32, 32), RED);
                if area == ELLIPSE {
                    assert_eq!(pixels.get(16, 16), BLUE);
                }
                if label == HistoryLabel::FillSelection {
                    assert_eq!(doc.selection_contours(), selection);
                } else {
                    assert!(!doc.has_selection());
                }
            });
        }
    }
}

#[test]
fn collapsed_selection_preview_cannot_crop_the_document() {
    let mut doc = layers();
    let strip = SelectionArea::Rectangle {
        x: 0.,
        y: 4.,
        width: 1.,
        height: 8.,
    };
    doc.select(strip, SelectionMode::Replace).unwrap();
    let before = (doc.width(), doc.height(), doc.undo_len());
    doc.begin_selection_drag().unwrap();
    // Both x edges round to 16 despite the invertible transform.
    let transform = Affine::from_coefficients([1e-15, 0., 0., 1., 16., 0.]);
    doc.update_selection_drag_transform(transform).unwrap();
    assert_eq!(doc.selection_bounds(), None);
    assert!(!doc.crop_to_selection().unwrap());
    assert_eq!((doc.width(), doc.height(), doc.undo_len()), before);
    assert!(!doc.end_selection_drag().unwrap());
    assert_eq!(doc.selection_bounds(), Some((0, 4, 1, 12)));
}

#[test]
fn crop_preserves_a_one_pixel_wide_selection_after_clipping() {
    let mut doc = layers();
    let strip = SelectionArea::Rectangle {
        x: -1.,
        y: 4.,
        width: 2.,
        height: 8.,
    };
    doc.select(strip, SelectionMode::Replace).unwrap();
    assert!(doc.crop_to_selection().unwrap());
    assert_eq!((doc.width(), doc.height()), (1, 8));
}

#[test]
fn crop_masks_every_layer_in_document_coordinates() {
    for area in [RECTANGLE, ELLIPSE] {
        let mut doc = layers();
        doc.select(area, SelectionMode::Replace).unwrap();
        check_edit(
            &mut doc,
            Document::crop_to_selection,
            HistoryLabel::CropToSelection,
            |doc| {
                assert!(!doc.has_selection());
                assert_eq!((doc.width(), doc.height()), (32, 33));
                assert_eq!(doc.resolution(), 144.);
                for (layer, color) in doc.layers().iter().zip([RED, BLUE]) {
                    let pixels = layer.pixels();
                    assert_eq!(pixels.get(16, 16), color);
                    let edge = Color::rgba(color.r, color.g, color.b, 128);
                    assert_eq!(pixels.get(16, 0), edge);
                    assert_eq!(
                        pixels.get(0, 0),
                        if area == ELLIPSE {
                            Color::TRANSPARENT
                        } else {
                            edge
                        }
                    );
                }
            },
        );
    }
}

#[test]
fn absent_selection_targets_the_whole_active_layer_and_repeated_edits_are_noops() {
    for (command, label, color, _) in COMMANDS {
        let mut doc = layers();
        check_edit(&mut doc, command, label, |doc| {
            assert_eq!(doc.layers()[0].pixels().get(0, 0), RED);
            let pixels = doc.layers()[1].pixels();
            assert_eq!(pixels.get(0, 0), color);
            assert_eq!(pixels.get(63, 63), color);
        });
        assert!(doc.redo().unwrap());
        let history = doc.history_steps();
        assert!(!command(&mut doc).unwrap());
        assert!(!doc.crop_to_selection().unwrap());
        assert_eq!(doc.history_steps(), history);
    }
}

#[test]
fn unchanged_pixels_only_create_history_when_deselecting() {
    let mut doc = layers();
    doc.select(ELLIPSE, SelectionMode::Replace).unwrap();
    let history = doc.history_steps();
    assert!(!doc.fill_selection(BLUE).unwrap());
    assert_eq!(doc.history_steps(), history);
    doc.select_all().unwrap();
    check_edit(
        &mut doc,
        Document::crop_to_selection,
        HistoryLabel::CropToSelection,
        |doc| {
            assert!(!doc.has_selection());
            assert_eq!((doc.width(), doc.height()), (64, 64));
        },
    );
    doc.fill_selection(Color::TRANSPARENT).unwrap();
    check_edit(
        &mut doc,
        Document::erase_selection,
        HistoryLabel::EraseSelection,
        |doc| {
            assert!(!doc.has_selection());
        },
    );
}

#[test]
fn memory_failure_preserves_pixels_selection_and_redo() {
    // Exhaust the shared budget in a separate process to isolate concurrent tests.
    const CHILD: &str = "HOSHI_SELECTION_EDIT_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "selection_edit::memory_failure_preserves_pixels_selection_and_redo",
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

    let mut doc = layers();
    doc.select(ELLIPSE, SelectionMode::Replace).unwrap();
    doc.move_pixels(0., 0., true).unwrap();
    doc.finish_pixels().unwrap();
    doc.undo().unwrap();
    let before = doc.snapshot();
    let selection = doc.selection_contours();
    let history = doc.history_steps();
    let reservation = MemoryReservation::new(memory_budget() - memory_usage()).unwrap();
    for source in [CopySource::Layer, CopySource::Flattened] {
        assert_eq!(doc.copy_pixels(source), Err(Error::MemoryLimit));
    }
    for (command, ..) in COMMANDS {
        assert_eq!(command(&mut doc), Err(Error::MemoryLimit));
    }
    assert_eq!(doc.crop_to_selection(), Err(Error::MemoryLimit));
    drop(reservation);
    assert!(before.same_storage_as(&doc));
    assert_eq!(doc.selection_contours(), selection);
    assert_eq!(doc.history_steps(), history);
    assert!(doc.redo().unwrap());
}

#[test]
fn crop_uses_the_finished_placement_and_undo_can_return_to_floating_pixels() {
    let mut doc = layers();
    doc.select(
        SelectionArea::Rectangle {
            x: 18.,
            y: 21.,
            width: 1.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    doc.fill_selection(RED).unwrap();
    doc.select(RECTANGLE, SelectionMode::Replace).unwrap();
    doc.move_pixels(6., 3., false).unwrap();
    let before = doc.snapshot();
    let position = doc.undo_len();

    assert!(doc.crop_to_selection().unwrap());
    assert_eq!(doc.undo_len(), position + 2);
    assert_eq!(
        doc.history_step(position + 1).unwrap().label,
        HistoryLabel::FinishPixels
    );
    assert_eq!(
        doc.history_step(position + 2).unwrap().label,
        HistoryLabel::CropToSelection
    );
    assert_eq!(doc.layers()[1].pixels().get(2, 5), RED);
    assert_eq!(doc.layers()[1].pixels().get(3, 5), BLUE);
    assert!(doc.undo().unwrap());
    assert!(!doc.has_floating());
    assert_eq!(doc.layers()[1].pixels().get(24, 24), RED);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.snapshot(), before);
}

#[test]
fn copy_crops_layer_and_composite_to_the_same_rectangle() {
    let mut doc = layers();
    doc.select(
        SelectionArea::Rectangle {
            x: 12.,
            y: 9.,
            width: 2.,
            height: 3.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    doc.fill_selection(Color::rgba(0, 255, 0, 128)).unwrap();
    doc.deselect_all().unwrap();
    assert_eq!(
        &doc.copy_pixels(CopySource::Layer).unwrap(),
        doc.layers()[1].pixels()
    );

    doc.select(
        SelectionArea::Rectangle {
            x: 11.,
            y: 8.,
            width: 5.,
            height: 4.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let history = doc.history_steps();
    let layer = doc.copy_pixels(CopySource::Layer).unwrap();
    let flattened = doc.copy_pixels(CopySource::Flattened).unwrap();
    assert_eq!((layer.width(), layer.height()), (5, 4));
    assert_eq!((flattened.width(), flattened.height()), (5, 4));
    for y in 0..4 {
        for x in 0..5 {
            assert_eq!(layer.get(x, y), doc.layers()[1].pixels().get(x + 11, y + 8));
            assert_eq!(
                flattened.get(x, y),
                doc.composite_pixel(x + 11, y + 8, false)
            );
        }
    }
    assert_ne!(layer.get(1, 1), flattened.get(1, 1));
    assert_eq!(doc.history_steps(), history);
}

#[test]
fn ellipse_copy_scales_only_alpha_by_antialiased_coverage() {
    let ink = Color::rgba(31, 82, 203, 173);
    let mut doc = Document::new_with_background(64, 64, 144., ink).unwrap();
    doc.select(ELLIPSE, SelectionMode::Replace).unwrap();
    for source in [CopySource::Layer, CopySource::Flattened] {
        let pixels = doc.copy_pixels(source).unwrap();
        assert_eq!((pixels.width(), pixels.height()), (32, 33));
        assert_eq!(pixels.get(0, 0).a, 0);
        assert_eq!(pixels.get(31, 32).a, 0);
        assert_eq!(pixels.get(16, 0), Color { a: 87, ..ink });
        assert_eq!(pixels.get(16, 16), ink);
    }
}
