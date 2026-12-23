use hoshi_controller::{
    Controller, ControllerError, HandleKind, ResizeHandle, ScrollAnchor, Tool, ZoomStep,
};
use hoshi_core::{Color, SelectionArea, SelectionMode};

fn draw(controller: &mut Controller) {
    controller.pointer_down(2.0, 3.0).unwrap();
    controller.pointer_move(7.0, 9.0).unwrap();
    controller.pointer_up().unwrap();
}

#[test]
fn release_leaves_adjustable_preview_and_commit_is_one_undo() {
    let mut controller = Controller::new(16, 16).unwrap();
    draw(&mut controller);
    assert_eq!(controller.document().undo_len(), 0);
    assert!(
        controller.document().layers()[0]
            .pixels()
            .iter()
            .all(|pixel| pixel.a == 0)
    );
    controller.nudge_shape(1, -1).unwrap();
    controller.set_shape_bounds(3, 2, 5, 6).unwrap();
    let preview = controller.composite();
    assert!(controller.commit().unwrap());
    assert_eq!(controller.document().undo_len(), 1);
    assert_eq!(controller.composite(), preview);
    controller.undo().unwrap();
    assert!(controller.composite().iter().all(|pixel| pixel.a == 0));
    controller.redo().unwrap();
    assert_eq!(controller.composite(), preview);
}

#[test]
fn zoom_is_pointer_anchored_and_physical_scale_is_applied_once() {
    let mut controller = Controller::new(16, 16).unwrap();
    controller.pan(23.0, -7.0).unwrap();
    let before = controller.viewport().to_document(101.0, 80.0);
    controller.zoom_at(101.0, 80.0, 2.5).unwrap();
    let after = controller.viewport().to_document(101.0, 80.0);
    assert!((before.0 - after.0).abs() < 1e-10);
    assert!((before.1 - after.1).abs() < 1e-10);
    assert_eq!(
        controller
            .viewport()
            .physical_to_document(202.0, 160.0, 2.0),
        Some(after)
    );
    let logical = controller.viewport().to_logical(after.0, after.1);
    assert_eq!(logical, (101.0, 80.0));
    assert_eq!(
        controller.viewport().physical_to_document(1.0, 2.0, 0.0),
        None
    );
}

#[test]
fn zoom_steps_follow_presets_and_stop_at_both_limits() {
    let mut c = Controller::new(100, 100).unwrap();
    for zoom in [
        1.5, 2., 3., 4., 5., 6., 8., 10., 12., 14., 16., 20., 24., 28., 32., 40., 48., 56., 64.,
        64.,
    ] {
        c.zoom_step_at(0., 0., ZoomStep::In).unwrap();
        assert_eq!(c.viewport().zoom, zoom);
    }
    c.reset_view();
    for zoom in [
        0.67,
        0.50,
        0.33,
        0.25,
        0.20,
        0.16,
        0.12,
        0.08,
        0.06,
        0.05,
        0.04,
        0.03,
        0.02,
        0.01,
        0.005,
        0.0025,
        0.00125,
        0.000625,
        0.0003125,
        1. / 4096.,
        1. / 4096.,
    ] {
        c.zoom_step_at(0., 0., ZoomStep::Out).unwrap();
        assert_eq!(c.viewport().zoom, zoom);
    }
    c.zoom_step_at(0., 0., ZoomStep::In).unwrap();
    assert_eq!(c.viewport().zoom, 0.0003125);
}

#[test]
fn zoom_steps_from_between_presets_keep_the_anchor_fixed() {
    for (direction, zoom) in [(ZoomStep::In, 1.5), (ZoomStep::Out, 1.)] {
        let mut c = Controller::new(100, 100).unwrap();
        c.pan(23., -7.).unwrap();
        c.zoom_at(0., 0., 1.3).unwrap();
        let before = c.viewport().to_document(101., 80.);
        c.zoom_step_at(101., 80., direction).unwrap();
        assert_eq!(c.viewport().zoom, zoom);
        let after = c.viewport().to_document(101., 80.);
        assert!((before.0 - after.0).abs() < 1e-10);
        assert!((before.1 - after.1).abs() < 1e-10);
    }
}

#[test]
fn fit_centers_small_images_at_actual_size_and_shrinks_large_images_with_margins() {
    let mut small = Controller::new(100, 100).unwrap();
    small.fit_viewport(800., 600.).unwrap();
    assert_eq!(small.viewport().zoom, 1.);
    assert_eq!(small.viewport().to_logical(50., 50.), (400., 300.));

    let mut large = Controller::new(4000, 3000).unwrap();
    large.fit_viewport(800., 600.).unwrap();
    let view = large.viewport();
    assert_eq!(view.zoom, 568. / 3000.);
    assert!(view.offset_x >= 16. && view.offset_y >= 16.);
    let (right, bottom) = view.to_logical(4000., 3000.);
    assert!(right <= 784. && bottom <= 584.);
}

