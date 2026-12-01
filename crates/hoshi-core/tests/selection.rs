use hoshi_core::geometry::{Frame, Point};
use hoshi_core::{
    BrushTip, Color, Document, Error, HistoryLabel, SelectionArea, SelectionMode, Shape, ShapeKind,
    ShapeStyle, StrokeBlend, StrokeStyle,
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
