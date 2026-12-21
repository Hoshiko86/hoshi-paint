//! Release acceptance scenario in docs/V0_0_0.md.

use crate::support::layered;
use hoshi_controller::{Controller, ShapeMode, Tool};
use hoshi_core::{Color, Layer, ShapeKind};
use hoshi_desktop::{
    AppWindow, SharedController, create_app, refresh_workspace, workspace::Workspace,
};
use std::fs;

const INK: Color = Color::rgba(32, 80, 190, 255);

fn canvas(w: &mut Workspace) {
    w.new_image(96, 80, 96., Color::TRANSPARENT).unwrap();
    w.set_primary_color(INK).unwrap();
    w.set_antialiasing(false).unwrap();
    w.set_brush_width(3.).unwrap();
}

fn drag(c: &mut Controller, from: (f64, f64), to: (f64, f64)) {
    c.pointer_down(from.0, from.1).unwrap();
    c.pointer_move(to.0, to.1).unwrap();
    c.pointer_up().unwrap();
}

fn paint(w: &mut Workspace) {
    canvas(w);
    let layers = w.document().layers();
    assert_eq!(layers.len(), 1, "step 1: one initial layer");
    assert!(
        layers[0].pixels().iter().all(|p| *p == Color::TRANSPARENT),
        "step 1: transparent canvas"
    );
    w.set_tool(Tool::Brush).unwrap();
    drag(w, (4.5, 6.5), (48.5, 6.5));
    for x in [8, 40] {
        assert_eq!(
            w.document().layers()[0].pixels().get(x, 6),
            INK,
            "step 1: brush at ({x}, 6)"
        );
    }
}

fn shapes(c: &mut Controller) {
    c.add_layer("Shapes").unwrap();
    c.set_tool(Tool::Rectangle).unwrap();
    c.set_shape_kind(ShapeKind::Ellipse).unwrap();
    c.set_shape_mode(ShapeMode::Fill).unwrap();
    drag(c, (8., 12.), (40., 36.));
    assert!(c.commit().unwrap(), "step 2: commit ellipse");

    c.set_shape_kind(ShapeKind::Rectangle).unwrap();
    c.set_shape_mode(ShapeMode::Outline).unwrap();
    drag(c, (52., 12.), (84., 36.));
    assert!(c.commit().unwrap(), "step 2: commit rectangle");
    let layers = c.document().layers();
    assert_eq!(layers.len(), 2, "step 2: shapes layer added");
    let pixels = layers[1].pixels();
    assert_eq!(pixels.get(24, 24), INK, "step 2: filled center");
    assert_eq!(
        pixels.get(9, 13),
        Color::TRANSPARENT,
        "step 2: outside ellipse"
    );
    assert_eq!(pixels.get(52, 24), INK, "step 2: rectangle edge");
    assert_eq!(
        pixels.get(68, 24),
        Color::TRANSPARENT,
        "step 2: empty interior"
    );
}

fn transform_and_cancel(c: &mut Controller) {
    c.set_tool(Tool::Rectangle).unwrap();
    c.set_shape_kind(ShapeKind::Rectangle).unwrap();
    c.set_shape_mode(ShapeMode::Fill).unwrap();
    let before = c.document().undo_len();
    drag(c, (8., 44.), (20., 56.));
    c.nudge_shape(20, 8).unwrap();
    let moved = c.document().active_shape().expect("step 3: moved preview");
    assert_eq!((moved.x, moved.y), (28, 52), "step 3: move");
    c.set_shape_bounds(moved.x, moved.y, 32, 12).unwrap();
    c.set_shape_rotation(90).unwrap();
    let shape = c
        .document()
        .active_shape()
        .expect("step 3: rotated preview");
    assert_eq!(
        (shape.width, shape.height, shape.rotation_degrees),
        (32, 12, 90),
        "step 3: resize and rotate"
    );
    assert_eq!(c.document().undo_len(), before, "step 3: preview only");
    assert!(c.commit().unwrap(), "step 3: commit transformed shape");
    assert_eq!(
        c.document().undo_len(),
        before + 1,
        "step 3: one history entry"
    );
    let committed = c.document().layers().to_vec();
    let pixels = committed.last().unwrap().pixels();
    assert_eq!(pixels.get(44, 70), INK, "step 3: rotated long axis");
    assert_eq!(
        pixels.get(30, 58),
        Color::TRANSPARENT,
        "step 3: outside rotated shape"
    );

    drag(c, (68., 46.), (88., 72.));
    assert!(
        c.document().active_shape().is_some(),
        "step 3: second preview"
    );
    c.cancel();
    assert!(
        c.document().active_shape().is_none(),
        "step 3: preview canceled"
    );
    assert_eq!(
        c.document().undo_len(),
        before + 1,
        "step 3: cancel adds no entry"
    );
    assert_eq!(
        c.document().layers(),
        committed,
        "step 3: cancel leaves pixels intact"
    );
}

fn check_edit(c: &mut Controller, edit: impl FnOnce(&mut Controller), label: &str) {
    let before = c.document().layers().to_vec();
    edit(c);
    let after = c.document().layers().to_vec();
    assert!(c.undo().unwrap(), "step 4: undo {label}");
    assert_eq!(
        c.document().layers(),
        before,
        "step 4: restore before {label}"
    );
    assert!(c.redo().unwrap(), "step 4: redo {label}");
    assert_eq!(
        c.document().layers(),
        after,
        "step 4: restore after {label}"
    );
}

