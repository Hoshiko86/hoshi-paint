//! Work per frame at zoom 1 on the render_profile workload.
use hoshi_controller::{Color, Controller, PreviewImage, ShapeMode, Tool};
use hoshi_core::{SelectionArea, SelectionMode};

// (committed tiles, live tiles). A PR may only lower these limits or raise
// them with the owner's approval. No action at zoom 1 should build mips.
type Budget = (u64, u64);
const IDLE: Budget = (0, 0);
const IDLE_RECTANGLE: Budget = (0, 0);
const BRUSH: Budget = (0, 2);
const RECTANGLE: Budget = (0, 8);
const LINE_CURVE: Budget = (0, 8);
const MOVE: Budget = (0, 20);
const FINISH_MOVE: Budget = (20, 0);
const UNDO_MOVE: Budget = (20, 0);
const PAN: Budget = (8, 0);
const WAND: Budget = (0, 0);
const COLOR: Budget = (0, 0);
const OPACITY: Budget = (104, 0);

fn populated_document() -> Controller {
    let mut controller = Controller::new(2048, 2048).unwrap();
    controller.set_shape_mode(ShapeMode::Fill).unwrap();
    for layer in 0..8 {
        if layer > 0 {
            controller.add_layer(&format!("layer {layer}")).unwrap();
        }
        let color = Color::rgba(40 + 25 * layer, 180 - 15 * layer, 160, 160);
        controller.set_primary_color(color).unwrap();
        controller.set_secondary_color(color).unwrap();
        controller.set_tool(Tool::Rectangle).unwrap();
        let offset = f64::from(layer) * 42.0;
        for (x0, y0, x1, y1) in [
            (64.0, 96.0, 1000.0, 760.0),
            (620.0, 430.0, 1560.0, 1180.0),
            (260.0, 1060.0, 1380.0, 1660.0),
        ] {
            controller.pointer_down(x0 + offset, y0 + offset).unwrap();
            controller.pointer_move(x1 + offset, y1 + offset).unwrap();
            controller.pointer_up().unwrap();
            assert!(controller.commit().unwrap());
        }

        controller.set_tool(Tool::Brush).unwrap();
        controller.set_brush_width(56.0).unwrap();
        for y in [330.0, 920.0] {
            controller.pointer_down(110.0 + offset, y + offset).unwrap();
            controller
                .pointer_move(830.0 + offset, y + offset + 140.0)
                .unwrap();
            controller.pointer_up().unwrap();
        }
    }
    controller
}

fn check(mut c: Controller, budget: Budget, action: impl FnOnce(&mut Controller)) {
    c.cached_viewport_into::<PreviewImage>(1600, 1000, 1.);
    c.reset_render_stats();
    action(&mut c);
    c.cached_viewport_into::<PreviewImage>(1600, 1000, 1.);
    let stats = c.render_stats();
    assert!(
        stats.committed_tiles <= budget.0 && stats.live_tiles <= budget.1,
        "{stats:?} exceeded {budget:?}"
    );
    assert_eq!(stats.mip_builds, 0);
}

#[test]
fn idle_frame() {
    check(populated_document(), IDLE, |_| {});
}

fn drag(tool: Tool) -> Controller {
    let mut c = populated_document();
    c.set_primary_color(Color::rgba(35, 40, 240, 255)).unwrap();
    c.set_brush_width(24.).unwrap();
    c.set_tool(tool).unwrap();
    c.pointer_down(250., 280.).unwrap();
    c
}

#[test]
fn idle_active_rectangle() {
    let mut c = drag(Tool::Rectangle);
    c.pointer_move(560., 460.).unwrap();
    check(c, IDLE_RECTANGLE, |_| {});
}

#[test]
fn brush_move_24_px() {
    check(drag(Tool::Brush), BRUSH, |c| {
        c.pointer_move(274., 280.).unwrap()
    });
}

#[test]
fn rectangle_drag() {
    check(drag(Tool::Rectangle), RECTANGLE, |c| {
        c.pointer_move(560., 460.).unwrap()
    });
}

#[test]
fn line_curve_drag() {
    check(drag(Tool::LineCurve), LINE_CURVE, |c| {
        c.pointer_move(560., 460.).unwrap()
    });
}

// Moving a 4 × 4 tile selection one column right covers 5 × 4 tiles in total.
fn start_move() -> Controller {
    let mut c = populated_document();
    c.select(
        SelectionArea::Rectangle {
            x: 400.,
            y: 400.,
            width: 400.,
            height: 400.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    c.set_tool(Tool::MovePixels).unwrap();
    c.pointer_down(550., 550.).unwrap();
    c
}

fn move_step(c: &mut Controller) {
    c.pointer_move(678., 550.).unwrap();
}

#[test]
fn move_selected_pixels() {
    check(start_move(), MOVE, move_step);
}

#[test]
fn finish_move() {
    let mut c = start_move();
    move_step(&mut c);
    check(c, FINISH_MOVE, |c| {
        c.pointer_up().unwrap();
        assert_eq!(c.document().floating_bounds(), Some((528, 400, 400, 400)));
    });
}

#[test]
fn undo_move() {
    let mut c = start_move();
    move_step(&mut c);
    c.pointer_up().unwrap();
    check(c, UNDO_MOVE, |c| assert!(c.undo().unwrap()));
}

#[test]
fn pan_32_px() {
    let mut c = populated_document();
    // Align the right edge to a tile boundary so the pan reveals a new column.
    c.pan(-64., 0.).unwrap();
    check(c, PAN, |c| c.pan(-32., 0.).unwrap());
}

#[test]
fn magic_wand_click() {
    let mut c = populated_document();
    c.set_tool(Tool::MagicWand).unwrap();
    check(c, WAND, |c| {
        c.pointer_down(550., 550.).unwrap();
        c.pointer_up().unwrap();
    });
}

#[test]
fn color_change() {
    check(populated_document(), COLOR, |c| {
        c.set_primary_color(Color::rgba(35, 40, 240, 255)).unwrap()
    });
}

#[test]
fn layer_opacity_change() {
    check(populated_document(), OPACITY, |c| {
        c.set_layer_properties(7, true, 128).unwrap()
    });
}
