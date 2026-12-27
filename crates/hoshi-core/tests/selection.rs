use hoshi_core::geometry::{Frame, Point};
use hoshi_core::{
    BrushTip, Color, Document, Error, FloodError, FloodMode, FloodSampling, HistoryLabel,
    PixelStore, SelectionArea, SelectionMode, Shape, ShapeKind, ShapeStyle, StrokeBlend,
    StrokeStyle, Tolerance, ToleranceAlpha,
};

fn rectangle(x: f64, y: f64, width: f64, height: f64) -> SelectionArea<'static> {
    SelectionArea::Rectangle {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn selection_commands_checkpoint_labeled_bounds_and_contours() {
    let mut document = Document::new(24, 20).unwrap();
    let frame = Frame {
        center: Point::new(12., 10.),
        width: 8.,
        height: 4.,
        angle_degrees: 0.,
        flip_horizontal: false,
        flip_vertical: false,
    };
    let points = [Point::new(1., 1.), Point::new(4., 1.), Point::new(1., 4.)];
    for (index, (area, label, bounds, vertices)) in [
        (
            rectangle(-2., 2., 8., 6.),
            HistoryLabel::RectangleSelect,
            (0, 2, 6, 8),
            Some(4),
        ),
        (
            SelectionArea::Ellipse(frame),
            HistoryLabel::EllipseSelect,
            (8, 8, 16, 12),
            None,
        ),
        (
            SelectionArea::Lasso(&points),
            HistoryLabel::LassoSelect,
            (1, 1, 4, 4),
            Some(3),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let step = index + 1;
        let previous = document.selection_contours();
        document.select(area, SelectionMode::Replace).unwrap();
        assert_eq!(document.undo_len(), step);
        assert_eq!(document.history_step(step).unwrap().label, label);
        assert!(document.has_selection());
        assert_eq!(document.selection_bounds(), Some(bounds));
        let outline = document.selection_contours();
        assert_eq!(outline.len(), 1);
        if let Some(vertices) = vertices {
            assert_eq!(outline[0].len(), vertices);
        } else {
            assert!(outline[0].len() > 4);
        }
        assert!(document.undo().unwrap());
        assert_eq!(document.selection_contours(), previous);
        assert!(document.redo().unwrap());
        assert_eq!(document.selection_contours(), outline);
    }
}

#[test]
fn canvas_commands_are_undoable_and_unchanged_commands_skip_history() {
    let mut document = Document::new(20, 16).unwrap();
    document.deselect_all().unwrap();
    assert_eq!(document.undo_len(), 0);
    document.invert_selection().unwrap();
    assert_eq!(
        document.history_step(1).unwrap().label,
        HistoryLabel::InvertSelection
    );
    let full = document.selection_contours();
    assert_eq!(full.len(), 1);
    assert_eq!(full[0].len(), 4);
    assert_eq!(document.selection_bounds(), Some((0, 0, 20, 16)));
    assert!(document.undo().unwrap());
    assert!(!document.has_selection());
    assert!(document.redo().unwrap());
    assert_eq!(document.selection_contours(), full);

    document.select_all().unwrap();
    assert_eq!(document.undo_len(), 1);
    document.deselect_all().unwrap();
    assert_eq!(
        document.history_step(2).unwrap().label,
        HistoryLabel::DeselectAll
    );
    assert!(document.selection_contours().is_empty());
    assert_eq!(document.selection_bounds(), None);
    assert!(document.undo().unwrap());
    assert_eq!(document.selection_contours(), full);
    assert!(document.redo().unwrap());
    assert!(!document.has_selection());

    document.select_all().unwrap();
    assert_eq!(
        document.history_step(3).unwrap().label,
        HistoryLabel::SelectAll
    );
    assert!(document.undo().unwrap());
    assert!(!document.has_selection());
    assert!(document.redo().unwrap());
    assert_eq!(document.selection_contours(), full);
    document.invert_selection().unwrap();
    assert!(!document.has_selection());
    assert_eq!(document.undo_len(), 4);
}

#[test]
fn rectangle_modes_combine_overlaps_and_clear_empty_results() {
    let base = rectangle(2., 4., 8., 6.);
    let overlap = rectangle(6., 4., 8., 6.);
    for (mode, bounds, contours) in [
        (SelectionMode::Replace, (6, 4, 14, 10), 1),
        (SelectionMode::Add, (2, 4, 14, 10), 1),
        (SelectionMode::Subtract, (2, 4, 6, 10), 1),
        (SelectionMode::Intersect, (6, 4, 10, 10), 1),
        (SelectionMode::Invert, (2, 4, 14, 10), 2),
    ] {
        let mut document = Document::new(20, 16).unwrap();
        document.select(base, SelectionMode::Replace).unwrap();
        document.select(base, SelectionMode::Replace).unwrap();
        assert_eq!(document.undo_len(), 1);
        document.select(overlap, mode).unwrap();
        assert_eq!(document.undo_len(), 2);
        assert_eq!(document.selection_bounds(), Some(bounds));
        assert_eq!(document.selection_contours().len(), contours);
        document
            .select(rectangle(0., 0., 20., 16.), SelectionMode::Subtract)
            .unwrap();
        assert_eq!(document.undo_len(), 3);
        assert!(!document.has_selection());
    }
}

#[test]
fn invert_keeps_the_canvas_outline_and_a_hole() {
    let mut document = Document::new(20, 16).unwrap();
    document
        .select(rectangle(2., 4., 8., 6.), SelectionMode::Replace)
        .unwrap();
    document.invert_selection().unwrap();
    assert_eq!(document.selection_bounds(), Some((0, 0, 20, 16)));
    let contours = document.selection_contours();
    assert_eq!(contours.len(), 2);
    assert!(contours.iter().all(|outline| outline.len() == 4));
}

fn assert_commands_rejected(document: &mut Document, error: Error) {
    assert_eq!(
        document.select(rectangle(1., 1., 2., 2.), SelectionMode::Replace),
        Err(error)
    );
    assert_eq!(document.select_all(), Err(error));
    assert_eq!(document.deselect_all(), Err(error));
    assert_eq!(document.invert_selection(), Err(error));
    assert_eq!(document.undo_len(), 0);
    assert!(!document.has_selection());
}

#[test]
fn selection_commands_reject_live_edits_without_changes() {
    let mut document = Document::new(20, 16).unwrap();
    document
        .begin_shape(Shape::new(
            ShapeKind::Rectangle,
            0,
            0,
            2,
            2,
            ShapeStyle::Fill(Color::rgba(0, 0, 0, 255)),
        ))
        .unwrap();
    assert_commands_rejected(&mut document, Error::ActiveShape);
    document.cancel_shape();
    document
        .begin_stroke(
            StrokeStyle {
                tip: BrushTip::DEFAULT,
                blend: StrokeBlend::Erase,
            },
            Point::new(2., 2.),
        )
        .unwrap();
    assert_commands_rejected(&mut document, Error::ActiveStroke);
}

#[test]
fn invalid_area_preserves_selection_and_history() {
    let mut document = Document::new(20, 16).unwrap();
    document.select_all().unwrap();
    let original = document.selection_contours();
    assert_eq!(
        document.select(rectangle(0., 0., -1., 2.), SelectionMode::Replace),
        Err(Error::InvalidShape)
    );
    assert_eq!(document.undo_len(), 1);
    assert_eq!(document.selection_contours(), original);
}

fn two_colors() -> Document {
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let pixels =
        PixelStore::from_vec(4, 2, vec![red, blue, red, red, red, red, blue, red]).unwrap();
    Document::from_pixels(4, 2, 96., pixels).unwrap()
}

fn wand(doc: &mut Document, mode: FloodMode, sampling: FloodSampling, combine: SelectionMode) {
    doc.select_flood(
        (0, 0),
        Tolerance::new(0).unwrap(),
        mode,
        ToleranceAlpha::Premultiplied,
        sampling,
        combine,
    )
    .unwrap();
}

fn assert_mask(doc: &mut Document, expected: [&str; 2]) {
    let marker = Color::rgba(0, 255, 0, 255);
    assert!(doc.has_selection());
    assert!(doc.fill_selection(marker).unwrap());
    let pixels = doc.layers()[doc.selected_layer()].pixels();
    for y in 0..doc.height() {
        let row: String = (0..doc.width())
            .map(|x| if pixels.get(x, y) == marker { '#' } else { '.' })
            .collect();
        assert_eq!(row, expected[y as usize]);
    }
    assert!(doc.undo().unwrap());
}

#[test]
fn wand_contiguous_stops_at_diagonal_contacts_but_global_includes_both_regions() {
    let mut doc = two_colors();
    wand(
        &mut doc,
        FloodMode::Contiguous,
        FloodSampling::Layer,
        SelectionMode::Replace,
    );
    assert_mask(&mut doc, ["#...", "##.."]);
    wand(
        &mut doc,
        FloodMode::Global,
        FloodSampling::Layer,
        SelectionMode::Replace,
    );
    assert_mask(&mut doc, ["#.##", "##.#"]);
}

#[test]
fn wand_combines_with_rectangle_in_one_undoable_step() {
    for (mode, mask) in [
        (SelectionMode::Add, ["###.", "###."]),
        (SelectionMode::Subtract, [".##.", "..#."]),
    ] {
        let mut doc = two_colors();
        doc.select(rectangle(1., 0., 2., 2.), SelectionMode::Replace)
            .unwrap();
        let previous = doc.selection_contours();
        let step = doc.undo_len() + 1;
        wand(&mut doc, FloodMode::Contiguous, FloodSampling::Layer, mode);
        assert_eq!(doc.undo_len(), step);
        assert_eq!(
            doc.history_step(step).unwrap().label,
            HistoryLabel::MagicWand
        );
        assert_mask(&mut doc, mask);
        assert!(doc.undo().unwrap());
        assert_eq!(doc.selection_contours(), previous);
    }
}

#[test]
fn wand_image_samples_the_layer_covering_the_seed() {
    let mut doc = two_colors();
    doc.add_layer("cover").unwrap();
    doc.select(rectangle(0., 0., 1., 1.), SelectionMode::Replace)
        .unwrap();
    doc.fill_selection(Color::rgba(0, 0, 255, 255)).unwrap();
    doc.select_layer(0).unwrap();
    wand(
        &mut doc,
        FloodMode::Global,
        FloodSampling::Layer,
        SelectionMode::Replace,
    );
    assert_mask(&mut doc, ["#.##", "##.#"]);
    wand(
        &mut doc,
        FloodMode::Global,
        FloodSampling::Image,
        SelectionMode::Replace,
    );
    assert_mask(&mut doc, ["##..", "..#."]);
}

#[test]
fn wand_outside_canvas_preserves_selection_and_history() {
    let mut doc = two_colors();
    doc.select_all().unwrap();
    let previous = doc.selection_contours();
    let steps = doc.undo_len();
    assert_eq!(
        doc.select_flood(
            (4, 0),
            Tolerance::new(100).unwrap(),
            FloodMode::Global,
            ToleranceAlpha::Straight,
            FloodSampling::Image,
            SelectionMode::Replace,
        ),
        Err(FloodError::SeedOutsideCanvas { x: 4, y: 0 })
    );
    assert_eq!(doc.selection_contours(), previous);
    assert_eq!(doc.undo_len(), steps);
}

fn full_wand(doc: &mut Document, combine: SelectionMode) {
    doc.select_flood(
        (0, 0),
        Tolerance::new(100).unwrap(),
        FloodMode::Contiguous,
        ToleranceAlpha::Premultiplied,
        FloodSampling::Layer,
        combine,
    )
    .unwrap();
}

#[test]
fn full_wand_matches_select_all_in_one_magic_wand_step() {
    let mut expected = two_colors();
    expected.select_all().unwrap();
    let mut doc = two_colors();
    full_wand(&mut doc, SelectionMode::Replace);
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(doc.history_step(1).unwrap().label, HistoryLabel::MagicWand);
    assert_eq!(doc.selection_bounds(), expected.selection_bounds());
    assert_mask(&mut expected, ["####", "####"]);
    assert_mask(&mut doc, ["####", "####"]);
}

#[test]
fn full_wand_combines_like_a_canvas_rectangle() {
    for mode in [
        SelectionMode::Add,
        SelectionMode::Subtract,
        SelectionMode::Intersect,
        SelectionMode::Invert,
    ] {
        let mut doc = two_colors();
        let mut expected = two_colors();
        for target in [&mut doc, &mut expected] {
            target
                .select(rectangle(1., 0., 2., 1.), SelectionMode::Replace)
                .unwrap();
        }
        expected.select(rectangle(0., 0., 4., 2.), mode).unwrap();
        full_wand(&mut doc, mode);
        assert_eq!(
            doc.selection_bounds(),
            expected.selection_bounds(),
            "{mode:?}"
        );
        assert_eq!(
            doc.selection_contours(),
            expected.selection_contours(),
            "{mode:?}"
        );
        assert_eq!(doc.undo_len(), expected.undo_len(), "{mode:?}");
    }
}

#[test]
fn full_wand_keeps_a_large_canvas_sparse() {
    let size = 20_000;
    let mut pixels = PixelStore::new(size, size, Color::rgba(0, 0, 0, 0));
    pixels.set(0, 0, Color::rgba(255, 255, 255, 255)).unwrap();
    let mut doc = Document::from_pixels(size, size, 96., pixels).unwrap();
    doc.select_flood(
        (0, 0),
        Tolerance::new(100).unwrap(),
        FloodMode::Global,
        ToleranceAlpha::Straight,
        FloodSampling::Image,
        SelectionMode::Replace,
    )
    .unwrap();
    assert_eq!(doc.selection_bounds(), Some((0, 0, size, size)));
    let pixels = doc.layers()[doc.selected_layer()].pixels();
    assert_eq!(pixels.tile_positions().count(), 1);
}

fn polygon_test_ellipse() -> SelectionArea<'static> {
    SelectionArea::Ellipse(Frame {
        center: Point::new(8., 8.),
        width: 12.,
        height: 8.,
        angle_degrees: 24.,
        flip_horizontal: false,
        flip_vertical: false,
    })
}

fn selection_mask(doc: &mut Document) -> Vec<Color> {
    assert!(doc.fill_selection(Color::rgba(0, 255, 0, 255)).unwrap());
    let pixels = doc.layers()[0].pixels();
    let mask = (0..doc.height())
        .flat_map(|y| (0..doc.width()).map(move |x| pixels.get(x, y)))
        .collect();
    assert!(doc.undo().unwrap());
    mask
}

#[test]
fn selection_contours_round_trip_through_polygons() {
    let lasso = [Point::new(1., 3.), Point::new(17., 7.), Point::new(4., 15.)];
    let outer = rectangle(1., 1., 17., 16.);
    for (area, hole) in [
        (outer, false),
        (polygon_test_ellipse(), false),
        (SelectionArea::Lasso(&lasso), false),
        (outer, true),
    ] {
        let mut doc = Document::new(20, 20).unwrap();
        doc.select(area, SelectionMode::Replace).unwrap();
        if hole {
            doc.select(rectangle(4., 4., 6., 5.), SelectionMode::Subtract)
                .unwrap();
            assert_eq!(doc.selection_contours().len(), 2);
        }
        let contours = doc.selection_contours();
        let bounds = doc.selection_bounds();
        let mask = selection_mask(&mut doc);
        let mut rebuilt = Document::new(20, 20).unwrap();
        rebuilt
            .select(SelectionArea::Polygons(&contours), SelectionMode::Replace)
            .unwrap();
        assert_eq!(rebuilt.selection_bounds(), bounds);
        assert_eq!(rebuilt.undo_len(), 1);
        assert_eq!(
            rebuilt.history_step(1).unwrap().label,
            HistoryLabel::PasteSelection
        );
        assert_eq!(selection_mask(&mut rebuilt), mask);
    }
}

#[test]
fn polygon_add_unions_with_an_ellipse() {
    let mut doc = Document::new(20, 20).unwrap();
    doc.select(polygon_test_ellipse(), SelectionMode::Replace)
        .unwrap();
    let expected = doc
        .preview_selection_contours(rectangle(8., 6., 10., 4.), SelectionMode::Add)
        .unwrap();
    let polygons = [vec![
        Point::new(8., 6.),
        Point::new(18., 6.),
        Point::new(18., 10.),
        Point::new(8., 10.),
        Point::new(8., 6.),
    ]];
    doc.select(SelectionArea::Polygons(&polygons), SelectionMode::Add)
        .unwrap();
    assert_eq!(doc.selection_contours(), expected);
}

#[test]
fn invalid_polygons_leave_selection_and_redo_intact() {
    let mut doc = Document::new(20, 20).unwrap();
    doc.select_all().unwrap();
    doc.deselect_all().unwrap();
    assert!(doc.undo().unwrap());
    let before = doc.selection_contours();
    let history = doc.history_steps();
    let a = Point::new(1., 1.);
    let b = Point::new(3., 1.);
    for polygons in [
        vec![],
        vec![vec![a, b]],
        vec![before[0].clone(), vec![a, b, Point::new(2., f64::NAN)]],
    ] {
        assert_eq!(
            doc.select(SelectionArea::Polygons(&polygons), SelectionMode::Replace),
            Err(Error::InvalidShape)
        );
        assert_eq!(doc.selection_contours(), before);
        assert_eq!(doc.history_steps(), history);
    }
}

#[test]
fn polygons_clip_to_the_canvas_and_empty_replace_deselects() {
    let mut doc = Document::new(4, 2).unwrap();
    for x in [-1., 5.] {
        let polygons = [vec![
            Point::new(x, 0.),
            Point::new(x + 3., 0.),
            Point::new(x + 3., 3.),
            Point::new(x, 3.),
        ]];
        let area = SelectionArea::Polygons(&polygons);
        let preview = doc
            .preview_selection_contours(area, SelectionMode::Replace)
            .unwrap();
        doc.select(area, SelectionMode::Replace).unwrap();
        assert_eq!(doc.selection_contours(), preview);
        if x < 0. {
            assert_eq!(doc.selection_bounds(), Some((0, 0, 2, 2)));
            assert_mask(&mut doc, ["##..", "##.."]);
        } else {
            assert!(!doc.has_selection());
        }
    }
}

#[test]
fn wand_profile_checks_all_three_stages_without_committing_a_selection() {
    let mut doc = Document::new(16, 16).unwrap();
    doc.select(rectangle(2., 2., 4., 4.), SelectionMode::Replace)
        .unwrap();
    let before = doc.selection_contours();
    let history = doc.undo_len();
    let mut checkpoints = 0;
    doc.profile_wand((0, 0), FloodSampling::Layer, || checkpoints += 1)
        .unwrap();
    assert_eq!(checkpoints, 3);
    assert_eq!(doc.selection_contours(), before);
    assert_eq!(doc.undo_len(), history);
    assert_eq!(
        doc.profile_wand((16, 0), FloodSampling::Image, || checkpoints += 1),
        Err(FloodError::SeedOutsideCanvas { x: 16, y: 0 })
    );
    assert_eq!(checkpoints, 3);
}

#[test]
#[ignore = "release profiling only"]
fn wand_timing() {
    use std::time::Instant;

    let mut doc = Document::new(2048, 2048).unwrap();
    for layer in 0..8 {
        if layer > 0 {
            doc.add_layer(format!("layer {layer}")).unwrap();
        }
        let color = Color::rgba(40 + 25 * layer, 180 - 15 * layer, 160, 160);
        let offset = i32::from(layer) * 42;
        for (x, y, width, height) in [
            (64, 96, 936, 664),
            (620, 430, 940, 750),
            (260, 1060, 1120, 600),
        ] {
            doc.begin_shape(Shape::new(
                ShapeKind::Rectangle,
                x + offset,
                y + offset,
                width,
                height,
                ShapeStyle::Fill(color),
            ))
            .unwrap();
            assert!(doc.commit_shape().unwrap());
        }
        let offset = f64::from(offset);
        for y in [330., 920.] {
            doc.begin_stroke(
                StrokeStyle {
                    tip: BrushTip::new(56., true).unwrap(),
                    blend: StrokeBlend::Paint(color),
                },
                Point::new(110. + offset, y + offset),
            )
            .unwrap();
            doc.extend_stroke(Point::new(830. + offset, y + offset + 140.))
                .unwrap();
            assert!(doc.commit_stroke().unwrap());
        }
    }

    for sampling in [FloodSampling::Layer, FloodSampling::Image] {
        for seed in [(700, 600), (1800, 1900)] {
            let mut times = Vec::with_capacity(3);
            let start = Instant::now();
            doc.profile_wand(seed, sampling, || times.push(start.elapsed()))
                .unwrap();
            let flood = times[0];
            let trace = times[1] - flood;
            eprintln!("{sampling:?} {seed:?} trace {trace:?}");
            let combine = times[2] - times[1];
            eprintln!(
                "{sampling:?} {seed:?} flood {flood:?}, combine {combine:?}, total {:?}",
                times[2]
            );
        }
    }
}