#[test]
fn pan_and_zoom_do_not_modify_pixels_or_active_shape() {
    let mut controller = Controller::new(16, 16).unwrap();
    draw(&mut controller);
    let before = controller.composite();
    let shape = controller.document().active_shape();
    controller.set_tool(Tool::Pan).unwrap();
    controller.pointer_down(10.0, 10.0).unwrap();
    controller.pointer_move(14.0, 8.0).unwrap();
    controller.pointer_up().unwrap();
    assert_eq!(
        (
            controller.viewport().offset_x,
            controller.viewport().offset_y
        ),
        (4.0, -2.0)
    );
    controller.zoom_at(10.0, 10.0, 2.0).unwrap();
    assert_eq!(controller.composite(), before);
    assert_eq!(controller.document().active_shape(), shape);
    assert_eq!(controller.document().undo_len(), 0);
}

#[test]
fn move_drag_uses_document_coordinates_after_zoom() {
    let mut controller = Controller::new(128, 128).unwrap();
    controller.pointer_down(20.0, 20.0).unwrap();
    controller.pointer_move(80.0, 80.0).unwrap();
    controller.pointer_up().unwrap();
    controller.zoom_at(0.0, 0.0, 2.0).unwrap();
    // Grab the interior, away from the resize handles and central pivot.
    controller.pointer_down(80.0, 80.0).unwrap();
    controller.pointer_move(86.0, 84.0).unwrap();
    controller.pointer_up().unwrap();
    let shape = controller.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (23, 22, 60, 60)
    );
}

#[test]
fn focus_loss_cancels_drag_and_preserves_committed_work() {
    let mut controller = Controller::new(16, 16).unwrap();
    draw(&mut controller);
    controller.commit().unwrap();
    let before = controller.composite();
    controller.pointer_down(1.0, 1.0).unwrap();
    controller.pointer_move(12.0, 12.0).unwrap();
    controller.cancel_pointer().unwrap();
    assert!(!controller.is_dragging());
    assert!(controller.document().active_shape().is_none());
    assert_eq!(controller.document().undo_len(), 1);
    assert_eq!(controller.composite(), before);
    controller.pointer_move(15.0, 15.0).unwrap();
    assert_eq!(controller.composite(), before);
}

