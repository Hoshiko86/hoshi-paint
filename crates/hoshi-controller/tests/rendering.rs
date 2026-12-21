//! Workspace rendering defaults (antialiasing, line style, fill pattern, stroke
//! width) and how they reach the live shape preview (#71).

use hoshi_controller::{
    Color, Controller, ControllerError, FillPattern, LineStyle, PointerButton, ShapeMode,
};
use hoshi_core::Error;

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn controller() -> Controller {
    let mut c = Controller::new(64, 64).unwrap();
    c.set_primary_color(RED).unwrap();
    c.set_secondary_color(BLUE).unwrap();
    c
}

fn draw(c: &mut Controller, button: PointerButton) {
    c.pointer_down_with_button(8., 8., button).unwrap();
    c.pointer_move(48., 40.).unwrap();
    c.pointer_up().unwrap();
}

#[test]
fn defaults_are_antialiased_solid_lines_and_solid_fill() {
    let c = controller();
    assert!(c.antialiasing());
    assert_eq!(c.line_style(), LineStyle::Solid);
    assert_eq!(c.fill_pattern(), FillPattern::Solid);
}

#[test]
fn settings_without_a_shape_apply_to_the_next_shape() {
    let mut c = controller();
    c.set_antialiasing(false).unwrap();
    c.set_line_style(LineStyle::DashDot).unwrap();
    c.set_fill_pattern(FillPattern::Checkerboard).unwrap();
    assert!(!c.antialiasing());
    assert_eq!(c.line_style(), LineStyle::DashDot);
    assert_eq!(c.fill_pattern(), FillPattern::Checkerboard);
    assert_eq!(c.document().undo_len(), 0);

    draw(&mut c, PointerButton::Primary);
    let rendering = c.document().active_shape().unwrap().rendering;
    assert!(!rendering.antialias);
    assert_eq!(rendering.line_style, LineStyle::DashDot);
    assert_eq!(rendering.fill_pattern, FillPattern::Checkerboard);
}

#[test]
fn settings_restyle_the_editable_shape_without_history_or_geometry_change() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    let before = c.document().active_shape().unwrap();
    let preview = c.composite();

    c.set_line_style(LineStyle::Dash).unwrap();
    c.set_fill_pattern(FillPattern::Horizontal).unwrap();
    c.set_antialiasing(false).unwrap();

    let after = c.document().active_shape().unwrap();
    assert_eq!(after.rendering.line_style, LineStyle::Dash);
    assert_eq!(after.rendering.fill_pattern, FillPattern::Horizontal);
    assert!(!after.rendering.antialias);
    assert_eq!(
        (after.x, after.y, after.width, after.height),
        (before.x, before.y, before.width, before.height)
    );
    assert_ne!(c.composite(), preview, "the preview shows the new pattern");
    assert_eq!(c.document().undo_len(), 0, "style edits stay live");
    assert!(c.commit().unwrap());
    assert_eq!(c.document().undo_len(), 1);
}

#[test]
fn pattern_background_is_secondary_except_in_fill_and_outline_mode() {
    let mut c = controller();
    draw(&mut c, PointerButton::Primary);
    assert_eq!(
        c.document().active_shape().unwrap().rendering.pattern_color,
        BLUE
    );
    c.set_shape_mode(ShapeMode::Both).unwrap();
    assert_eq!(
        c.document().active_shape().unwrap().rendering.pattern_color,
        RED
    );
}

#[test]
fn secondary_button_shapes_swap_the_pattern_colors() {
    let mut c = controller();
    draw(&mut c, PointerButton::Secondary);
    assert_eq!(
        c.document().active_shape().unwrap().rendering.pattern_color,
        RED
    );
    c.set_shape_mode(ShapeMode::Both).unwrap();
    assert_eq!(
        c.document().active_shape().unwrap().rendering.pattern_color,
        BLUE
    );
}

#[test]
fn stroke_width_rejects_out_of_range_values_and_keeps_the_last_valid_one() {
    let mut c = controller();
    c.set_stroke_width_pixels(2.5).unwrap();
    for width in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.,
        0.001,
        -3.,
        65_537.,
    ] {
        assert_eq!(
            c.set_stroke_width_pixels(width),
            Err(ControllerError::Core(Error::InvalidShape)),
            "{width}"
        );
        assert_eq!(c.stroke_width_pixels(), 2.5);
    }
    c.set_stroke_width_pixels(65_536.).unwrap();
    assert_eq!(c.stroke_width_pixels(), 65_536.);
}

