//! Document brush/eraser stroke lifecycle (DRAW-1.2, #43): isolated preview,
//! one history entry per committed stroke, and edits blocked while stroking.

use hoshi_core::geometry::Point;
use hoshi_core::{
    Anchor, BrushTip, Color, Document, Error, HistoryLabel, Pressure, Shape, ShapeKind, ShapeStyle,
    Spacing, StrokeBlend, StrokeStyle,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const WHITE: Color = Color::rgba(255, 255, 255, 255);

fn brush(color: Color) -> StrokeStyle {
    StrokeStyle {
        tip: BrushTip::new(3.0, false).unwrap(),
        blend: StrokeBlend::Paint(color),
    }
}

fn eraser() -> StrokeStyle {
    StrokeStyle {
        tip: BrushTip::new(3.0, false).unwrap(),
        blend: StrokeBlend::Erase,
    }
}

fn draw_line(doc: &mut Document, style: StrokeStyle) {
    doc.begin_stroke(style, Point::new(2.5, 8.5)).unwrap();
    for x in [5.5, 9.5, 13.5] {
        doc.extend_stroke(Point::new(x, 8.5)).unwrap();
    }
}

fn last_label(doc: &Document) -> HistoryLabel {
    doc.history_step(doc.history_position()).unwrap().label
}

#[test]
fn one_brush_stroke_is_one_history_entry_and_undo_redo_restore_exactly() {
    let mut doc = Document::new(16, 16).unwrap();
    let blank = doc.composite(false);
    draw_line(&mut doc, brush(RED));
    assert!(doc.commit_stroke().unwrap());
    assert!(!doc.has_active_stroke());
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(last_label(&doc), HistoryLabel::Brush);
    let painted = doc.composite(false);
    assert_eq!(painted[8 * 16 + 8], RED);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.composite(false), blank);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.composite(false), painted);
}

#[test]
fn preview_is_isolated_until_commit_then_matches_exactly() {
    let mut doc = Document::new(16, 16).unwrap();
    let layer_before = doc.layers()[0].pixels().clone();
    draw_line(&mut doc, brush(RED));
    assert!(doc.has_active_stroke());
    assert_eq!(*doc.layers()[0].pixels(), layer_before);
    let preview = doc.composite(true);
    assert_ne!(preview, doc.composite(false));
    assert_eq!(doc.undo_len(), 0);
    assert!(doc.commit_stroke().unwrap());
    assert_eq!(doc.composite(false), preview);
}

#[test]
fn eraser_clears_alpha_under_the_path() {
    let mut doc = Document::new_with_background(16, 16, 96.0, WHITE).unwrap();
    draw_line(&mut doc, eraser());
    assert!(doc.commit_stroke().unwrap());
    assert_eq!(last_label(&doc), HistoryLabel::Eraser);
    let pixels = doc.composite(false);
    assert_eq!(pixels[8 * 16 + 8], Color::TRANSPARENT);
    assert_eq!(pixels[0], WHITE);
}

#[test]
fn no_op_and_cancelled_strokes_add_no_history() {
    let mut doc = Document::new(16, 16).unwrap();
    // Erasing a transparent layer changes nothing.
    draw_line(&mut doc, eraser());
    assert!(!doc.commit_stroke().unwrap());
    // A stroke entirely off canvas covers nothing.
    doc.begin_stroke(brush(RED), Point::new(-20.0, -20.0))
        .unwrap();
    doc.extend_stroke(Point::new(-10.0, -20.0)).unwrap();
    assert!(!doc.commit_stroke().unwrap());
    // Cancel discards the preview.
    draw_line(&mut doc, brush(RED));
    doc.cancel_stroke();
    assert!(!doc.has_active_stroke());
    assert_eq!(doc.undo_len(), 0);
    assert!(doc.composite(true).iter().all(|p| *p == Color::TRANSPARENT));
}

#[test]
fn begin_stroke_commits_an_active_shape_first() {
    let mut doc = Document::new(16, 16).unwrap();
    doc.begin_shape(Shape::new(
        ShapeKind::Rectangle,
        1,
        1,
        4,
        4,
        ShapeStyle::Fill(WHITE),
    ))
    .unwrap();
    draw_line(&mut doc, brush(RED));
    assert!(doc.active_shape().is_none());
    assert!(doc.commit_stroke().unwrap());
    assert_eq!(doc.undo_len(), 2);
}

#[test]
fn edits_are_rejected_while_stroking_and_change_nothing() {
    let mut doc = Document::new(16, 16).unwrap();
    draw_line(&mut doc, brush(RED));
    let snapshot = doc.snapshot();
    let shape = Shape::new(ShapeKind::Rectangle, 0, 0, 2, 2, ShapeStyle::Fill(RED));
    assert_eq!(doc.add_layer("Top"), Err(Error::ActiveStroke));
    assert_eq!(doc.undo(), Err(Error::ActiveStroke));
    assert_eq!(doc.redo(), Err(Error::ActiveStroke));
    assert_eq!(doc.begin_shape(shape), Err(Error::ActiveStroke));
    assert_eq!(doc.select_layer(0), Err(Error::ActiveStroke));
    assert_eq!(
        doc.resize_canvas(32, 32, Anchor { column: 1, row: 1 }, Color::TRANSPARENT),
        Err(Error::ActiveStroke)
    );
    assert!(doc.encode_project().is_err());
    assert_eq!(
        doc.begin_stroke(brush(RED), Point::new(1.0, 1.0)),
        Err(Error::ActiveStroke)
    );
    assert_eq!(doc.snapshot(), snapshot);
    assert_eq!(doc.layers().len(), 1);
    assert_eq!(doc.undo_len(), 0);
    assert!(doc.has_active_stroke());
    assert!(doc.commit_stroke().unwrap());
}

