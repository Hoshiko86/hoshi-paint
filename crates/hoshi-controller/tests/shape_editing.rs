use hoshi_controller::{
    Controller, ControllerError, EditCursor, HandleKind, InputModifiers, PointerButton,
    ResizeHandle, ShapeMode, Tool,
};
use hoshi_core::{Color, ShapeKind, ShapeStyle};

/// A 100x60 rectangle from (40, 40), left editable. At the default viewport
/// logical and document coordinates coincide.
fn editable() -> Controller {
    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(40., 40.).unwrap();
    c.pointer_move(140., 100.).unwrap();
    c.pointer_up().unwrap();
    c
}

fn handle(c: &Controller, kind: HandleKind) -> (f64, f64) {
    let h = c
        .handle_positions()
        .into_iter()
        .find(|h| h.kind == kind)
        .unwrap();
    (h.x, h.y)
}

fn rotation(c: &Controller) -> i32 {
    c.document().active_shape().unwrap().rotation_degrees
}

#[test]
fn rounded_rectangle_uses_the_selected_radius_and_shift_constraint() {
    let mut c = Controller::new(256, 256).unwrap();
    assert_eq!(c.corner_radius(), 20.0);
    c.set_corner_radius(12.5).unwrap();
    c.set_shape_kind(ShapeKind::RoundedRectangle).unwrap();
    c.set_aspect_lock(true).unwrap();
    c.pointer_down(40., 40.).unwrap();
    c.pointer_move(140., 100.).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(shape.kind, ShapeKind::RoundedRectangle);
    assert_eq!(shape.corner_radius, 12.5);
    assert_eq!((shape.width, shape.height), (100, 100));
}

#[test]
fn corner_radius_edits_are_atomic_and_commit_with_the_shape() {
    let mut c = editable();
    c.set_shape_kind(ShapeKind::RoundedRectangle).unwrap();
    assert_eq!(c.document().active_shape().unwrap().corner_radius, 20.0);
    for (input, expected) in [(1500., 1000.), (0., 0.), (8.5, 8.5)] {
        c.set_corner_radius(input).unwrap();
        assert_eq!(c.corner_radius(), expected);
        assert_eq!(c.document().active_shape().unwrap().corner_radius, expected);
    }
    let before = c.document().active_shape();
    for invalid in [-0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            c.set_corner_radius(invalid),
            Err(ControllerError::InvalidInput)
        );
        assert_eq!(c.corner_radius(), 8.5);
        assert_eq!(c.document().active_shape(), before);
    }
    assert_eq!(c.document().undo_len(), 0);
    c.commit().unwrap();
    assert_eq!(c.document().undo_len(), 1);
    c.pointer_down(10., 10.).unwrap();
    c.pointer_move(80., 60.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().active_shape().unwrap().corner_radius, 8.5);
}

#[test]
fn rounded_rectangle_keeps_its_radius_through_resize_move_and_rotation() {
    let mut c = editable();
    c.set_shape_kind(ShapeKind::RoundedRectangle).unwrap();
    let (x, y) = handle(&c, HandleKind::Resize(ResizeHandle::BottomRight));
    c.pointer_down(x, y).unwrap();
    c.set_corner_radius(15.).unwrap();
    c.pointer_move(160., 120.).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (40, 40, 120, 80)
    );
    assert_eq!(shape.corner_radius, 15.);

    c.pointer_down(60., 60.).unwrap();
    c.pointer_move(70., 80.).unwrap();
    c.pointer_up().unwrap();
    let moved = c.document().active_shape().unwrap();
    assert_eq!((moved.x, moved.y), (50, 60));

    // Rotate from above the new center (110, 100) to its right.
    let (x, y) = handle(&c, HandleKind::Rotate);
    c.pointer_down(x, y).unwrap();
    c.pointer_move(180., 100.).unwrap();
    c.pointer_up().unwrap();
    let rotated = c.document().active_shape().unwrap();
    assert_eq!(rotated.rotation_degrees, 90);
    assert_eq!(rotated.kind, ShapeKind::RoundedRectangle);
    assert_eq!(rotated.corner_radius, 15.);
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn centered_creation_and_constraints_toggle_without_pointer_drift() {
    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(100., 100.).unwrap();
    c.pointer_move(140., 120.).unwrap();
    c.set_input_modifiers(InputModifiers {
        alt: true,
        ..Default::default()
    })
    .unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (60, 80, 80, 40)
    );
    c.set_input_modifiers(InputModifiers {
        alt: true,
        shift: true,
        ..Default::default()
    })
    .unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (60, 60, 80, 80)
    );
    c.set_input_modifiers(InputModifiers::default()).unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (100, 100, 40, 20)
    );
}