#[test]
fn drawing_clips_outside_drag_and_rejects_nonfinite_input_without_mutation() {
    let mut controller = Controller::new(16, 16).unwrap();
    controller.pointer_down(0.0, 0.0).unwrap();
    controller.pointer_move(1000.0, 1000.0).unwrap();
    controller.pointer_up().unwrap();
    let shape = controller.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (0, 0, 16, 16)
    );
    let before = controller.viewport();
    assert_eq!(
        controller.zoom_at(0.0, 0.0, f64::NAN),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(
        controller.pan(f64::INFINITY, 0.0),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(
        controller.pointer_move(f64::NAN, 0.0),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(controller.viewport(), before);
    assert_eq!(controller.document().active_shape(), Some(shape));
}

#[test]
fn checkerboard_is_opaque_without_changing_document_pixels() {
    let mut controller = Controller::new(16, 16).unwrap();
    let empty = controller.preview_rgba();
    assert_eq!(&empty[0..4], &[224, 224, 224, 255]);
    assert_eq!(&empty[32..36], &[192, 192, 192, 255]);
    controller
        .set_primary_color(Color::rgba(255, 0, 0, 128))
        .unwrap();
    controller.pointer_down(0.0, 0.0).unwrap();
    controller.pointer_move(2.0, 2.0).unwrap();
    controller.pointer_up().unwrap();
    assert_eq!(&controller.preview_rgba()[0..4], &[240, 112, 112, 255]);
    assert_eq!(controller.composite()[0], Color::rgba(255, 0, 0, 128));
    assert_eq!(
        controller.document().layers()[0].pixels()[0],
        Color::TRANSPARENT
    );
}

#[test]
fn color_and_layer_name_editing_follow_document_history() {
    let mut controller = Controller::new(16, 16).unwrap();
    draw(&mut controller);
    let red = Color::rgba(255, 0, 0, 255);
    controller.set_primary_color(red).unwrap();
    assert_eq!(controller.composite()[3 * 16 + 2], red);
    controller.rename_layer("Ink").unwrap();
    assert!(controller.document().active_shape().is_none());
    assert_eq!(controller.document().layers()[0].name(), "Ink");
    assert_eq!(controller.document().undo_len(), 2);
    controller.undo().unwrap();
    assert_eq!(controller.document().layers()[0].name(), "Background");
    assert_eq!(controller.composite()[3 * 16 + 2], red);
}

#[test]
fn click_and_zero_area_drag_do_not_create_pixels_or_history() {
    let mut controller = Controller::new(16, 16).unwrap();
    controller.pointer_down(2.0, 3.0).unwrap();
    controller.pointer_up().unwrap();
    assert!(controller.document().active_shape().is_none());
    assert!(!controller.commit().unwrap());
    assert_eq!(controller.document().undo_len(), 0);

    controller.pointer_down(2.0, 3.0).unwrap();
    controller.pointer_move(8.0, 9.0).unwrap();
    assert!(controller.document().active_shape().is_some());
    controller.pointer_move(2.0, 9.0).unwrap();
    controller.pointer_up().unwrap();
    assert!(controller.document().active_shape().is_none());
    assert!(!controller.commit().unwrap());
    assert_eq!(controller.document().undo_len(), 0);
}

#[test]
fn workspace_click_commits_existing_shape_without_painting_extra_pixels() {
    let mut controller = Controller::new(16, 16).unwrap();
    draw(&mut controller);
    let pixels = controller.composite();
    // Distant workspace clicks finish the current shape, but never paint there.
    for (x, y) in [(-1000.0, 1.0), (1.0, -1000.0), (1000.0, 1.0), (1.0, 1000.0)] {
        controller.pointer_down(x, y).unwrap();
        controller.pointer_move(5.0, 6.0).unwrap();
        controller.pointer_up().unwrap();
        assert!(controller.document().active_shape().is_none());
        assert_eq!(controller.document().undo_len(), 1);
        assert_eq!(controller.composite(), pixels);
    }
}

fn large_controller() -> Controller {
    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(20.0, 30.0).unwrap();
    c.pointer_move(100.0, 90.0).unwrap();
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

#[test]
fn corners_and_edges_resize_preview_under_zoom_without_committing() {
    let mut c = large_controller();
    c.zoom_at(0.0, 0.0, 2.0).unwrap();
    c.pan(17.0, -8.0).unwrap();
    let fixed = handle(&c, HandleKind::Resize(ResizeHandle::TopLeft));
    let br = handle(&c, HandleKind::Resize(ResizeHandle::BottomRight));
    c.pointer_down(br.0, br.1).unwrap();
    c.pointer_move(br.0 + 20.0, br.1 + 40.0).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (20, 30, 90, 80)
    );
    assert_eq!(handle(&c, HandleKind::Resize(ResizeHandle::TopLeft)), fixed);
    assert_eq!(c.document().undo_len(), 0);

    let right = handle(&c, HandleKind::Resize(ResizeHandle::Right));
    c.pointer_down(right.0 + 3.0, right.1 + 2.0).unwrap();
    // Grab offset does not cause the handle to jump; tangential motion is ignored.
    c.pointer_move(right.0 + 23.0, right.1 + 50.0).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!((shape.width, shape.height), (100, 80));
    assert_eq!(handle(&c, HandleKind::Resize(ResizeHandle::TopLeft)), fixed);
}

#[test]
fn all_eight_handles_resize_their_axes_and_preserve_opposite_points() {
    let signs = [
        (-1.0, -1.0),
        (0.0, -1.0),
        (1.0, -1.0),
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
        (-1.0, 1.0),
        (-1.0, 0.0),
    ];
    for (kind, (sx, sy)) in signs.into_iter().enumerate() {
        let mut c = large_controller();
        let selected = handle(&c, HandleKind::Resize(ResizeHandle::ALL[kind]));
        let opposite = handle(&c, HandleKind::Resize(ResizeHandle::ALL[(kind + 4) % 8]));
        c.pointer_down(selected.0, selected.1).unwrap();
        c.pointer_move(selected.0 + sx * 20.0, selected.1 + sy * 30.0)
            .unwrap();
        c.pointer_up().unwrap();
        let shape = c.document().active_shape().unwrap();
        assert_eq!(shape.width, if sx == 0.0 { 80 } else { 100 });
        assert_eq!(shape.height, if sy == 0.0 { 60 } else { 90 });
        assert_eq!(
            handle(&c, HandleKind::Resize(ResizeHandle::ALL[(kind + 4) % 8])),
            opposite
        );
        assert_eq!(c.document().undo_len(), 0);
    }
}

#[test]
fn rotated_resize_keeps_the_opposite_anchor_fixed() {
    let mut c = large_controller();
    c.set_shape_rotation(37).unwrap();
    let fixed = handle(&c, HandleKind::Resize(ResizeHandle::BottomRight));
    let corner = handle(&c, HandleKind::Resize(ResizeHandle::TopLeft));
    c.pointer_down(corner.0, corner.1).unwrap();
    c.pointer_move(corner.0 - 30.0, corner.1 - 30.0).unwrap();
    c.pointer_up().unwrap();
    let after = handle(&c, HandleKind::Resize(ResizeHandle::BottomRight));
    // Integer raster bounds permit at most half a pixel of rounding per axis.
    assert!((after.0 - fixed.0).hypot(after.1 - fixed.1) <= 0.71);
    assert_eq!(c.document().active_shape().unwrap().rotation_degrees, 37);
    let edge_fixed = handle(&c, HandleKind::Resize(ResizeHandle::Left));
    let edge = handle(&c, HandleKind::Resize(ResizeHandle::Right));
    let height = c.document().active_shape().unwrap().height;
    c.pointer_down(edge.0, edge.1).unwrap();
    c.pointer_move(edge.0 + 30.0, edge.1 + 20.0).unwrap();
    c.pointer_up().unwrap();
    let after = handle(&c, HandleKind::Resize(ResizeHandle::Left));
    assert!((after.0 - edge_fixed.0).hypot(after.1 - edge_fixed.1) <= 0.71);
    assert_eq!(c.document().active_shape().unwrap().height, height);
}

#[test]
fn rotation_handle_keeps_center_and_commits_as_one_undoable_action() {
    let mut c = large_controller();
    let knob = handle(&c, HandleKind::Rotate);
    assert_eq!(c.handle_positions().len(), 10);
    assert_eq!(knob, (60.0, 2.0));
    c.pointer_down(knob.0, knob.1).unwrap();
    c.pointer_move(118.0, 60.0).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (20, 30, 80, 60)
    );
    assert_eq!(shape.rotation_degrees, 90);
    let knob = handle(&c, HandleKind::Rotate);
    assert!((knob.0 - 118.0).abs() < 1e-10 && (knob.1 - 60.0).abs() < 1e-10);
    let preview = c.composite();
    assert!(c.commit().unwrap());
    assert!(c.handle_positions().is_empty());
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(c.composite(), preview);
    c.undo().unwrap();
    assert!(c.composite().iter().all(|p| p.a == 0));
    c.redo().unwrap();
    assert_eq!(c.composite(), preview);
}

#[test]
fn rotation_wraps_without_jumping_and_ignores_the_undefined_center_angle() {
    let mut c = large_controller();
    c.set_shape_rotation(359).unwrap();
    let knob = handle(&c, HandleKind::Rotate);
    c.pointer_down(knob.0, knob.1).unwrap();
    c.pointer_move(60.0, 60.0).unwrap();
    assert_eq!(c.document().active_shape().unwrap().rotation_degrees, 359);
    let theta = (-89.0_f64).to_radians();
    c.pointer_move(60.0 + 58.0 * theta.cos(), 60.0 + 58.0 * theta.sin())
        .unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().active_shape().unwrap().rotation_degrees, 1);
}

