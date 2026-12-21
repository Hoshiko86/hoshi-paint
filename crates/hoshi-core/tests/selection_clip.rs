use hoshi_core::geometry::{Affine, Frame, Point};
use hoshi_core::{
    BrushTip, Color, Document, MAX_DIMENSION, SelectionArea, SelectionMode, Shape, ShapeKind,
    ShapeStyle, StrokeBlend, StrokeStyle,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn select_rectangle(document: &mut Document) {
    document
        .select(
            SelectionArea::Rectangle {
                x: 10.,
                y: 10.,
                width: 20.,
                height: 20.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
}

fn inside_rectangle(x: u32, y: u32) -> bool {
    (10..30).contains(&x) && (10..30).contains(&y)
}

fn solid_shape(width: u32, height: u32) -> Shape {
    Shape::new(
        ShapeKind::Rectangle,
        0,
        0,
        width,
        height,
        ShapeStyle::Fill(RED),
    )
}

fn begin_line(document: &mut Document, blend: StrokeBlend, y: f64) {
    document
        .begin_stroke(
            StrokeStyle {
                tip: BrushTip::new(3., false).unwrap(),
                blend,
            },
            Point::new(1.5, y),
        )
        .unwrap();
    document.extend_stroke(Point::new(40.5, y)).unwrap();
}

fn draw_line(document: &mut Document, blend: StrokeBlend, y: f64) -> bool {
    begin_line(document, blend, y);
    document.commit_stroke().unwrap()
}

#[test]
fn solid_and_outlined_shapes_clip_and_undo_in_one_step() {
    for shape in [
        solid_shape(64, 64),
        Shape::new(
            ShapeKind::Rectangle,
            0,
            15,
            64,
            12,
            ShapeStyle::Outline {
                color: RED,
                width: 1.,
            },
        ),
    ] {
        let mut document = Document::new_with_background(64, 64, 96., BLUE).unwrap();
        select_rectangle(&mut document);
        let blank = document.composite(false);
        let history = document.undo_len();

        document.begin_shape(shape).unwrap();
        let preview = document.composite(true);
        assert_eq!(document.composite_pixel(5, 15, true), BLUE);
        assert_eq!(document.composite_pixel(15, 15, true), RED);
        assert!(document.commit_shape().unwrap());
        assert_eq!(document.undo_len(), history + 1);
        let clipped = document.layers()[0].pixels();
        for y in 0..64 {
            for x in 0..64 {
                let expected = if inside_rectangle(x, y) {
                    preview[(y * 64 + x) as usize]
                } else {
                    BLUE
                };
                assert_eq!(clipped.get(x, y), expected, "pixel ({x}, {y})");
            }
        }
        assert!(document.undo().unwrap());
        assert!(document.has_selection());
        assert_eq!(document.composite(false), blank);
    }
}

#[test]
fn brush_and_eraser_crossing_selection_only_change_selected_pixels() {
    for (blend, color) in [
        (StrokeBlend::Paint(RED), RED),
        (StrokeBlend::Erase, Color::TRANSPARENT),
    ] {
        let mut document = Document::new_with_background(64, 64, 96., BLUE).unwrap();
        select_rectangle(&mut document);
        begin_line(&mut document, blend, 20.5);
        assert_eq!(document.composite_pixel(9, 20, true), BLUE);
        assert_eq!(document.composite_pixel(10, 20, true), color);
        assert_eq!(document.composite_pixel(10, 20, false), BLUE);
        assert!(document.commit_stroke().unwrap());
        assert_eq!(document.undo_len(), 2);
        let pixels = document.layers()[0].pixels();
        for y in 0..64 {
            for x in 0..64 {
                if !inside_rectangle(x, y) {
                    assert_eq!(pixels.get(x, y), BLUE, "pixel ({x}, {y})");
                }
            }
        }
        assert_eq!(pixels.get(10, 20), color);
        assert_eq!(pixels.get(29, 20), color);
    }
}

fn select_ellipse(document: &mut Document) {
    document
        .select(
            SelectionArea::Ellipse(Frame {
                center: Point::new(32., 32.),
                width: 32.,
                height: 32.,
                angle_degrees: 0.,
                flip_horizontal: false,
                flip_vertical: false,
            }),
            SelectionMode::Replace,
        )
        .unwrap();
}

#[test]
fn ellipse_selection_antialiases_the_committed_edge() {
    let mut document = Document::new_with_background(64, 64, 96., BLUE).unwrap();
    select_ellipse(&mut document);
    document.begin_shape(solid_shape(64, 64)).unwrap();
    let preview = document.composite(true);
    assert!(document.commit_shape().unwrap());
    let pixels = document.layers()[0].pixels();
    assert_eq!(preview, document.composite(false));
    assert_eq!(pixels.get(32, 32), RED);
    assert_eq!(pixels.get(16, 16), BLUE);
    assert!((16..32).any(|x| {
        let pixel = pixels.get(x, 16);
        pixel.a == 255 && (1..255).contains(&pixel.r) && (1..255).contains(&pixel.b)
    }));
}

#[test]
fn edits_outside_the_selection_clear_the_preview_without_adding_history() {
    let mut document = Document::new(64, 64).unwrap();
    select_rectangle(&mut document);
    let blank = document.composite(false);
    document.begin_shape(solid_shape(8, 8)).unwrap();
    assert!(!document.commit_shape().unwrap());
    assert!(document.active_shape().is_none());
    assert!(!draw_line(&mut document, StrokeBlend::Paint(RED), 3.5));
    assert!(!document.has_active_stroke());
    assert_eq!(document.undo_len(), 1);
    assert_eq!(document.composite(false), blank);
}

#[test]
fn select_all_and_deselect_all_match_an_edit_without_a_selection() {
    let draw = |document: &mut Document| {
        document.begin_shape(solid_shape(130, 129)).unwrap();
        let shape_preview = document.composite(true);
        assert!(document.commit_shape().unwrap());
        let painted = document.layers()[0].pixels().to_vec();
        begin_line(document, StrokeBlend::Erase, 20.5);
        let stroke_preview = document.composite(true);
        assert!(document.commit_stroke().unwrap());
        (
            shape_preview,
            painted,
            stroke_preview,
            document.layers()[0].pixels().to_vec(),
        )
    };

    let mut document = Document::new(130, 129).unwrap();
    let expected = draw(&mut document);
    let mut all = Document::new(130, 129).unwrap();
    all.select_all().unwrap();
    assert_eq!(draw(&mut all), expected);
    let mut deselected = Document::new(130, 129).unwrap();
    select_rectangle(&mut deselected);
    deselected.deselect_all().unwrap();
    assert_eq!(draw(&mut deselected), expected);
}

#[test]
fn select_all_keeps_a_full_canvas_fill_sparse() {
    let mut document = Document::new(MAX_DIMENSION, MAX_DIMENSION).unwrap();
    document.select_all().unwrap();
    document
        .begin_shape(solid_shape(MAX_DIMENSION, MAX_DIMENSION))
        .unwrap();
    assert!(document.commit_shape().unwrap());
    let pixels = document.layers()[0].pixels();
    assert_eq!(pixels.allocated_bytes(), 0);
    assert_eq!(pixels.background(), RED);
}

#[test]
fn full_canvas_bounds_with_a_hole_still_clip_the_edit() {
    let mut document = Document::new(130, 129).unwrap();
    select_rectangle(&mut document);
    document.invert_selection().unwrap();
    document.begin_shape(solid_shape(130, 129)).unwrap();
    assert!(document.has_transparency_fast());
    assert!(document.commit_shape().unwrap());
    let pixels = document.layers()[0].pixels();
    assert_eq!(pixels.get(0, 0), RED);
    assert_eq!(pixels.get(129, 128), RED);
    assert_eq!(pixels.get(20, 20), Color::TRANSPARENT);
}

#[test]
fn stroke_preview_matches_every_committed_pixel_at_an_antialiased_edge() {
    let mut document = Document::new_with_background(64, 64, 96., BLUE).unwrap();
    select_ellipse(&mut document);
    begin_line(&mut document, StrokeBlend::Paint(RED), 20.5);
    let preview = document.composite(true);
    assert!(document.commit_stroke().unwrap());
    assert_eq!(preview, document.composite(false));
    assert!(preview.iter().any(|color| *color != RED && *color != BLUE));
}

#[test]
fn cancelled_shape_does_not_clip_the_next_edit() {
    let mut document = Document::new_with_background(64, 64, 96., BLUE).unwrap();
    select_rectangle(&mut document);
    document.begin_shape(solid_shape(64, 64)).unwrap();
    assert_eq!(document.composite_pixel(0, 0, true), BLUE);
    document.cancel_shape();
    document.deselect_all().unwrap();
    document.begin_shape(solid_shape(64, 64)).unwrap();
    assert_eq!(document.composite_pixel(0, 0, true), RED);
}

// An opaque fill over transparent pixels exposes the selection coverage as alpha.
fn selection_mask(mut document: Document) -> [[u8; 5]; 5] {
    assert!(document.has_selection());
    assert!(document.fill_selection(RED).unwrap());
    let pixels = document.layers()[0].pixels();
    std::array::from_fn(|y| std::array::from_fn(|x| pixels.get(x as u32, y as u32).a))
}

fn centered_square() -> Document {
    let mut document = Document::new(5, 5).unwrap();
    document
        .select(
            SelectionArea::Rectangle {
                x: 1.5,
                y: 1.5,
                width: 2.,
                height: 2.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
    document
}

#[test]
fn moved_square_touches_and_crosses_each_canvas_edge() {
    for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
        for distance in [1.5, 2., 2.5] {
            let mut document = centered_square();
            let (tx, ty) = (dx * distance, dy * distance);
            document.move_pixels(tx, ty, false).unwrap();

            // Intersect the translated square with the canvas in continuous coordinates.
            let left = (1.5_f64 + tx).max(0.);
            let right = (3.5_f64 + tx).min(5.);
            let top = (1.5_f64 + ty).max(0.);
            let bottom = (3.5_f64 + ty).min(5.);
            let contours = document.selection_contours();
            assert_eq!(contours.len(), 1);
            assert_eq!(contours[0].len(), 4);
            for x in [left, right] {
                for y in [top, bottom] {
                    assert!(contours[0].contains(&Point::new(x, y)), "{contours:?}");
                }
            }

            // Half-pixel boundaries make the exact overlap equal to sampled area.
            let overlap =
                |i: usize, low: f64, high: f64| ((i + 1) as f64).min(high) - (i as f64).max(low);
            let expected = std::array::from_fn(|y| {
                std::array::from_fn(|x| {
                    let area = overlap(x, left, right).max(0.) * overlap(y, top, bottom).max(0.);
                    (255. * area).round() as u8
                })
            });
            assert_eq!(selection_mask(document), expected, "move ({tx}, {ty})");
        }
    }
}

// Cast a ray to the right from each sample in the original, unnormalized lasso.
// The cross product locates the ray hit without computing span endpoints.
fn winding_mask(points: &[Point]) -> [[u8; 5]; 5] {
    std::array::from_fn(|y| {
        std::array::from_fn(|x| {
            let mut hits = 0;
            for sy in [0.125, 0.375, 0.625, 0.875] {
                for sx in [0.125, 0.375, 0.625, 0.875] {
                    let (px, py) = (x as f64 + sx, y as f64 + sy);
                    let mut winding = 0;
                    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
                        let side = (b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x);
                        if a.y <= py && py < b.y && side > 0. {
                            winding += 1;
                        } else if b.y <= py && py < a.y && side < 0. {
                            winding -= 1;
                        }
                    }
                    hits += u32::from(winding != 0);
                }
            }
            ((hits * 255 + 8) / 16) as u8
        })
    })
}

fn assert_lasso_mask(mut points: Vec<Point>) {
    let expected = winding_mask(&points);
    for _ in 0..2 {
        let mut document = Document::new(5, 5).unwrap();
        document
            .select(SelectionArea::Lasso(&points), SelectionMode::Replace)
            .unwrap();
        assert_eq!(selection_mask(document), expected, "{points:?}");
        points.reverse();
    }
}

#[test]
fn lasso_scanline_vertices_and_horizontal_edges_agree_in_both_directions() {
    // The notch ends on a sample row. Its left wall bends on a pixel-centre row.
    assert_lasso_mask(vec![
        Point::new(0., 0.125),
        Point::new(5., 0.125),
        Point::new(5., 4.875),
        Point::new(4., 4.875),
        Point::new(4., 2.125),
        Point::new(2., 2.125),
        Point::new(1., 2.5),
        Point::new(1., 4.875),
        Point::new(0., 4.875),
    ]);
}

#[test]
fn figure_eight_lasso_fills_both_oppositely_wound_lobes() {
    assert_lasso_mask(vec![
        Point::new(0., 0.),
        Point::new(5., 5.),
        Point::new(0., 5.),
        Point::new(5., 0.),
    ]);
}

#[test]
fn rotated_square_has_exact_supersampled_edge_coverage() {
    let mut document = centered_square();
    document
        .transform_pixels(Affine::rotate_about(Point::new(2.5, 2.5), 45.), false)
        .unwrap();
    // |dx| + |dy| < sqrt(2) includes 16 centre samples, 4+4+2+0 on each
    // side and only the nearest sample at each diagonal. Round hits * 255/16.
    assert_eq!(
        selection_mask(document),
        [
            [0, 0, 0, 0, 0],
            [0, 16, 159, 16, 0],
            [0, 159, 255, 159, 0],
            [0, 16, 159, 16, 0],
            [0, 0, 0, 0, 0],
        ]
    );
}
