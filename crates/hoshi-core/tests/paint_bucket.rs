use hoshi_core::{
    Color, Document, FillPattern, FloodError, FloodMode, FloodSampling, HistoryLabel, PixelStore,
    SelectionArea, SelectionMode, Tolerance, ToleranceAlpha,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const SOURCES: [FloodSampling; 2] = [FloodSampling::Layer, FloodSampling::Image];

fn stripes() -> Document {
    let pixels = PixelStore::from_vec(3, 1, vec![RED, BLUE, RED]).unwrap();
    Document::from_pixels(3, 1, 96., pixels).unwrap()
}

fn row(doc: &Document) -> [Color; 3] {
    let pixels = doc.layers()[doc.selected_layer()].pixels();
    [0, 1, 2].map(|x| pixels.get(x, 0))
}

fn fill(doc: &mut Document, color: Color, mode: FloodMode, sampling: FloodSampling) -> bool {
    doc.paint_bucket(
        (0, 0),
        (FillPattern::Solid, color, BLUE),
        Tolerance::new(0).unwrap(),
        mode,
        ToleranceAlpha::Straight,
        sampling,
    )
    .unwrap()
}

fn select_column(doc: &mut Document, x: f64) {
    doc.select(
        SelectionArea::Rectangle {
            x,
            y: 0.,
            width: 1.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
}

#[test]
fn exact_match_respects_connectivity_for_both_sources() {
    for sampling in SOURCES {
        for (mode, expected) in [
            (FloodMode::Contiguous, [GREEN, BLUE, RED]),
            (FloodMode::Global, [GREEN, BLUE, GREEN]),
        ] {
            let mut doc = stripes();
            assert!(fill(&mut doc, GREEN, mode, sampling));
            assert_eq!(row(&doc), expected);
            assert_eq!(doc.undo_len(), 1);
            assert_eq!(
                doc.history_step(1).unwrap().label,
                HistoryLabel::PaintBucket
            );
            assert!(doc.undo().unwrap());
            assert_eq!(row(&doc), [RED, BLUE, RED]);
        }
    }
}

#[test]
fn image_samples_underlying_stripes_but_paints_only_the_active_layer() {
    let mut doc = stripes();
    doc.add_layer("ink").unwrap();
    assert!(fill(
        &mut doc,
        GREEN,
        FloodMode::Global,
        FloodSampling::Image
    ));
    assert_eq!(row(&doc), [GREEN, Color::TRANSPARENT, GREEN]);
    assert_eq!(doc.layers()[0].pixels().get(0, 0), RED);
    assert!(doc.undo().unwrap());
    assert!(fill(
        &mut doc,
        GREEN,
        FloodMode::Global,
        FloodSampling::Layer
    ));
    assert_eq!(row(&doc), [GREEN; 3]);
}

#[test]
fn full_tolerance_crosses_color_boundaries_and_blends_source_over() {
    let mut doc = stripes();
    let changed = doc
        .paint_bucket(
            (0, 0),
            (FillPattern::Solid, Color::rgba(0, 0, 255, 128), GREEN),
            Tolerance::new(100).unwrap(),
            FloodMode::Contiguous,
            ToleranceAlpha::Premultiplied,
            FloodSampling::Layer,
        )
        .unwrap();
    assert!(changed);
    let purple = Color::rgba(127, 0, 128, 255);
    assert_eq!(row(&doc), [purple, BLUE, purple]);
}

#[test]
fn zero_alpha_preserves_hidden_rgb_and_redo() {
    let hidden = Color::rgba(12, 34, 56, 0);
    let pixels = PixelStore::from_vec(1, 1, vec![hidden]).unwrap();
    let mut doc = Document::from_pixels(1, 1, 96., pixels).unwrap();
    doc.select_all().unwrap();
    assert!(doc.undo().unwrap());

    assert!(!fill(
        &mut doc,
        Color::TRANSPARENT,
        FloodMode::Contiguous,
        FloodSampling::Layer
    ));
    assert_eq!(doc.layers()[0].pixels().get(0, 0), hidden);
    assert_eq!(doc.undo_len(), 0);
    assert!(doc.redo().unwrap());
}

#[test]
fn source_over_rounds_half_channel_up() {
    let pixels = PixelStore::from_vec(1, 1, vec![Color::rgba(6, 0, 0, 170)]).unwrap();
    let mut doc = Document::from_pixels(1, 1, 96., pixels).unwrap();
    assert!(fill(
        &mut doc,
        Color::rgba(0, 0, 0, 170),
        FloodMode::Contiguous,
        FloodSampling::Layer
    ));
    assert_eq!(
        doc.layers()[0].pixels().get(0, 0),
        Color::rgba(2, 0, 0, 227)
    );
}

#[test]
fn rectangle_clips_after_matching_and_preserves_partial_coverage() {
    let mut doc = stripes();
    select_column(&mut doc, 1.5);
    let selection = doc.selection_contours();
    assert!(fill(
        &mut doc,
        GREEN,
        FloodMode::Global,
        FloodSampling::Layer
    ));
    assert_eq!(row(&doc), [RED, BLUE, Color::rgba(127, 128, 0, 255)]);
    assert_eq!(doc.selection_contours(), selection);
}

#[test]
fn floating_copy_is_sampled_finished_and_undone_with_the_fill() {
    for sampling in SOURCES {
        let mut doc = stripes();
        select_column(&mut doc, 0.);
        doc.move_pixels(1., 0., true).unwrap();
        let frame = doc.floating_frame().unwrap();
        let selection = doc.selection_contours();
        let before = doc.snapshot();
        let steps = doc.undo_len();
        // The copied red pixel connects to the seed, and only the copy is selected.
        assert!(!fill(&mut doc, RED, FloodMode::Contiguous, sampling));
        assert!(doc.has_floating());
        assert!(fill(&mut doc, GREEN, FloodMode::Contiguous, sampling));
        assert_eq!(row(&doc), [RED, GREEN, RED]);
        assert!(!doc.has_floating());
        assert_eq!(doc.selection_contours(), selection);
        assert_eq!(doc.undo_len(), steps + 1);
        assert_eq!(
            doc.history_step(steps + 1).unwrap().label,
            HistoryLabel::PaintBucket
        );
        assert!(doc.undo().unwrap());
        assert_eq!(doc.snapshot(), before);
        assert_eq!(doc.floating_frame(), Some(frame));
        assert_eq!(doc.selection_contours(), selection);
        assert!(doc.redo().unwrap());
        assert_eq!(row(&doc), [RED, GREEN, RED]);
        assert!(!doc.has_floating());
    }
}

#[test]
fn unchanged_color_and_invalid_seed_preserve_document_and_redo() {
    let mut doc = stripes();
    doc.select_all().unwrap();
    assert!(doc.undo().unwrap());
    let before = doc.snapshot();
    let history = doc.history_steps();
    assert!(!fill(
        &mut doc,
        RED,
        FloodMode::Global,
        FloodSampling::Layer
    ));
    assert_eq!(
        doc.paint_bucket(
            (3, 0),
            (FillPattern::Solid, GREEN, BLUE),
            Tolerance::new(100).unwrap(),
            FloodMode::Global,
            ToleranceAlpha::Straight,
            FloodSampling::Image,
        ),
        Err(FloodError::SeedOutsideCanvas { x: 3, y: 0 })
    );
    assert_eq!(doc.snapshot(), before);
    assert_eq!(doc.history_steps(), history);
    assert_eq!(doc.undo_len(), 0);
    assert_eq!(doc.redo_len(), 1);
}

#[test]
fn memory_failure_preserves_floating_pixels_and_redo() {
    use hoshi_core::{Error, MemoryReservation, memory_budget, memory_usage};

    // Isolate the process-wide budget from other integration tests.
    const CHILD: &str = "HOSHI_BUCKET_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "paint_bucket::memory_failure_preserves_floating_pixels_and_redo",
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

    let mut doc = stripes();
    doc.move_pixels(1., 0., true).unwrap();
    doc.finish_pixels().unwrap();
    doc.undo().unwrap();
    let before = doc.snapshot();
    let frame = doc.floating_frame().unwrap();
    let history = doc.history_steps();
    let reservation = MemoryReservation::new(memory_budget() - memory_usage()).unwrap();
    assert_eq!(
        doc.paint_bucket(
            (0, 0),
            (FillPattern::Solid, GREEN, BLUE),
            Tolerance::new(100).unwrap(),
            FloodMode::Global,
            ToleranceAlpha::Straight,
            FloodSampling::Layer,
        ),
        Err(FloodError::Core(Error::MemoryLimit))
    );
    drop(reservation);
    assert!(before.same_storage_as(&doc));
    assert_eq!(doc.floating_frame(), Some(frame));
    assert_eq!(doc.history_steps(), history);
    assert!(doc.redo().unwrap());
}

fn horizontal(doc: &mut Document, seed: (u32, u32), foreground: Color, background: Color) -> bool {
    doc.paint_bucket(
        seed,
        (FillPattern::Horizontal, foreground, background),
        Tolerance::new(0).unwrap(),
        FloodMode::Contiguous,
        ToleranceAlpha::Straight,
        FloodSampling::Layer,
    )
    .unwrap()
}

#[test]
fn horizontal_hatch_paints_two_colors_in_one_history_step() {
    let mut doc = Document::new(16, 16).unwrap();
    assert!(horizontal(&mut doc, (5, 3), RED, BLUE));
    let pixels = doc.layers()[0].pixels();
    for y in 0..16 {
        let expected = if matches!(y, 0 | 8) { RED } else { BLUE };
        for x in 0..16 {
            assert_eq!(pixels.get(x, y), expected);
        }
    }
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(
        doc.history_step(1).unwrap().label,
        HistoryLabel::PaintBucket
    );
    assert!(doc.undo().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(0, 0), Color::TRANSPARENT);
    assert_eq!(doc.layers()[0].pixels().get(0, 1), Color::TRANSPARENT);
}

#[test]
fn separate_fills_keep_the_same_hatch_across_a_selection_boundary() {
    let mut doc = Document::new(2, 10).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 1.,
            y: 3.,
            width: 1.,
            height: 7.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    assert!(horizontal(&mut doc, (1, 3), RED, BLUE));
    let pixels = doc.layers()[0].pixels();
    assert_eq!(pixels.get(0, 8), Color::TRANSPARENT);
    assert_eq!(pixels.get(1, 2), Color::TRANSPARENT);
    assert_eq!(pixels.get(1, 3), BLUE);
    assert_eq!(pixels.get(1, 8), RED);

    doc.select_all().unwrap();
    assert!(horizontal(&mut doc, (0, 6), RED, BLUE));
    for y in 0..10 {
        let expected = if matches!(y, 0 | 8) { RED } else { BLUE };
        for x in 0..2 {
            assert_eq!(doc.layers()[0].pixels().get(x, y), expected);
        }
    }
}

#[test]
fn transparent_hatch_skips_only_the_transparent_color() {
    let hidden = Color::rgba(12, 34, 56, 0);
    let pixels = PixelStore::from_vec(1, 2, vec![hidden; 2]).unwrap();
    let mut doc = Document::from_pixels(1, 2, 96., pixels).unwrap();
    assert!(!horizontal(
        &mut doc,
        (0, 0),
        Color::TRANSPARENT,
        Color::TRANSPARENT
    ));
    assert!(horizontal(&mut doc, (0, 0), Color::TRANSPARENT, BLUE));
    assert_eq!(doc.layers()[0].pixels().get(0, 0), hidden);
    assert_eq!(doc.layers()[0].pixels().get(0, 1), BLUE);
}