#[test]
fn ellipse_reuses_handles_pivot_and_keyboard_translation() {
    let mut c = Controller::new(256, 256).unwrap();
    c.set_shape_kind(ShapeKind::Ellipse).unwrap();
    c.pointer_down(40., 40.).unwrap();
    c.pointer_move(140., 100.).unwrap();
    c.pointer_up().unwrap();
    let handle = c
        .handle_positions()
        .into_iter()
        .find(|h| h.kind == HandleKind::Pivot)
        .unwrap();
    let (x, y) = (handle.x, handle.y);
    c.pointer_down(x, y).unwrap();
    c.pointer_move(x + 20., y - 10.).unwrap();
    c.pointer_up().unwrap();
    let pivot = c.rotation_pivot().unwrap();
    assert_eq!(c.document().undo_len(), 0);
    c.keyboard_transform(1, -1, false, true).unwrap();
    assert_eq!(c.rotation_pivot().unwrap(), pivot.translated(10., -10.));
    assert_eq!(
        c.document().active_shape().unwrap().kind,
        ShapeKind::Ellipse
    );
    c.commit().unwrap();
    assert!(c.handle_positions().is_empty());
    assert_eq!(c.document().undo_len(), 1);
}

#[test]
fn keyboard_nudge_during_resize_survives_pointer_release() {
    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(40., 40.).unwrap();
    c.pointer_move(140., 100.).unwrap();
    c.pointer_up().unwrap();
    c.pointer_down(140., 100.).unwrap();
    c.pointer_move(160., 110.).unwrap();
    c.keyboard_transform(1, 0, false, false).unwrap();
    let expected = c.document().active_shape().unwrap();
    c.pointer_move(160., 110.).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().active_shape().unwrap(), expected);
}

#[test]
fn hover_cursor_reports_each_region_of_an_editable_shape() {
    let c = Controller::new(256, 256).unwrap();
    assert_eq!(c.hover_cursor(90., 70.), EditCursor::Draw, "no shape");
    let c = editable();
    assert_eq!(c.hover_cursor(90., 80.), EditCursor::Move, "inside");
    assert_eq!(
        c.hover_cursor(150., 80.),
        EditCursor::Rotate,
        "just outside"
    );
    assert_eq!(c.hover_cursor(220., 220.), EditCursor::Draw, "far away");
    let (x, y) = handle(&c, HandleKind::Rotate);
    assert_eq!(c.hover_cursor(x, y), EditCursor::Rotate);
    let (x, y) = handle(&c, HandleKind::Pivot);
    assert_eq!(c.hover_cursor(x, y), EditCursor::Pivot);
    // ResizeHandle order: TopLeft, Top, TopRight, Right, BottomRight, Bottom,
    // BottomLeft, Left.
    let expected = [
        EditCursor::ResizeDiagonalBackward,
        EditCursor::ResizeVertical,
        EditCursor::ResizeDiagonalForward,
        EditCursor::ResizeHorizontal,
        EditCursor::ResizeDiagonalBackward,
        EditCursor::ResizeVertical,
        EditCursor::ResizeDiagonalForward,
        EditCursor::ResizeHorizontal,
    ];
    for (kind, cursor) in expected.into_iter().enumerate() {
        let (x, y) = handle(&c, HandleKind::Resize(ResizeHandle::ALL[kind]));
        assert_eq!(c.hover_cursor(x, y), cursor, "handle {kind}");
    }
}

