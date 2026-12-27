//! CPU rendering baseline for ADR 0013.
//! Run with `cargo run -p hoshi-controller --example render_profile --release --locked`.
//! The optional argument sets the number of repetitions per workload. Append --zoom-only
//! to measure just the cached viewport at four fixed zooms, --live-only for live edits,
//! or --cold-only to clear the cache before each viewport sample.

use hoshi_controller::{Color, Controller, PreviewImage, ShapeMode, Tool};
use std::{hint::black_box, time::Instant};

const SMALL: u32 = 1024;
const LARGE: u32 = 2048;
const VIEW_WIDTH: u32 = 1600;
const VIEW_HEIGHT: u32 = 1000;
const STROKE_MOVES: u32 = 200;

fn populated_document(size: u32, layers: u8) -> Controller {
    let mut controller = Controller::new(size, size).unwrap();
    let scale = f64::from(size) / f64::from(LARGE);
    controller.set_shape_mode(ShapeMode::Fill).unwrap();
    for layer in 0..layers {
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
            controller
                .pointer_down((x0 + offset) * scale, (y0 + offset) * scale)
                .unwrap();
            controller
                .pointer_move((x1 + offset) * scale, (y1 + offset) * scale)
                .unwrap();
            controller.pointer_up().unwrap();
            assert!(controller.commit().unwrap());
        }

        controller.set_tool(Tool::Brush).unwrap();
        controller.set_brush_width(56.0 * scale).unwrap();
        for y in [330.0, 920.0] {
            controller
                .pointer_down((110.0 + offset) * scale, (y + offset) * scale)
                .unwrap();
            controller
                .pointer_move((830.0 + offset) * scale, (y + offset + 140.0) * scale)
                .unwrap();
            controller.pointer_up().unwrap();
        }
    }
    controller
}

fn render_viewport(controller: &mut Controller) {
    black_box(controller.render_viewport_into::<PreviewImage>(VIEW_WIDTH, VIEW_HEIGHT, 1.0));
}

fn brush_moves(controller: &mut Controller, mut after_move: impl FnMut(&mut Controller)) {
    for step in 1..=STROKE_MOVES {
        let x = 210.0 + 5.0 * f64::from(step);
        let y = 280.0 + 3.0 * f64::from(step.min(STROKE_MOVES - step));
        controller.pointer_move(x, y).unwrap();
        after_move(controller);
    }
}

fn measure(
    name: &str,
    samples: usize,
    controller: &mut Controller,
    mut setup: impl FnMut(&mut Controller),
    mut workload: impl FnMut(&mut Controller),
    mut teardown: impl FnMut(&mut Controller),
) {
    let mut timings = Vec::with_capacity(samples);
    for _ in 0..samples {
        setup(controller);
        let start = Instant::now();
        workload(controller);
        timings.push(start.elapsed().as_secs_f64() * 1_000.0);
        teardown(controller);
    }

    timings.sort_by(f64::total_cmp);
    let percentile = |percent: usize| timings[(samples * percent).div_ceil(100) - 1];
    println!(
        "{name:28} {samples:7} {:10.3} {:10.3} {:10.3}",
        percentile(50),
        percentile(95),
        timings[samples - 1],
    );
}

fn measure_viewport(
    samples: usize,
    controller: &mut Controller,
    render: fn(&mut Controller),
    prefix: &str,
) {
    measure(
        &format!("{prefix}viewport_2048x8"),
        samples,
        controller,
        |_| {},
        render,
        |_| {},
    );
    measure(
        &format!("{prefix}pan_step_2048x8"),
        samples,
        controller,
        |_| {},
        |controller| {
            controller.pan(-32.0, 0.0).unwrap();
            render(controller);
        },
        Controller::reset_view,
    );

    controller
        .fit_viewport(f64::from(VIEW_WIDTH), f64::from(VIEW_HEIGHT))
        .unwrap();
    measure(
        &format!("{prefix}zoomed_out_2048x8"),
        samples,
        controller,
        |_| {},
        render,
        |_| {},
    );
    controller.reset_view();
}

fn measure_editing(
    samples: usize,
    controller: &mut Controller,
    render: fn(&mut Controller),
    prefix: &str,
) {
    controller.set_brush_width(24.0).unwrap();
    controller
        .set_primary_color(Color::rgba(35, 40, 240, 255))
        .unwrap();
    let start_stroke = |controller: &mut Controller| controller.pointer_down(210.0, 280.0).unwrap();
    let undo = |controller: &mut Controller| assert!(controller.undo().unwrap());

    measure(
        &format!("{prefix}stroke_200_2048x8"),
        samples,
        controller,
        start_stroke,
        |controller| brush_moves(controller, render),
        |controller| {
            controller.pointer_up().unwrap();
            undo(controller);
        },
    );
    measure(
        &format!("{prefix}undo_2048x8"),
        samples,
        controller,
        |controller| {
            start_stroke(controller);
            brush_moves(controller, |_| {});
            controller.pointer_up().unwrap();
        },
        |controller| {
            undo(controller);
            render(controller);
        },
        |_| {},
    );
}