#[test]
fn invalid_points_and_missing_strokes_are_rejected() {
    let mut doc = Document::new(16, 16).unwrap();
    assert_eq!(
        doc.begin_stroke(brush(RED), Point::new(f64::NAN, 1.0)),
        Err(Error::InvalidStroke)
    );
    assert_eq!(
        doc.extend_stroke(Point::new(1.0, 1.0)),
        Err(Error::NoActiveStroke)
    );
    assert!(!doc.commit_stroke().unwrap());
    doc.begin_stroke(brush(RED), Point::new(1.0, 1.0)).unwrap();
    assert_eq!(
        doc.extend_stroke(Point::new(f64::INFINITY, 1.0)),
        Err(Error::InvalidStroke)
    );
    assert!(doc.has_active_stroke());
}

#[test]
fn pressure_rejects_invalid_samples() {
    for value in [f32::NAN, f32::NEG_INFINITY, f32::INFINITY, -0.01, 1.01] {
        assert_eq!(Pressure::new(value), Err(Error::InvalidStroke));
    }
    assert_eq!(Pressure::new(1.).unwrap(), Pressure::FULL);
}

#[test]
fn pressure_tapers_linearly_and_commits_as_one_edit() {
    let mut doc = Document::new(128, 32).unwrap();
    let style = StrokeStyle {
        tip: BrushTip::new(24., false).unwrap(),
        ..brush(RED)
    };
    doc.begin_stroke_with_pressure(style, Point::new(16.5, 16.), Pressure::FULL)
        .unwrap();
    doc.extend_stroke_with_pressure(Point::new(112.5, 16.), Pressure::new(0.25).unwrap())
        .unwrap();
    let preview = doc.composite(true);
    let mut previous = 24;
    for x in 16..=112 {
        let height = preview
            .as_chunks::<128>()
            .0
            .iter()
            .filter(|row| row[x] == RED)
            .count();
        let expected = 24. - 18. * (x - 16) as f64 / 96.;
        assert!(
            (height as f64 - expected).abs() <= 1.,
            "x={x}, height={height}"
        );
        assert!(height <= previous);
        previous = height;
    }
    assert!(doc.commit_stroke().unwrap());
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(doc.composite(false), preview);
    assert!(doc.undo().unwrap());
    assert!(
        doc.composite(false)
            .iter()
            .all(|p| *p == Color::TRANSPARENT)
    );
}

#[test]
fn zero_pressure_erases_at_minimum_width() {
    let mut doc = Document::new_with_background(16, 16, 96., WHITE).unwrap();
    let zero = Pressure::new(0.).unwrap();
    doc.begin_stroke_with_pressure(eraser(), Point::new(3.5, 8.5), zero)
        .unwrap();
    doc.extend_stroke_with_pressure(Point::new(12.5, 8.5), zero)
        .unwrap();
    assert!(doc.commit_stroke().unwrap());
    for (i, pixel) in doc.composite(false).iter().enumerate() {
        let erased = i / 16 == 8 && (3..=12).contains(&(i % 16));
        assert_eq!(*pixel, if erased { Color::TRANSPARENT } else { WHITE });
    }
}

#[test]
fn spaced_pressure_dabs_get_closer_and_preserve_phase_across_samples() {
    let draw = |split| {
        let mut doc = Document::new(128, 24).unwrap();
        let style = StrokeStyle {
            tip: BrushTip::new(16., false)
                .unwrap()
                .with_spacing(Spacing::new(150).unwrap()),
            ..brush(RED)
        };
        doc.begin_stroke(style, Point::new(12.5, 12.5)).unwrap();
        if split {
            doc.extend_stroke_with_pressure(Point::new(60.5, 12.5), Pressure::new(0.625).unwrap())
                .unwrap();
        }
        doc.extend_stroke_with_pressure(Point::new(108.5, 12.5), Pressure::new(0.25).unwrap())
            .unwrap();
        doc.composite(true)
    };
    let pixels = draw(false);
    assert_eq!(pixels, draw(true));
    let starts: Vec<_> = (12..=108)
        .filter(|&x| {
            let row = &pixels[12 * 128..];
            row[x] == RED && row[x - 1] != RED
        })
        .collect();
    assert!(starts.len() >= 5);
    assert!(starts[1] - starts[0] > starts[4] - starts[3]);
}

#[test]
fn increasing_pressure_preserves_the_entire_final_dab_in_reverse() {
    let style = StrokeStyle {
        tip: BrushTip::new(12., true).unwrap(),
        ..brush(RED)
    };
    let mut doc = Document::new(32, 32).unwrap();
    let center = Point::new(16.5, 16.5);
    doc.begin_stroke_with_pressure(style, Point::new(18.5, 16.5), Pressure::new(0.).unwrap())
        .unwrap();
    doc.extend_stroke(center).unwrap();
    let preview = doc.composite(true);
    doc.cancel_stroke();
    doc.begin_stroke(style, center).unwrap();
    assert_eq!(preview, doc.composite(true));
}
