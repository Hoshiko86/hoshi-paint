use hoshi_core::{
    BrushTip, Color, CurveKind, Document, Error, HistoryLabel, LineCap, LineCurve, RenderOptions,
    SelectionArea, SelectionMode, Shape, ShapeKind, ShapeStyle, StrokeBlend, StrokeStyle,
    geometry::Point,
};

const INK: Color = Color::rgba(16, 32, 64, 255);

fn line(y: f64) -> LineCurve {
    LineCurve::straight(
        Point::new(-2., y),
        Point::new(14., y),
        CurveKind::Straight,
        [LineCap::Flat; 2],
        2.,
        INK,
        RenderOptions::default(),
    )
}

#[test]
fn preview_moves_without_touching_tiles_or_history() {
    let mut doc = Document::new(16, 16).unwrap();
    let signature = doc.tile_signature(0, 0).unwrap();
    assert_eq!(doc.adjust_line(line(4.)), Err(Error::NoActiveShape));
    doc.begin_line(line(4.)).unwrap();
    assert_eq!(doc.composite_pixel(3, 4, true), INK);
    assert_eq!(doc.composite_pixel(3, 4, false), Color::TRANSPARENT);
    doc.adjust_line(line(9.)).unwrap();
    assert_eq!(doc.active_line(), Some(line(9.)));
    assert_eq!(doc.composite_pixel(3, 4, true), Color::TRANSPARENT);
    assert_eq!(doc.composite_pixel(3, 9, true), INK);
    assert_eq!(doc.tile_signature(0, 0).unwrap(), signature);
    doc.cancel_line();
    assert_eq!(doc.live_edit_bounds(), None);
    assert_eq!(doc.composite_pixel(3, 9, true), Color::TRANSPARENT);
    assert_eq!(doc.undo_len(), 0);
    assert!(!doc.commit_line().unwrap());
}

#[test]
fn curve_matches_raster_on_selected_layer_and_undo_restores_it() {
    let mut doc = Document::new(16, 16).unwrap();
    let layer = doc.add_layer("ink").unwrap();
    let mut curve = line(5.);
    curve.kind = CurveKind::Bezier;
    curve.points[2].y = 15.;
    doc.begin_line(curve).unwrap();
    let preview = doc.composite(true);
    let (l, t, w, h) = doc.live_edit_bounds().unwrap();
    assert!(doc.commit_line().unwrap());
    assert_eq!(doc.composite(false), preview);
    for y in 0..16 {
        for x in 0..16 {
            let expected = curve
                .color_at(x.into(), y.into())
                .unwrap_or(Color::TRANSPARENT);
            if expected.a > 0 {
                assert!((l..l + w).contains(&x) && (t..t + h).contains(&y));
            }
            assert_eq!(doc.layers()[layer].pixels().get(x, y), expected);
            assert_eq!(doc.layers()[0].pixels().get(x, y), Color::TRANSPARENT);
        }
    }
    assert_eq!(doc.undo_len(), 2);
    assert_eq!(HistoryLabel::ALL.len(), 35);
    assert_eq!(
        doc.history_step(doc.history_position()).unwrap().label,
        HistoryLabel::LineCurve
    );
    doc.undo().unwrap();
    assert!(doc.layers()[layer].pixels().is_uniform());
    curve.color = Color::TRANSPARENT;
    doc.begin_line(curve).unwrap();
    assert!(!doc.commit_line().unwrap());
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(doc.redo_len(), 1);
}

#[test]
fn selection_clips_successive_previews_and_commits() {
    let mut doc = Document::new(16, 16).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 4.,
            y: 0.,
            width: 4.,
            height: 16.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    for y in [4, 9] {
        doc.begin_line(line(y.into())).unwrap();
        let (x, _, w, _) = doc.live_edit_bounds().unwrap();
        assert_eq!((x, w), (4, 4));
        assert_eq!(doc.composite_pixel(3, y, true), Color::TRANSPARENT);
        assert_eq!(doc.composite_pixel(4, y, true), INK);
    }
    let preview = doc.composite(true);
    doc.commit_line().unwrap();
    assert_eq!(doc.composite(false), preview);
    assert_eq!(doc.undo_len(), 3);
}

#[test]
fn switching_between_shapes_and_lines_commits_each_preview_once() {
    let shape = Shape {
        kind: ShapeKind::Rectangle,
        x: 2,
        y: 1,
        width: 2,
        height: 2,
        rotation_degrees: 0,
        flip_horizontal: false,
        flip_vertical: false,
        rendering: RenderOptions::default(),
        style: ShapeStyle::Fill(INK),
    };
    let mut doc = Document::new(16, 16).unwrap();
    doc.begin_shape(shape).unwrap();
    doc.cancel_line();
    doc.begin_line(line(6.)).unwrap();
    assert_eq!(doc.composite_pixel(2, 1, false), INK);
    assert_eq!(doc.undo_len(), 1);
    doc.begin_shape(shape).unwrap();
    assert_eq!(doc.composite_pixel(2, 6, false), INK);
    assert_eq!(doc.undo_len(), 2);
    assert_eq!(doc.active_shape(), Some(shape));
}