fn edit_layers(c: &mut Controller) {
    check_edit(c, |c| c.move_layer(1, 0).unwrap(), "reorder");
    assert_eq!(c.document().layers()[0].name(), "Shapes", "step 4: order");
    check_edit(
        c,
        |c| c.set_layer_properties(0, true, 128).unwrap(),
        "opacity",
    );
    assert_eq!(c.document().layers()[0].opacity(), 128, "step 4: opacity");
    check_edit(c, |c| c.set_layer_visible(1, false).unwrap(), "hide");
    assert!(
        !c.document().layers()[1].visible(),
        "step 4: hidden brush layer"
    );
    c.select_layer(0).unwrap();
    check_edit(c, |c| c.rename_layer("Geometry").unwrap(), "rename");
    assert_eq!(
        c.document().layers()[0].name(),
        "Geometry",
        "step 4: renamed"
    );
}

// Layer equality includes names, visibility, opacity and all stored pixels.
#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    size: (u32, u32),
    layers: Vec<Layer>,
}

fn snapshot(w: &Workspace) -> Snapshot {
    let d = w.document();
    Snapshot {
        size: (d.width(), d.height()),
        layers: d.layers().to_vec(),
    }
}

fn round_trip(w: &mut Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.hoshi");
    let expected = snapshot(w);
    let id = w.active_id().unwrap();
    w.save_to(&path, 95, false).expect("step 5: save project");
    w.close_discard(id).expect("step 5: close saved tab");
    assert!(!w.tabs().iter().any(|t| t.id == id), "step 5: tab closed");
    w.open_path(&path).expect("step 5: reopen project");
    assert_eq!(
        snapshot(w),
        expected,
        "step 5: dimensions and ordered layers"
    );
}

fn export_png(w: &mut Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.png");
    let d = w.document();
    let size = (d.width(), d.height());
    let expected = d.composite(false);
    w.save_to(&path, 95, true).expect("step 6: export PNG");
    let png =
        image::load_from_memory_with_format(&fs::read(path).unwrap(), image::ImageFormat::Png)
            .expect("step 6: decode PNG")
            .into_rgba8();
    assert_eq!(png.dimensions(), size, "step 6: PNG dimensions");
    assert_eq!(png.pixels().len(), expected.len(), "step 6: pixel count");
    for ((x, y, pixel), color) in png.enumerate_pixels().zip(expected) {
        assert_eq!(
            pixel.0,
            [color.r, color.g, color.b, color.a],
            "step 6: PNG at ({x}, {y})"
        );
    }
}

fn headless() -> (AppWindow, SharedController) {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    create_app().unwrap()
}

fn failed_close(ui: &AppWindow, state: &SharedController) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("protected.hoshi");
    let (id, expected, history) = {
        let mut w = state.borrow_mut();
        w.save_to(&path, 95, false).expect("step 7: save original");
        w.rename_layer("Unsaved").unwrap();
        (
            w.active_id().unwrap(),
            snapshot(&w),
            w.document().undo_len(),
        )
    };
    let original = fs::read(&path).unwrap();
    let permissions = fs::metadata(&path).unwrap().permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();

    refresh_workspace(ui, state);
    ui.invoke_close_document(id as i32);
    assert!(ui.get_file_prompt_visible(), "step 7: confirm dirty close");
    assert_eq!(
        ui.get_file_prompt_name(),
        "protected.hoshi",
        "step 7: prompt identifies dirty tab"
    );
    ui.invoke_file_prompt_response(0); // Save
    fs::set_permissions(&path, permissions).unwrap();
    assert!(
        !ui.get_file_error().is_empty(),
        "step 7: report failed save"
    );
    assert_eq!(
        fs::read(path).unwrap(),
        original,
        "step 7: unchanged destination"
    );
    let w = state.borrow();
    assert_eq!(w.active_id(), Some(id), "step 7: tab stays open");
    assert!(w.active_tab().unwrap().dirty(), "step 7: still dirty");
    assert_eq!(snapshot(&w), expected, "step 7: document intact");
    assert_eq!(w.document().undo_len(), history, "step 7: history intact");
}

#[test]
fn step_1_transparent_canvas_and_brush() {
    paint(&mut Workspace::default());
}

#[test]
fn step_2_filled_ellipse_and_outlined_rectangle() {
    let mut w = Workspace::default();
    canvas(&mut w);
    shapes(&mut w);
}

#[test]
fn step_3_transform_commit_and_cancel() {
    let mut w = Workspace::default();
    canvas(&mut w);
    transform_and_cancel(&mut w);
}

#[test]
fn step_4_layer_history() {
    let mut w = Workspace::default();
    canvas(&mut w);
    w.add_layer("Shapes").unwrap();
    edit_layers(&mut w);
}

#[test]
fn step_5_project_round_trip() {
    let mut w = Workspace::default();
    w.replace_document(layered());
    round_trip(&mut w);
}

#[test]
fn step_6_png_matches_composite() {
    let mut w = Workspace::default();
    w.replace_document(layered());
    export_png(&mut w);
}

#[test]
fn step_7_dirty_close_and_failed_save() {
    let (ui, state) = headless();
    state.borrow_mut().replace_document(layered());
    failed_close(&ui, &state);
}

#[test]
fn release_acceptance_scenario() {
    let (ui, state) = headless();
    {
        let mut w = state.borrow_mut();
        paint(&mut w);
        shapes(&mut w);
        transform_and_cancel(&mut w);
        edit_layers(&mut w);
        round_trip(&mut w);
        export_png(&mut w);
    }
    failed_close(&ui, &state);
}