#[test]
fn rotation_knob_offset_is_zoom_independent_and_pan_ignores_handles() {
    let mut c = large_controller();
    c.zoom_at(0.0, 0.0, 3.0).unwrap();
    let top = handle(&c, HandleKind::Resize(ResizeHandle::Top));
    let knob = handle(&c, HandleKind::Rotate);
    assert!(((top.0 - knob.0).hypot(top.1 - knob.1) - 28.0).abs() < 1e-10);
    let before = c.document().active_shape();
    c.set_tool(Tool::Pan).unwrap();
    let corner = handle(&c, HandleKind::Resize(ResizeHandle::TopLeft));
    c.pointer_down(corner.0, corner.1).unwrap();
    c.pointer_move(corner.0 + 15.0, corner.1 - 5.0).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().active_shape(), before);
    assert_eq!((c.viewport().offset_x, c.viewport().offset_y), (15.0, -5.0));
}

#[test]
fn crossing_an_opposite_edge_flips_and_cancel_discards_preview() {
    let mut c = large_controller();
    let edge = handle(&c, HandleKind::Resize(ResizeHandle::Right));
    c.pointer_down(edge.0, edge.1).unwrap();
    c.pointer_move(-500.0, edge.1).unwrap();
    c.pointer_up().unwrap();
    let shape = c.document().active_shape().unwrap();
    assert_eq!((shape.x, shape.width), (-500, 520));
    assert!(shape.flip_horizontal);
    c.cancel();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.document().undo_len(), 0);
    assert!(c.composite().iter().all(|p| p.a == 0));
}