#[test]
fn resize_cursors_follow_the_shape_rotation() {
    let mut c = editable();
    c.set_shape_rotation(90).unwrap();
    let (x, y) = handle(&c, HandleKind::Resize(ResizeHandle::Right));
    assert_eq!(c.hover_cursor(x, y), EditCursor::ResizeVertical, "Right");
    let (x, y) = handle(&c, HandleKind::Resize(ResizeHandle::Top));
    assert_eq!(c.hover_cursor(x, y), EditCursor::ResizeHorizontal, "Top");
}

#[test]
fn hover_cursor_is_draw_for_tools_that_cannot_edit_shapes() {
    let mut c = editable();
    for tool in [Tool::Pan, Tool::Eyedropper, Tool::Brush, Tool::Eraser] {
        c.set_tool(tool).unwrap();
        assert_eq!(c.hover_cursor(90., 80.), EditCursor::Draw, "{tool:?}");
    }
    c.set_tool(Tool::Rectangle).unwrap();
    assert_eq!(c.hover_cursor(90., 80.), EditCursor::Move);
}

#[test]
fn active_rotate_and_pivot_drags_keep_their_cursor_anywhere() {
    let mut c = editable();
    let (x, y) = handle(&c, HandleKind::Rotate);
    c.pointer_down(x, y).unwrap();
    assert_eq!(c.hover_cursor(220., 220.), EditCursor::Rotate);
    c.pointer_up().unwrap();
    let (x, y) = handle(&c, HandleKind::Pivot);
    c.pointer_down(x, y).unwrap();
    assert_eq!(c.hover_cursor(220., 220.), EditCursor::Pivot);
}

#[test]
fn secondary_drag_rotates_and_shift_snaps_to_15_degrees() {
    let mut c = editable();
    // Pivot is the centre (90, 70); start due east of it.
    c.pointer_down_with_button(130., 70., PointerButton::Secondary)
        .unwrap();
    c.pointer_move(90., 110.).unwrap();
    assert_eq!(rotation(&c), 90);
    c.set_input_modifiers(InputModifiers {
        shift: true,
        ..Default::default()
    })
    .unwrap();
    c.pointer_move(130., 59.).unwrap(); // about -15.4 degrees
    assert_eq!(rotation(&c).rem_euclid(15), 0, "{}", rotation(&c));
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 0, "rotation stays editable");
}