fn check_ants(c: &mut Controller, path: &[(i32, i32)]) {
    use hoshi_controller::{OverlayOptions, PreviewImage};

    // Enumerate the entire perimeter before clipping so invisible steps
    // still count toward each four-black, four-white dash cycle.
    for (dx, dy, w, h, phase) in [
        (0, 0, 80, 70, 0),
        (-16, -13, 24, 19, 11),
        (-4, -3, 14, 12, 5),
    ] {
        c.pan(f64::from(dx), f64::from(dy)).unwrap();
        let options = OverlayOptions {
            ants_phase: Some(phase),
            grid: None,
        };
        let image = c.canvas_overlay_into::<PreviewImage>(w, h, 1., options);
        assert_eq!((image.width, image.height), (w, h));
        let mut expected = vec![[0; 4]; (w * h) as usize];
        for (step, &(x, y)) in path.iter().enumerate() {
            let (x, y) = (x + dx, y + dy);
            if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                let value = if (step + phase as usize) % 8 < 4 {
                    0
                } else {
                    255
                };
                expected[y as usize * w as usize + x as usize] = [value, value, value, 255];
            }
        }
        for (i, pixel) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(*pixel, expected[i], "pixel {i}, phase {phase}");
        }
        c.pan(f64::from(-dx), f64::from(-dy)).unwrap();
    }
}

#[test]
fn rectangle_ants_follow_all_four_sides_at_unit_and_triple_zoom() {
    use hoshi_core::{SelectionArea, SelectionMode};

    let mut c = controller();
    c.select(
        SelectionArea::Rectangle {
            x: 3.,
            y: 2.,
            width: 18.,
            height: 15.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    for z in [1, 3] {
        c.reset_view();
        c.zoom_at(0., 0., f64::from(z)).unwrap();
        // Count clockwise from bottom left, including each corner once.
        let (left, right, top, bottom) = (3 * z, 21 * z, 2 * z, 17 * z);
        let path: Vec<_> = (top + 1..=bottom)
            .rev()
            .map(|y| (left, y))
            .chain((left..right).map(|x| (x, top)))
            .chain((top..bottom).map(|y| (right, y)))
            .chain((left + 1..=right).rev().map(|x| (x, bottom)))
            .collect();
        check_ants(&mut c, &path);
    }
}

#[test]
fn rotated_ellipse_ants_follow_projected_contour_at_unit_and_triple_zoom() {
    use hoshi_core::{
        SelectionArea, SelectionMode,
        geometry::{Frame, Point},
    };

    let mut c = controller();
    c.select(
        SelectionArea::Ellipse(Frame {
            center: Point::new(13., 11.),
            width: 22.,
            height: 10.,
            angle_degrees: 32.,
            flip_horizontal: false,
            flip_vertical: false,
        }),
        SelectionMode::Replace,
    )
    .unwrap();
    let contours = c.selection_contours();
    assert_eq!(contours.len(), 1);
    for zoom in [1., 3.] {
        c.reset_view();
        c.zoom_at(0., 0., zoom).unwrap();
        let mut points: Vec<_> = contours[0]
            .iter()
            .map(|p| ((p.x * zoom).round() as i32, (p.y * zoom).round() as i32))
            .collect();
        points.push(points[0]);
        // Reference rasterizer: interpolate both coordinates with integer
        // fractions, rounding half steps away from the starting vertex.
        let mut path = Vec::new();
        for pair in points.windows(2) {
            let (x, y) = pair[0];
            let (dx, dy) = (pair[1].0 - x, pair[1].1 - y);
            let n = dx.abs().max(dy.abs());
            for i in 0..n {
                let advance = |d: i32| d.signum() * ((i * d.abs() + n / 2) / n);
                path.push((x + advance(dx), y + advance(dy)));
            }
        }
        assert!(!path.is_empty());
        check_ants(&mut c, &path);
    }
}

#[test]
fn pixel_grid_at_eight_times_zoom_marks_only_internal_boundaries() {
    use hoshi_controller::{OverlayOptions, PreviewImage};

    let mut c = Controller::new(5, 3).unwrap();
    c.zoom_at(0., 0., 8.).unwrap();
    let options = OverlayOptions {
        ants_phase: None,
        grid: Some(RED),
    };
    // Five 8px columns and three 8px rows, first inset and then clipped
    // with a boundary exactly at the viewport origin.
    for (dx, dy) in [(3, 2), (-16, -8)] {
        c.pan(f64::from(dx), f64::from(dy)).unwrap();
        let image = c.canvas_overlay_into::<PreviewImage>(47, 29, 1., options);
        assert_eq!((image.width, image.height), (47, 29));
        for (i, pixel) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i as i32 % 47 - dx, i as i32 / 47 - dy);
            let on_grid = (0..40).contains(&x)
                && (0..24).contains(&y)
                && (matches!(x, 8 | 16 | 24 | 32) || matches!(y, 8 | 16));
            assert_eq!(
                *pixel,
                if on_grid { [255, 0, 0, 255] } else { [0; 4] },
                "({x}, {y})"
            );
        }
        c.pan(f64::from(-dx), f64::from(-dy)).unwrap();
    }
}