#[test]
fn invalid_layer_name_does_not_commit_preview_and_names_are_bounded() {
    let mut controller = Controller::new(16, 16).unwrap();
    draw(&mut controller);
    let shape = controller.document().active_shape();
    for name in [" ".to_string(), "x".repeat(129)] {
        assert_eq!(
            controller.rename_layer(&name),
            Err(ControllerError::InvalidLayerName)
        );
        assert_eq!(controller.document().active_shape(), shape);
        assert_eq!(controller.document().undo_len(), 0);
    }
    let name = "絵".repeat(128);
    controller.rename_layer(&name).unwrap();
    assert_eq!(controller.document().layers()[0].name(), name);
}

#[test]
fn huge_finite_view_changes_are_rejected_before_float_conversion_for_ui() {
    let mut controller = Controller::new(16, 16).unwrap();
    let view = controller.viewport();
    assert_eq!(
        controller.pan(f64::MAX, 0.0),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(
        controller.zoom_at(f64::MAX / 2.0, 0.0, 2.0),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(controller.viewport(), view);
    controller.zoom_at(10.0, 10.0, f64::MAX).unwrap();
    assert_eq!(controller.viewport().zoom, 64.0);
    controller.zoom_at(10.0, 10.0, f64::MIN_POSITIVE).unwrap();
    assert_eq!(controller.viewport().zoom, 1.0 / 4096.0);
}

#[test]
fn shift_corner_resize_preserves_ratio_and_rotated_opposite_anchor() {
    for corner in [0, 2, 4, 6] {
        let mut c = Controller::new(256, 256).unwrap();
        c.pointer_down(40.0, 40.0).unwrap();
        c.pointer_move(120.0, 80.0).unwrap();
        c.pointer_up().unwrap();
        c.set_shape_rotation(37).unwrap();
        c.zoom_at(0.0, 0.0, 2.0).unwrap();
        let handle = c.handle_positions()[corner];
        let fixed = c.handle_positions()[(corner + 4) % 8];
        c.set_aspect_lock(true).unwrap();
        c.pointer_down(handle.x, handle.y).unwrap();
        c.pointer_move(handle.x + 42.0, handle.y - 13.0).unwrap();
        let shape = c.document().active_shape().unwrap();
        assert!((f64::from(shape.width) - 2.0 * f64::from(shape.height)).abs() <= 1.0);
        let after = c.handle_positions()[(corner + 4) % 8];
        assert!((fixed.x - after.x).hypot(fixed.y - after.y) <= 1.42);
        assert_eq!(shape.rotation_degrees, 37);
        assert_eq!(c.document().undo_len(), 0);
    }
}

#[test]
fn shift_can_toggle_mid_drag_and_constrains_edge_handles() {
    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(40.0, 40.0).unwrap();
    c.pointer_move(120.0, 80.0).unwrap();
    c.pointer_up().unwrap();
    c.pointer_down(120.0, 80.0).unwrap();
    c.pointer_move(160.0, 80.0).unwrap();
    assert_eq!(c.document().active_shape().unwrap().width, 120);
    c.set_aspect_lock(true).unwrap();
    let locked = c.document().active_shape().unwrap();
    assert_eq!((locked.width, locked.height), (112, 56));
    c.set_aspect_lock(false).unwrap();
    assert_eq!(
        (
            c.document().active_shape().unwrap().width,
            c.document().active_shape().unwrap().height
        ),
        (120, 40)
    );
    c.set_aspect_lock(true).unwrap();
    c.pointer_up().unwrap();
    c.commit().unwrap();
    assert_eq!(c.document().undo_len(), 1);
    c.undo().unwrap();
    c.redo().unwrap();
    assert_eq!(
        c.document().layers()[0]
            .pixels()
            .iter()
            .filter(|p| p.a != 0)
            .count(),
        112 * 56
    );

    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(40.0, 40.0).unwrap();
    c.pointer_move(120.0, 80.0).unwrap();
    c.pointer_up().unwrap();
    c.set_aspect_lock(true).unwrap();
    c.pointer_down(120.0, 60.0).unwrap();
    c.pointer_move(160.0, 70.0).unwrap();
    let edge = c.document().active_shape().unwrap();
    assert_eq!((edge.width, edge.height), (120, 60));
    c.cancel_pointer().unwrap();
    assert!(!c.aspect_lock());
}

#[test]
fn rectangle_interior_moves_rotated_shape_under_zoom_and_outside_starts_new_shape() {
    let mut c = large_controller();
    c.set_shape_rotation(45).unwrap();
    c.zoom_at(0., 0., 2.5).unwrap();
    c.pan(17., -9.).unwrap();
    let original = c.document().active_shape().unwrap();
    // This interior point is beyond the unrotated top edge, but inside the
    // rotated rectangle and away from every handle.
    let p = c.viewport().to_logical(40., 29.);
    c.pointer_down(p.0, p.1).unwrap();
    c.pointer_move(p.0 + 25., p.1 - 10.).unwrap();
    c.pointer_up().unwrap();
    let moved = c.document().active_shape().unwrap();
    assert_eq!((moved.x, moved.y), (original.x + 10, original.y - 4));
    assert_eq!(
        (moved.width, moved.height, moved.rotation_degrees),
        (80, 60, 45)
    );
    assert_eq!(c.document().undo_len(), 0);
    // In the axis-aligned bounds, but outside the rotated bounds and handles.
    let p = c.viewport().to_logical(31., 27.);
    c.pointer_down(p.0, p.1).unwrap();
    let end = c.viewport().to_logical(8., 8.);
    c.pointer_move(end.0, end.1).unwrap();
    c.pointer_up().unwrap();
    assert_eq!(c.document().undo_len(), 1);
    let next = c.document().active_shape().unwrap();
    assert_eq!((next.x, next.y, next.width, next.height), (8, 8, 23, 19));
    assert_eq!(next.rotation_degrees, 0);
}

#[test]
fn shift_creation_is_square_in_all_directions_and_at_clipped_edges() {
    for (anchor, end, expected_size) in [
        ((80.0, 80.0), (140.0, 100.0), 60),
        ((80.0, 80.0), (20.0, 100.0), 60),
        ((80.0, 80.0), (140.0, 60.0), 60),
        ((80.0, 80.0), (20.0, 60.0), 60),
        ((80.25, 80.75), (140.1, 100.1), 61),
        ((80.25, 80.75), (20.1, 60.1), 61),
        ((240.0, 80.0), (400.0, 100.0), 16),
        ((10.0, 10.0), (-100.0, -20.0), 10),
        ((80.0, 80.0), (120.0, 80.0), 40),
    ] {
        let mut c = Controller::new(256, 192).unwrap();
        c.set_aspect_lock(true).unwrap();
        c.pointer_down(anchor.0, anchor.1).unwrap();
        c.pointer_move(end.0, end.1).unwrap();
        c.pointer_up().unwrap();
        let s = c.document().active_shape().unwrap();
        assert_eq!(
            (s.width, s.height),
            (expected_size, expected_size),
            "{anchor:?} -> {end:?}"
        );
        assert!(s.x >= 0 && s.y >= 0);
        assert!(s.x as u32 + s.width <= 256 && s.y as u32 + s.height <= 192);
        assert_eq!(c.document().undo_len(), 0);
        let preview = c.composite();
        c.commit().unwrap();
        assert_eq!(c.document().undo_len(), 1);
        c.undo().unwrap();
        c.redo().unwrap();
        assert_eq!(c.composite(), preview);
    }
}

#[test]
fn shift_creation_toggles_live_without_moving_and_click_creates_nothing() {
    let mut c = Controller::new(256, 256).unwrap();
    c.pointer_down(40.0, 40.0).unwrap();
    c.pointer_move(120.0, 80.0).unwrap();
    c.set_aspect_lock(true).unwrap();
    let s = c.document().active_shape().unwrap();
    assert_eq!((s.x, s.y, s.width, s.height), (40, 40, 80, 80));
    c.set_aspect_lock(false).unwrap();
    let s = c.document().active_shape().unwrap();
    assert_eq!((s.width, s.height), (80, 40));
    c.pointer_move(40.0, 40.0).unwrap();
    c.set_aspect_lock(true).unwrap();
    c.pointer_up().unwrap();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn scroll_to_places_zoomed_corners_and_rejects_invalid_moves_atomically() {
    let mut c = Controller::new(80, 20).unwrap();
    c.zoom_at(0., 0., 2.5).unwrap();
    c.pan(-23., 42.).unwrap();
    for (anchor, expected) in [
        (ScrollAnchor::TopLeft, (0., 0.)),
        (ScrollAnchor::BottomRight, (-100., 30.)),
        (ScrollAnchor::TopLeftToCenter, (50., 40.)),
        (ScrollAnchor::BottomRightToCenter, (-150., -10.)),
    ] {
        c.scroll_to(anchor, 100., 80.).unwrap();
        let view = c.viewport();
        assert_eq!((view.offset_x, view.offset_y), expected);
        assert_eq!(view.zoom, 2.5);
    }
    let before = c.viewport();
    for (w, h) in [
        (0., 80.),
        (100., -1.),
        (f64::NAN, 80.),
        (100., f64::INFINITY),
        (100., 2e9),
    ] {
        assert!(matches!(
            c.scroll_to(ScrollAnchor::BottomRight, w, h),
            Err(ControllerError::InvalidInput)
        ));
        assert_eq!(c.viewport(), before);
    }
}

#[test]
fn fit_viewport_centers_with_adaptive_margins_and_zoom_limits() {
    // Hand-computed: 16 px per side leaves 512 x 256 in the large workspace.
    // The small workspaces reserve 8 per side (a quarter of the shorter side).
    // The long strip reaches minimum zoom at 64 px wide, even if that crops it.
    for (image, workspace, zoom, offsets) in [
        ((1024, 128), (544., 288.), 0.5, (16., 112.)),
        ((128, 1024), (544., 288.), 0.25, (256., 16.)),
        ((5, 7), (544., 288.), 1., (269.5, 140.5)),
        ((262144, 8), (544., 288.), 1. / 512., (16., 143.9921875)),
        ((1024, 128), (48., 32.), 1. / 32., (8., 14.)),
        ((128, 1024), (32., 48.), 1. / 32., (14., 8.)),
        ((5, 7), (48., 32.), 1., (21.5, 12.5)),
        ((262144, 8), (48., 32.), 1. / 4096., (-8., 15.9990234375)),
    ] {
        let mut c = Controller::new(image.0, image.1).unwrap();
        c.fit_viewport(workspace.0, workspace.1).unwrap();
        let v = c.viewport();
        assert_eq!((v.zoom, (v.offset_x, v.offset_y)), (zoom, offsets));
    }
}

#[test]
fn zoom_to_selection_fits_and_centers_bounds_without_changing_history() {
    for (width, height, window, zoom) in [
        (32., 8., (288., 160.), 8.),
        (128., 256., (160., 96.), 0.25),
        (8., 4., (48., 32.), 4.),
        (1., 1., (800., 600.), 64.),
        (128., 64., (1. / 64., 1. / 64.), 1. / 4096.),
    ] {
        let mut c = Controller::new(320, 320).unwrap();
        let (x, y) = (37., 19.);
        c.select(
            SelectionArea::Rectangle {
                x,
                y,
                width,
                height,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        let history = c.history_steps();
        c.zoom_to_selection(window.0, window.1).unwrap();
        let v = c.viewport();
        assert_eq!(v.zoom, zoom);
        assert_eq!(
            v.to_logical(x + width / 2., y + height / 2.),
            (window.0 / 2., window.1 / 2.)
        );
        assert_eq!(c.history_steps(), history);
    }
}

#[test]
fn zoom_to_selection_without_selection_matches_fit_viewport() {
    let mut c = Controller::new(128, 80).unwrap();
    for (width, height) in [(800., 600.), (48., 32.)] {
        c.fit_viewport(width, height).unwrap();
        let expected = c.viewport();
        c.reset_view();
        c.zoom_to_selection(width, height).unwrap();
        assert_eq!(c.viewport(), expected);
    }
}

#[test]
fn center_viewport_splits_spare_space_or_overflow_at_current_zoom() {
    // Hand-computed half-differences, retaining fractional pixels on each axis.
    for (image, workspace, zoom, offsets) in [
        ((80, 40), (201., 101.), 0.5, (80.5, 40.5)),
        ((81, 41), (200., 100.), 1., (59.5, 29.5)),
        ((81, 41), (100., 80.), 1.5, (-10.75, 9.25)),
        ((80, 40), (100., 60.), 2., (-30., -10.)),
    ] {
        let mut c = Controller::new(image.0, image.1).unwrap();
        c.zoom_at(0., 0., zoom).unwrap();
        c.center_viewport(workspace.0, workspace.1).unwrap();
        let v = c.viewport();
        assert_eq!((v.zoom, (v.offset_x, v.offset_y)), (zoom, offsets));
    }
}

#[test]
fn invalid_workspace_dimensions_leave_the_view_unchanged() {
    let mut c = Controller::new(80, 40).unwrap();
    c.select_all().unwrap();
    c.zoom_at(12., 17., 2.).unwrap();
    let before = c.viewport();
    for bad in [0., -1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 3e9] {
        for (w, h) in [(bad, 100.), (200., bad)] {
            assert!(matches!(
                c.zoom_to_selection(w, h),
                Err(ControllerError::InvalidInput)
            ));
            assert_eq!(c.viewport(), before);
            assert!(matches!(
                c.fit_viewport(w, h),
                Err(ControllerError::InvalidInput)
            ));
            assert_eq!(c.viewport(), before);
            assert!(matches!(
                c.center_viewport(w, h),
                Err(ControllerError::InvalidInput)
            ));
            assert_eq!(c.viewport(), before);
            assert!(matches!(
                c.scroll_to(ScrollAnchor::BottomRight, w, h),
                Err(ControllerError::InvalidInput)
            ));
            assert_eq!(c.viewport(), before);
        }
    }
}

#[test]
fn zoom_keeps_on_and_off_image_points_under_the_cursor() {
    // Property: the same document point projects back to the cursor after
    // each zoom. Binary fractions keep the round trip exact even at the caps.
    for (x, y) in [(17.5, 6.), (-30., 12.), (300., 240.)] {
        let mut c = Controller::new(80, 40).unwrap();
        c.pan(10., -4.).unwrap();
        let point = c.viewport().to_document(x, y);
        for (factor, zoom) in [(2., 2.), (0.25, 0.5), (256., 64.), (1e-9, 1. / 4096.)] {
            c.zoom_at(x, y, factor).unwrap();
            assert_eq!(c.viewport().zoom, zoom);
            assert_eq!(c.viewport().to_logical(point.0, point.1), (x, y));
        }
    }
}

#[test]
fn physical_pixels_round_trip_through_logical_coordinates() {
    let mut c = Controller::new(80, 40).unwrap();
    c.zoom_at(0., 0., 1.5).unwrap();
    c.pan(-12., 7.).unwrap();
    let v = c.viewport();
    // Document to physical is the logical projection scaled once by the adapter.
    for point in [(3.5, 19.), (-8., 70.25)] {
        let (x, y) = v.to_logical(point.0, point.1);
        for scale in [1.5, 2.] {
            assert_eq!(
                v.physical_to_document(x * scale, y * scale, scale),
                Some(point)
            );
        }
    }
    for scale in [-1., f64::INFINITY, f64::NAN] {
        assert_eq!(v.physical_to_document(1., 2., scale), None);
    }
    // A finite physical coordinate can overflow on either axis during conversion.
    assert_eq!(v.physical_to_document(f64::MAX, 2., 0.5), None);
    assert_eq!(v.physical_to_document(1., f64::MAX, 0.5), None);
}

#[test]
fn viewport_operations_accept_exact_offset_limits_and_reject_overflow() {
    const LIMIT: f64 = 1_000_000_000.;
    let mut c = Controller::new(80, 40).unwrap();
    // At 1x, an extra two billion pixels leave exactly LIMIT on each side.
    let (w, h) = (2. * LIMIT + 80., 2. * LIMIT + 40.);
    c.fit_viewport(w, h).unwrap();
    assert_eq!(
        (c.viewport().offset_x, c.viewport().offset_y),
        (LIMIT, LIMIT)
    );
    c.reset_view();
    c.center_viewport(w, h).unwrap();
    assert_eq!(
        (c.viewport().offset_x, c.viewport().offset_y),
        (LIMIT, LIMIT)
    );
    c.reset_view();

    for factor in [0., -1., f64::INFINITY] {
        let before = c.viewport();
        assert!(matches!(
            c.zoom_at(12., 17., factor),
            Err(ControllerError::InvalidInput)
        ));
        assert_eq!(c.viewport(), before);
    }
    // At 2x from the default view the offsets are the negated cursor coordinates.
    for (x, y) in [(LIMIT + 1., 0.), (0., -LIMIT - 1.)] {
        let before = c.viewport();
        assert!(matches!(
            c.zoom_at(x, y, 2.),
            Err(ControllerError::InvalidInput)
        ));
        assert_eq!(c.viewport(), before);
    }
    c.zoom_at(-LIMIT, LIMIT, 2.).unwrap();
    assert_eq!(
        (c.viewport().offset_x, c.viewport().offset_y),
        (LIMIT, -LIMIT)
    );

    c.pan(-2. * LIMIT, 2. * LIMIT).unwrap();
    let before = c.viewport();
    assert_eq!((before.offset_x, before.offset_y), (-LIMIT, LIMIT));
    for (dx, dy) in [(-1., -1.), (1., 1.), (1., f64::NAN)] {
        assert!(matches!(c.pan(dx, dy), Err(ControllerError::InvalidInput)));
        assert_eq!(c.viewport(), before);
    }

    // Centering the top-left corner halves each workspace dimension.
    let anchor = ScrollAnchor::TopLeftToCenter;
    c.scroll_to(anchor, 2. * LIMIT, 2. * LIMIT).unwrap();
    let before = c.viewport();
    assert_eq!((before.offset_x, before.offset_y), (LIMIT, LIMIT));
    for (w, h) in [(2. * LIMIT + 2., 80.), (100., 2. * LIMIT + 2.)] {
        assert!(matches!(
            c.scroll_to(anchor, w, h),
            Err(ControllerError::InvalidInput)
        ));
        assert_eq!(c.viewport(), before);
    }
}