#[test]
fn arrow_keys_with_secondary_held_rotate_by_one_or_fifteen_degrees() {
    let mut c = editable();
    // Right button held east of the pivot (90, 70): a rotate drag at 0 degrees.
    c.pointer_down_with_button(130., 70., PointerButton::Secondary)
        .unwrap();
    c.keyboard_transform(1, 0, true, false).unwrap();
    assert_eq!(rotation(&c), 1);
    c.keyboard_transform(0, 1, true, false).unwrap();
    assert_eq!(rotation(&c), 2);
    // Shift replays the held drag with snapping: 2 degrees snaps to 0.
    c.set_aspect_lock(true).unwrap();
    assert_eq!(rotation(&c), 0);
    c.keyboard_transform(1, 0, true, false).unwrap();
    assert_eq!(rotation(&c), 15);
    // The key step re-anchors the drag, so a still pointer keeps the new angle.
    c.pointer_move(130., 70.).unwrap();
    assert_eq!(rotation(&c), 15);
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn keyboard_nudge_during_move_rebases_the_drag_anchor() {
    let mut c = editable();
    // Inside the frame but away from the centre pivot handle.
    c.pointer_down(60., 55.).unwrap();
    c.keyboard_transform(0, 1, false, true).unwrap();
    let nudged = c.document().active_shape().unwrap();
    assert_eq!((nudged.x, nudged.y), (40, 50));
    c.pointer_move(70., 55.).unwrap();
    let moved = c.document().active_shape().unwrap();
    assert_eq!(
        (moved.x, moved.y),
        (50, 50),
        "drag continues from the nudge"
    );
}

#[test]
fn keyboard_transform_without_a_shape_changes_nothing() {
    let mut c = Controller::new(64, 64).unwrap();
    c.keyboard_transform(1, 1, false, false).unwrap();
    c.keyboard_transform(1, 1, true, false).unwrap();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn shape_kind_switch_restyles_the_editable_shape_in_place() {
    let mut c = editable();
    let before = c.document().active_shape().unwrap();
    c.set_shape_kind(ShapeKind::Ellipse).unwrap();
    let after = c.document().active_shape().unwrap();
    assert_eq!(after.kind, ShapeKind::Ellipse);
    assert_eq!(
        (after.x, after.y, after.width, after.height),
        (before.x, before.y, before.width, before.height)
    );
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn unchanged_modifiers_do_not_replay_the_pointer() {
    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(100., 100.).unwrap();
    c.pointer_move(140., 120.).unwrap();
    let shape = c.document().active_shape().unwrap();
    c.set_input_modifiers(InputModifiers::default()).unwrap();
    assert_eq!(c.document().active_shape().unwrap(), shape);
}

#[test]
fn rectangle_press_without_a_shape_starts_a_shape() {
    let mut c = Controller::new(64, 64).unwrap();
    assert_eq!(c.pointer_down(10., 10.), Ok(()));
    assert!(c.is_dragging());
}

#[test]
fn shape_hit_radius_and_rotation_band_stay_in_logical_pixels() {
    use EditCursor::{
        Draw, Move, Pivot, ResizeDiagonalBackward as Back, ResizeDiagonalForward as Forward,
        ResizeHorizontal as Horizontal, ResizeVertical as Vertical, Rotate,
    };
    // Clockwise from top left. Turning 30 degrees rounds to the next 45-degree cursor.
    let cursors = [Back, Vertical, Forward, Horizontal];
    for (angle, offset) in [(0, 0), (30, 1)] {
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        for zoom in [1., 4.] {
            let mut c = editable();
            c.set_shape_rotation(angle).unwrap();
            c.zoom_at(0., 0., zoom).unwrap();
            let view = c.viewport();
            assert_eq!((view.zoom, view.offset_x, view.offset_y), (zoom, 0., 0.));
            // Local offsets from the known center, rotated into logical space.
            let hover = |x: f64, y: f64| {
                c.hover_cursor(
                    90. * zoom + x * cos - y * sin,
                    70. * zoom + x * sin + y * cos,
                )
            };
            let (w, h) = (50. * zoom, 30. * zoom);
            let directions = [
                (-1., -1.),
                (0., -1.),
                (1., -1.),
                (1., 0.),
                (1., 1.),
                (0., 1.),
                (-1., 1.),
                (-1., 0.),
            ];
            for (i, (sx, sy)) in directions.into_iter().enumerate() {
                let outward = |distance: f64| {
                    let d = distance / f64::hypot(sx, sy);
                    hover(sx * (w + d), sy * (h + d))
                };
                assert_eq!(
                    outward(7.9),
                    cursors[(i + offset) % 4],
                    "{angle}° {zoom}x handle {i}"
                );
                assert_eq!(outward(8.1), Rotate);
            }
            // The band extends 12 logical pixels along each local axis.
            assert_eq!(hover(w + 11.9, h + 11.9), Rotate);
            assert_eq!(hover(w + 12.1, h + 11.9), Draw);
            assert_eq!(hover(w + 11.9, h + 12.1), Draw);
            assert_eq!(hover(7.9, 0.), Pivot);
            assert_eq!(hover(8.1, 0.), Move);
            assert_eq!(hover(0., -h - 28. - 7.9), Rotate);
            assert_eq!(hover(0., -h - 28. - 8.1), Draw);

            // Press in the band beyond the bottom-right corner and move a quarter turn.
            let dx = (w + 10.) * cos - (h + 10.) * sin;
            let dy = (w + 10.) * sin + (h + 10.) * cos;
            c.pointer_down(90. * zoom + dx, 70. * zoom + dy).unwrap();
            c.pointer_move(90. * zoom - dy, 70. * zoom + dx).unwrap();
            c.pointer_up().unwrap();
            assert_eq!(rotation(&c), angle + 90);
        }
    }
}

#[test]
fn overlapping_hit_disks_choose_the_nearest_handle() {
    let mut c = editable();
    c.set_shape_bounds(40, 40, 24, 24).unwrap();
    // Top and left are both 12 px from the pivot. The disks include radius 8.
    for (x, y, cursor) in [
        (52., 44., EditCursor::ResizeVertical),
        (52., 48., EditCursor::Pivot),
        (44., 52., EditCursor::ResizeHorizontal),
        (48., 52., EditCursor::Pivot),
        (32., 40., EditCursor::ResizeDiagonalBackward),
    ] {
        assert_eq!(c.hover_cursor(x, y), cursor);
    }
}

#[test]
fn arrows_translate_the_shape_and_rebase_a_crossed_resize() {
    for (shift, control, step) in [(false, false, 1), (true, false, 1), (false, true, 10)] {
        let mut c = editable();
        c.set_aspect_lock(shift).unwrap();
        let mut expected = c.document().active_shape().unwrap();
        // Only Ctrl changes the translation step, even with a resize in progress.
        c.keyboard_transform(-1, 0, false, control).unwrap();
        expected.x -= step;
        assert_eq!(c.document().active_shape(), Some(expected));
        let right = f64::from(expected.x + 100);
        c.pointer_down(right, 100.).unwrap();
        // Cross both axes to put the dragged corner 50x30 above and left of the fixed one.
        c.pointer_move(right - 150., 10.).unwrap();
        c.keyboard_transform(0, 1, false, control).unwrap();
        expected.x -= 50;
        expected.y = 10 + step;
        expected.width = 50;
        expected.height = 30;
        expected.flip_horizontal = true;
        expected.flip_vertical = true;
        assert_eq!(c.document().active_shape(), Some(expected));
        c.pointer_move(right - 160., 4.).unwrap();
        c.pointer_up().unwrap();
        expected.x -= 10;
        expected.y -= 6;
        expected.width = 60;
        expected.height = 36;
        assert_eq!(c.document().active_shape(), Some(expected));
    }
}

#[test]
fn shift_resize_preserves_the_original_ratio_with_a_fixed_opposite_edge() {
    let mut c = editable();
    assert!(!c.aspect_lock());
    c.pointer_down(140., 70.).unwrap();
    c.pointer_move(190., 82.).unwrap();
    c.set_aspect_lock(true).unwrap();
    assert!(c.aspect_lock());
    c.pointer_up().unwrap();
    // 150 at 5:3 gives height 90 centered on the left midpoint (40, 70).
    let s = c.document().active_shape().unwrap();
    assert_eq!((s.x, s.y, s.width, s.height), (40, 25, 150, 90));
}

#[test]
fn handle_hit_radius_validates_before_clamping() {
    let mut c = Controller::default();
    assert_eq!(c.handle_hit_radius(), 8.);
    c.set_handle_hit_radius(1.).unwrap();
    assert_eq!(c.handle_hit_radius(), 1.);
    for radius in [0.99, -1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            c.set_handle_hit_radius(radius),
            Err(ControllerError::InvalidInput)
        );
        assert_eq!(c.handle_hit_radius(), 1.);
    }
    c.set_handle_hit_radius(65.).unwrap();
    assert_eq!(c.handle_hit_radius(), 64.);
}

#[test]
fn handle_hit_radius_extends_rectangle_corner_in_screen_pixels() {
    let mut c = editable();
    // The top-left corner is at (40, 40).
    assert_eq!(c.hover_cursor(25., 40.), EditCursor::Draw);
    c.set_handle_hit_radius(20.).unwrap();
    assert_eq!(c.hover_cursor(25., 40.), EditCursor::ResizeDiagonalBackward);
    assert_eq!(c.hover_cursor(15., 40.), EditCursor::Draw);
}

#[test]
fn handle_hit_radius_applies_to_line_nubs_and_bounds_at_zoom() {
    // At 2x the start nub is at (80, 80) and the next nub is at (200, 80).
    // Drag 10 screen pixels right from 15 or 25 pixels below the line.
    for (x, y, expected_ends) in [
        (80., 95., (45., 220.)),  // start nub only
        (140., 95., (45., 225.)), // padded bounds move the whole line
        (80., 105., (40., 45.)),  // miss starts a new line
    ] {
        let mut c = Controller::new(256, 256).unwrap();
        c.set_tool(Tool::LineCurve).unwrap();
        c.pointer_down(40., 40.).unwrap();
        c.pointer_move(220., 40.).unwrap();
        c.pointer_up().unwrap();
        c.zoom_at(0., 0., 2.).unwrap();
        c.set_handle_hit_radius(20.).unwrap();
        c.pointer_down(x, y).unwrap();
        c.pointer_move(x + 10., y).unwrap();
        c.pointer_up().unwrap();
        let [start, _, _, end] = c.document().active_line().unwrap().points;
        assert_eq!((start.x, end.x), expected_ends);
    }
}

#[test]
fn kind_changes_survive_the_next_resize_rotate_and_move_steps() {
    for handle_kind in [
        Some(HandleKind::Resize(ResizeHandle::BottomRight)),
        Some(HandleKind::Rotate),
        None,
    ] {
        let mut c = editable();
        let (x, y) = handle_kind.map_or((60., 60.), |kind| handle(&c, kind));
        c.pointer_down(x, y).unwrap();
        c.set_shape_kind(ShapeKind::Ellipse).unwrap();
        c.pointer_move(x + 20., y + 10.).unwrap();
        assert_eq!(
            c.document().active_shape().unwrap().kind,
            ShapeKind::Ellipse,
            "{handle_kind:?}"
        );
    }
}

fn increase_outline_width(c: &mut Controller) -> ShapeStyle {
    let width = c.stroke_width_pixels() + 1.;
    c.set_stroke_width_pixels(width).unwrap();
    ShapeStyle::Outline {
        color: c.primary_color(),
        width,
    }
}

#[test]
fn move_keeps_the_new_outline_width() {
    let mut c = editable();
    c.set_shape_mode(ShapeMode::Outline).unwrap();
    c.pointer_down(60., 60.).unwrap();
    let outline = increase_outline_width(&mut c);
    c.pointer_move(70., 80.).unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!((shape.x, shape.y), (50, 60));
    assert_eq!(shape.style, outline);
}

#[test]
fn resize_keeps_the_new_outline_width_and_kind() {
    let mut c = editable();
    c.set_shape_mode(ShapeMode::Outline).unwrap();
    let (x, y) = handle(&c, HandleKind::Resize(ResizeHandle::BottomRight));
    c.pointer_down(x, y).unwrap();
    let outline = increase_outline_width(&mut c);
    c.set_shape_kind(ShapeKind::RoundedRectangle).unwrap();
    c.pointer_move(x + 20., y + 10.).unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!((shape.width, shape.height), (120, 70));
    assert_eq!(shape.kind, ShapeKind::RoundedRectangle);
    assert_eq!(shape.style, outline);
}

#[test]
fn rotate_keeps_the_new_fill_mode_and_color() {
    let mut c = editable();
    let (x, y) = handle(&c, HandleKind::Rotate);
    c.pointer_down(x, y).unwrap();
    let fill = Color::rgba(20, 80, 160, 255);
    c.set_shape_mode(ShapeMode::Both).unwrap();
    c.set_secondary_color(fill).unwrap();
    c.pointer_move(160., 70.).unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(shape.rotation_degrees, 90);
    assert_eq!(
        shape.style,
        ShapeStyle::Both {
            fill,
            outline: c.primary_color(),
            width: c.stroke_width_pixels(),
        }
    );
}