#[test]
fn layer_switch_and_undo_commit_first_and_conflicting_edits_are_rejected() {
    let mut doc = Document::new(16, 16).unwrap();
    let layer = doc.add_layer("top").unwrap();
    doc.begin_line(line(4.)).unwrap();
    assert_eq!(doc.add_layer("blocked"), Err(Error::ActiveShape));
    doc.select_layer(0).unwrap();
    assert_eq!(doc.layers()[layer].pixels().get(3, 4), INK);
    doc.begin_line(line(9.)).unwrap();
    doc.undo().unwrap();
    assert_eq!(doc.active_line(), None);
    assert_eq!(doc.composite_pixel(3, 9, true), Color::TRANSPARENT);
    doc.redo().unwrap();
    assert_eq!(doc.composite_pixel(3, 9, false), INK);
    let brush = StrokeStyle {
        tip: BrushTip::new(3., false).unwrap(),
        blend: StrokeBlend::Paint(INK),
    };
    doc.begin_stroke(brush, Point::new(1., 1.)).unwrap();
    assert_eq!(doc.begin_line(line(4.)), Err(Error::ActiveStroke));
}

#[test]
fn invalid_lines_preserve_the_previous_preview_and_short_lines_stay_sparse() {
    let mut doc = Document::new(20_000, 20_000).unwrap();
    doc.begin_line(line(5.)).unwrap();
    for invalid in [
        line(f64::NAN),
        LineCurve {
            width: 0.,
            ..line(5.)
        },
    ] {
        assert_eq!(doc.begin_line(invalid), Err(Error::InvalidShape));
        assert_eq!(doc.adjust_line(invalid), Err(Error::InvalidShape));
        assert_eq!(doc.active_line(), Some(line(5.)));
    }
    doc.commit_line().unwrap();
    assert_eq!(doc.layers()[0].pixels().tile_positions().count(), 1);
}

#[test]
fn opaque_line_can_cover_an_unallocated_canvas() {
    let mut doc = Document::new(8, 2).unwrap();
    doc.begin_line(line(1.)).unwrap();
    assert!(!doc.has_transparency_fast());
    doc.adjust_line(line(50.)).unwrap();
    assert!(doc.has_transparency_fast());
    assert!(!doc.commit_line().unwrap());
}

#[test]
fn beginning_a_line_finishes_floating_pixels_before_preview() {
    let mut doc = Document::new(16, 16).unwrap();
    doc.begin_line(line(4.)).unwrap();
    doc.commit_line().unwrap();
    doc.move_pixels(0., 5., false).unwrap();
    assert!(doc.has_floating());
    doc.begin_line(line(7.)).unwrap();
    assert!(!doc.has_floating());
    assert_eq!(doc.layers()[0].pixels().get(3, 9), INK);
    assert_eq!(
        doc.history_step(doc.history_position()).unwrap().label,
        HistoryLabel::FinishPixels
    );
    doc.cancel_line();
    assert_eq!(doc.composite_pixel(3, 7, false), Color::TRANSPARENT);
}

#[test]
fn line_and_curve_commits_match_full_preview_at_boundaries() {
    let edge = hoshi_core::TILE_SIZE;
    for y in [0., 6.] {
        for kind in [CurveKind::Straight, CurveKind::Bezier] {
            let mut doc = Document::new(edge + 8, 12).unwrap();
            let mut curve = LineCurve::straight(
                Point::new(f64::from(edge) - 8., y),
                Point::new(f64::from(edge) + 8., y),
                kind,
                [LineCap::Flat; 2],
                2.,
                INK,
                RenderOptions::default(),
            );
            if kind == CurveKind::Bezier {
                curve.points[2].y = 11.;
            }
            doc.begin_line(curve).unwrap();
            // The full preview is the expected raster on a single transparent layer.
            let preview = doc.composite(true);
            assert_eq!(
                doc.has_transparency_fast(),
                preview.iter().any(|p| p.a < 255)
            );
            assert!(doc.commit_line().unwrap());
            for (i, expected) in preview.into_iter().enumerate() {
                let x = i as u32 % doc.width();
                let y = i as u32 / doc.width();
                assert_eq!(
                    doc.layers()[0].pixels().get(x, y),
                    expected,
                    "({x},{y}) {curve:?}"
                );
            }
        }
    }
}
