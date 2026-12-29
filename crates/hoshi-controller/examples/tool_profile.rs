//! Release timings for the owner's most used tools (nightly speed trend).
//! Run with `cargo run -p hoshi-controller --example tool_profile --release --locked`.
//! Append `--json` for the machine-readable result that `scripts/health.py speed`
//! stores. Each step is one controller call plus one cached 1600×1000 render,
//! on a 2048×2048 image with 8 layers. Numbers are advisory: shared CI runners
//! vary by 20–30% between runs.

use hoshi_controller::{Color, Controller, PreviewImage, ShapeMode, Tool};
use hoshi_core::{SelectionArea, SelectionMode};
use std::{hint::black_box, time::Instant};

const SIZE: u32 = 2048;
const LAYERS: u8 = 8;
const VIEW_WIDTH: u32 = 1600;
const VIEW_HEIGHT: u32 = 1000;
/// Press point for Move Selected Pixels: inside the 400×400 selection but off
/// its centre, which is the pivot handle and would not move pixels.
const MOVE_PRESS: (f64, f64) = (430., 410.);

/// Workload names, in output order. `scripts/health.py` labels them.
const WORKLOADS: [&str; 13] = [
    "move_pixels_400",
    "move_pixels_all",
    "move_release_frame",
    "move_finish_frame",
    "undo_frame",
    "wand_click",
    "line_drag",
    "rect_drag",
    "idle_active_shape",
    "color_change_active_shape",
    "layer_opacity",
    "pan_step",
    "brush_move",
];