fn measure_live(samples: usize, layers: u8, render: fn(&mut Controller)) {
    let mut c = populated_document(LARGE, layers);
    c.set_brush_width(24.).unwrap();
    render(&mut c);
    let name = |edit: &str| format!("{edit}_2048x{layers}");
    measure(
        &name("brush_200"),
        samples,
        &mut c,
        |c| c.pointer_down(210., 280.).unwrap(),
        |c| brush_moves(c, render),
        |c| c.cancel_pointer().unwrap(),
    );

    c.set_tool(Tool::Rectangle).unwrap();
    c.pointer_down(100., 100.).unwrap();
    let mut step = 0;
    measure(
        &name("rectangle_move"),
        samples,
        &mut c,
        |_| {},
        |c| {
            step = (step + 1) % 80;
            c.pointer_move(1100. + f64::from(step), 800.).unwrap();
            render(c);
        },
        |_| {},
    );
    c.pointer_up().unwrap();
    render(&mut c);
    measure(
        &name("rectangle_idle"),
        samples,
        &mut c,
        |_| {},
        render,
        |_| {},
    );
    c.cancel();

    c.select_all().unwrap();
    c.set_tool(Tool::MovePixels).unwrap();
    c.pointer_down(400., 400.).unwrap();
    measure(
        &name("move_pixels"),
        samples,
        &mut c,
        |_| {},
        |c| {
            step = (step + 1) % 80;
            c.pointer_move(420. + f64::from(step), 410.).unwrap();
            render(c);
        },
        |_| {},
    );
    c.cancel_pointer().unwrap();
}

fn main() {
    let samples = std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with("--"))
        .map(|value| value.parse::<usize>().unwrap())
        .unwrap_or(30);
    assert!((1..=10_000).contains(&samples), "use 1..=10000 samples");
    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };
    println!(
        "cpu rendering benchmark ({profile}), {SMALL}x{SMALL} x 2 layers and {LARGE}x{LARGE} x 8 layers"
    );
    println!(
        "cpu compositing and controller operations only (excludes window, input and display latency)"
    );
    println!(
        "{:28} {:>7} {:>10} {:>10} {:>10}",
        "name", "samples", "p50_ms", "p95_ms", "max_ms"
    );

    let cached = |c: &mut Controller| {
        black_box(c.cached_viewport_into::<PreviewImage>(VIEW_WIDTH, VIEW_HEIGHT, 1.));
    };
    if std::env::args().any(|arg| arg == "--cold-only") {
        let mut large = populated_document(LARGE, 8);
        measure(
            "cold_viewport_2048x8",
            samples,
            &mut large,
            Controller::release_caches,
            cached,
            |_| {},
        );
        return;
    }
    if std::env::args().any(|arg| arg == "--zoom-only") {
        let mut large = populated_document(LARGE, 8);
        for divisor in [1, 2, 4, 16] {
            large.reset_view();
            large.zoom_at(0., 0., 1. / f64::from(divisor)).unwrap();
            cached(&mut large);
            measure(
                &format!("cached_zoom_1/{divisor}_2048x8"),
                samples,
                &mut large,
                |_| {},
                cached,
                |_| {},
            );
        }
        return;
    }

    for layers in [1, 8] {
        measure_live(samples, layers, cached);
    }
    if std::env::args().any(|arg| arg == "--live-only") {
        return;
    }

    let mut small = populated_document(SMALL, 2);
    measure(
        "full_refresh_1mp",
        samples,
        &mut small,
        |_| {},
        |controller| {
            black_box(controller.thumbnail_into::<PreviewImage>(SMALL, SMALL));
        },
        |_| {},
    );
    measure(
        "cached_full_refresh_1mp",
        samples,
        &mut small,
        |_| {},
        |c| {
            black_box(c.cached_document_into::<PreviewImage>());
        },
        |_| {},
    );
    drop(small);

    let mut large = populated_document(LARGE, 8);
    measure_viewport(samples, &mut large, render_viewport, "");
    measure_editing(samples, &mut large, render_viewport, "");
    measure_viewport(samples, &mut large, cached, "cached_");
    measure_editing(samples, &mut large, cached, "cached_");
}
