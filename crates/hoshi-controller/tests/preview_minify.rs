use hoshi_controller::{Color, Controller, PreviewImage, Tool};
use hoshi_core::Document;

const BLACK: Color = Color::rgba(0, 0, 0, 255);
const WHITE: Color = Color::rgba(255, 255, 255, 255);

fn columns(width: u32, height: u32, pixel: impl Fn(u32) -> Color) -> Controller {
    let pixels = (0..width * height).map(|i| pixel(i % width)).collect();
    let mut c = Controller::new(width, height).unwrap();
    c.replace_document(Document::from_rgba(width, height, 96., pixels).unwrap());
    c
}

fn stripes() -> Controller {
    columns(512, 512, |x| if x % 2 == 0 { BLACK } else { WHITE })
}

#[test]
fn stripes_average_in_linear_light() {
    let mut c = stripes();
    for size in [256, 128] {
        c.reset_view();
        c.zoom_at(0., 0., f64::from(size) / 512.).unwrap();
        let image = c.cached_viewport_into::<PreviewImage>(size, size, 1.);
        for &[r, g, b, a] in image.rgba.as_chunks::<4>().0 {
            assert!(r.abs_diff(188) <= 1);
            assert_eq!((g, b, a), (r, r, 255));
        }
    }
}

#[test]
fn thin_line_survives_mips_and_direct_grid() {
    // Column 2 is a subpixel center at 1/16. Point sampling hits 4 or 8.
    let mut c = columns(512, 512, |x| if x == 2 { BLACK } else { WHITE });
    for size in [64, 32] {
        c.reset_view();
        c.zoom_at(0., 0., f64::from(size) / 512.).unwrap();
        let image = c.cached_viewport_into::<PreviewImage>(size, size, 1.);
        for row in image.rgba.as_chunks::<4>().0.chunks(size as usize) {
            assert!(row.iter().any(|p| p[0] < 250 && p[3] == 255));
        }
    }
}

#[test]
fn live_brush_matches_committed_quarter_view() {
    let mut c = Controller::new(256, 256).unwrap();
    c.set_tool(Tool::Brush).unwrap();
    c.set_brush_width(17.).unwrap();
    c.set_primary_color(Color::rgba(30, 90, 160, 230)).unwrap();
    c.zoom_at(0., 0., 0.25).unwrap();
    let render = |c: &Controller| c.cached_viewport_into::<PreviewImage>(64, 64, 1.).rgba;
    let blank = render(&c);
    c.pointer_down(8., 10.).unwrap();
    c.pointer_move(50., 42.).unwrap();
    let live = render(&c);
    assert!(live != blank);
    c.pointer_up().unwrap();
    for (a, b) in live.into_iter().zip(render(&c)) {
        assert!(a.abs_diff(b) <= 2, "{a} vs {b}");
    }
}

#[test]
fn bilinear_crosses_tiles_and_clamps_the_odd_edge() {
    for zoom in [0.75, 0.5, 0.25] {
        let mut c = columns(129, 7, |x| if x < 128 { BLACK } else { WHITE });
        c.zoom_at(0., 0., zoom).unwrap();
        c.pan(0.5, 0.).unwrap();
        let edge = (128. * zoom) as usize;
        let image = c.render_viewport(100, 1, 1.);
        assert_eq!(image.rgba.as_chunks::<4>().0[edge], [188, 188, 188, 255]);
        c.pan(-0.5, 0.).unwrap();
        let image = c.render_viewport(100, 1, 1.);
        assert_eq!(image.rgba.as_chunks::<4>().0[edge], [255; 4]);
    }
}

#[test]
fn transparency_is_premultiplied_before_screen_checker() {
    let mut c = columns(32, 16, |x| {
        if x % 2 == 0 {
            Color::TRANSPARENT
        } else {
            Color::rgba(255, 0, 0, 255)
        }
    });
    c.zoom_at(0., 0., 0.25).unwrap();
    let image = c.render_viewport(8, 4, 2.);
    for row in image.rgba.chunks(16 * 4) {
        assert_eq!(&row[..32], &[240, 112, 112, 255].repeat(8));
        assert_eq!(&row[32..], &[224, 96, 96, 255].repeat(8));
    }
}

#[test]
fn tiny_budget_uses_point_sampling() {
    // Isolate the process-wide budget from concurrent tests.
    if std::env::var_os("HOSHI_MINIFY_CHILD").is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "preview_minify::tiny_budget_uses_point_sampling"])
                .env("HOSHI_MINIFY_CHILD", "1")
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let mut c = stripes();
    c.zoom_at(0., 0., 0.5).unwrap();
    let initial = hoshi_core::memory_usage();
    // Enough for the base tile alone.
    hoshi_core::configure_memory_budget(initial + 128 * 128 * 4).unwrap();
    let image = c.cached_viewport_into::<PreviewImage>(64, 64, 1.);
    assert!(image.rgba.iter().all(|&b| b == 255));
    assert_eq!(hoshi_core::memory_usage(), initial + 128 * 128 * 4);
}