/// The same document as `render_profile`: three translucent rectangles and two
/// brush strokes on each layer.
fn populated_document() -> Controller {
    let mut controller = Controller::new(SIZE, SIZE).unwrap();
    controller.set_shape_mode(ShapeMode::Fill).unwrap();
    for layer in 0..LAYERS {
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
    render(&mut controller);
    controller
}

fn render(controller: &mut Controller) {
    black_box(controller.cached_viewport_into::<PreviewImage>(VIEW_WIDTH, VIEW_HEIGHT, 1.0));
}

fn time(work: impl FnOnce()) -> f64 {
    let start = Instant::now();
    work();
    start.elapsed().as_secs_f64() * 1_000.0
}

#[derive(Default)]
struct Results(Vec<(&'static str, Vec<f64>)>);

impl Results {
    fn add(&mut self, name: &'static str, sample: f64) {
        match self.0.iter_mut().find(|(existing, _)| *existing == name) {
            Some((_, samples)) => samples.push(sample),
            None => self.0.push((name, vec![sample])),
        }
    }

    fn percentiles(&self, name: &str) -> Option<(f64, f64, usize)> {
        let (_, samples) = self.0.iter().find(|(existing, _)| *existing == name)?;
        let mut sorted = samples.clone();
        sorted.sort_by(f64::total_cmp);
        let rank = |percent: usize| sorted[(sorted.len() * percent).div_ceil(100) - 1];
        Some((rank(50), rank(95), sorted.len()))
    }
}

fn select_rect(controller: &mut Controller) {
    controller
        .select(
            SelectionArea::Rectangle {
                x: 300.,
                y: 300.,
                width: 400.,
                height: 400.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
}

/// One Move Selected Pixels drag: per-step times, then (when `record_finish`)
/// the frames after releasing the drag (pixels stay floating, one MovePixels
/// history entry), after Finish (rasterizes the placement, `FinishPixels`) and
/// after undoing that Finish. Both entries are undone afterwards, so every
/// repetition starts from the same history position.
fn move_drag(
    controller: &mut Controller,
    results: &mut Results,
    name: &'static str,
    steps: u32,
    record_finish: bool,
) {
    let history = controller.history_position();
    controller.set_tool(Tool::MovePixels).unwrap();
    controller.pointer_down(MOVE_PRESS.0, MOVE_PRESS.1).unwrap();
    for step in 1..=steps {
        let x = MOVE_PRESS.0 + 4. * f64::from(step);
        let y = MOVE_PRESS.1 + 3. * f64::from(step);
        results.add(
            name,
            time(|| {
                controller.pointer_move(x, y).unwrap();
                render(controller);
            }),
        );
    }
    let release = time(|| {
        controller.pointer_up().unwrap();
        render(controller);
    });
    let finish = time(|| {
        assert!(controller.commit().unwrap());
        render(controller);
    });
    assert!(controller.document().floating_bounds().is_none());
    let undo = time(|| {
        assert!(controller.undo().unwrap());
        render(controller);
    });
    while controller.history_position() > history {
        assert!(controller.undo().unwrap());
    }
    render(controller);
    if record_finish {
        results.add("move_release_frame", release);
        results.add("move_finish_frame", finish);
        results.add("undo_frame", undo);
    }
}

/// One drag with a shape-like tool, then commit outside the timed steps.
fn shape_drag(controller: &mut Controller, results: &mut Results, tool: Tool, name: &'static str) {
    controller.set_tool(tool).unwrap();
    controller.pointer_down(200., 200.).unwrap();
    for step in 1..=20_u32 {
        let delta = 15. * f64::from(step);
        results.add(
            name,
            time(|| {
                controller
                    .pointer_move(200. + delta, 200. + 0.6 * delta)
                    .unwrap();
                render(controller);
            }),
        );
    }
    controller.pointer_up().unwrap();
}

fn run() -> Results {
    let mut results = Results::default();
    let mut controller = populated_document();

    select_rect(&mut controller);
    for _ in 0..3 {
        move_drag(&mut controller, &mut results, "move_pixels_400", 15, true);
    }
    controller.select_all().unwrap();
    move_drag(&mut controller, &mut results, "move_pixels_all", 8, false);
    controller.deselect_all().unwrap();
    render(&mut controller);

    controller.set_tool(Tool::MagicWand).unwrap();
    for _ in 0..5 {
        results.add(
            "wand_click",
            time(|| {
                controller.pointer_down(700., 600.).unwrap();
                controller.pointer_up().unwrap();
                black_box(controller.selection_contours());
                render(&mut controller);
            }),
        );
        controller.deselect_all().unwrap();
        render(&mut controller);
    }

    shape_drag(&mut controller, &mut results, Tool::LineCurve, "line_drag");
    controller.commit().unwrap();
    shape_drag(&mut controller, &mut results, Tool::Rectangle, "rect_drag");
    for step in 0..10_u8 {
        results.add("idle_active_shape", time(|| render(&mut controller)));
        let color = Color::rgba(200, 10 + 20 * step, 10, 255);
        results.add(
            "color_change_active_shape",
            time(|| {
                controller.set_primary_color(color).unwrap();
                render(&mut controller);
            }),
        );
    }
    controller.commit().unwrap();
    render(&mut controller);

    for step in 0..5_u8 {
        results.add(
            "layer_opacity",
            time(|| {
                controller
                    .set_layer_properties(3, true, 100 + step)
                    .unwrap();
                render(&mut controller);
            }),
        );
    }

    for _ in 0..10 {
        results.add(
            "pan_step",
            time(|| {
                controller.pan(-32., 0.).unwrap();
                render(&mut controller);
            }),
        );
    }
    controller.reset_view();
    render(&mut controller);

    controller.set_tool(Tool::Brush).unwrap();
    controller.set_brush_width(24.).unwrap();
    controller.pointer_down(210., 280.).unwrap();
    for step in 1..=50_u32 {
        let x = 210. + 5. * f64::from(step);
        let y = 280. + 3. * f64::from(step.min(50 - step));
        results.add(
            "brush_move",
            time(|| {
                controller.pointer_move(x, y).unwrap();
                render(&mut controller);
            }),
        );
    }
    controller.pointer_up().unwrap();
    results
}

/// Best-effort processor name, so the trend only compares like with like.
fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| {
            info.lines()
                .find(|line| line.starts_with("model name"))
                .and_then(|line| line.split_once(':'))
                .map(|(_, name)| name.trim().to_owned())
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn json_string(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn main() {
    if cfg!(debug_assertions) {
        eprintln!("build tool_profile with --release: debug timings mean nothing");
        std::process::exit(2);
    }
    let json = std::env::args().any(|arg| arg == "--json");
    let results = run();
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    if json {
        let commit = std::env::var("GITHUB_SHA").unwrap_or_default();
        let rows: Vec<String> = WORKLOADS
            .iter()
            .filter_map(|name| {
                let (p50, p95, samples) = results.percentiles(name)?;
                Some(format!(
                    "{}: {{\"p50\": {p50:.3}, \"p95\": {p95:.3}, \"samples\": {samples}}}",
                    json_string(name)
                ))
            })
            .collect();
        println!(
            "{{\"commit\": {}, \"cpus\": {cpus}, \"cpu_model\": {}, \"results\": {{{}}}}}",
            json_string(&commit),
            json_string(&cpu_model()),
            rows.join(", ")
        );
        return;
    }
    println!(
        "tool timings (release), {SIZE}x{SIZE} x {LAYERS} layers, view {VIEW_WIDTH}x{VIEW_HEIGHT}, {cpus} CPUs ({})",
        cpu_model()
    );
    println!(
        "{:28} {:>7} {:>10} {:>10}",
        "name", "samples", "p50_ms", "p95_ms"
    );
    for name in WORKLOADS {
        if let Some((p50, p95, samples)) = results.percentiles(name) {
            println!("{name:28} {samples:7} {p50:10.3} {p95:10.3}");
        }
    }
}
