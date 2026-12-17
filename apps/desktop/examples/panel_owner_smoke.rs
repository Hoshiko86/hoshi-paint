//! Check the ownership link immediately after the production show callback.
use hoshi_desktop::{AppWindow, HistoryWindow, PanelPlacement, create_app_with_panels};
use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, LogicalSize};
use std::time::{Duration, Instant};

#[cfg(any(target_os = "windows", target_os = "macos"))]
use hoshi_desktop::{DesktopTheme, FloatRect};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use slint::{
    PhysicalPosition,
    winit_030::{WinitWindowAccessor, winit::dpi},
};
use std::rc::Rc;

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    if let Some(root) = std::env::args_os().nth(2) {
        let expected = std::env::args().nth(3).unwrap();
        return check_restored_layout(root.into(), serde_json::from_str(&expected)?);
    }
    let (ui, _state, _colors, history) = create_app_with_panels()?;
    let owned = cfg!(any(target_os = "windows", target_os = "macos"));
    ui.set_in_window_panels(!owned);
    if !owned {
        ui.window().set_size(LogicalSize::new(1120., 1000.));
    }
    assert!(!ui.native_panel_status(history.window()).0);
    ui.show()?;
    let main = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(50), move || {
        let ui = main.upgrade().unwrap();
        ui.window().take_snapshot().expect("settle native layout");
        ui.invoke_layout_panels();
    });
    check_startup(
        ui,
        history,
        owned,
        Duration::from_millis(200),
        Instant::now() + Duration::from_secs(3),
    );
    slint::run_event_loop_until_quit()?;
    Ok(())
}

fn check_startup(
    ui: AppWindow,
    history: Rc<HistoryWindow>,
    owned: bool,
    delay: Duration,
    _deadline: Instant,
) {
    slint::Timer::single_shot(delay, move || {
        let main = ui.window();
        let panel = history.window();
        if owned {
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            if !startup_corner_ready(&ui, panel, _deadline) {
                return check_startup(ui, history, owned, Duration::from_millis(50), _deadline);
            }
            ui.invoke_set_history_placement(PanelPlacement::Floating);
            assert!(panel.is_visible(), "floating history must be visible");
            assert!(
                main.window_handle().window_handle().is_ok()
                    && panel.window_handle().window_handle().is_ok(),
                "native handles must be available immediately after showing history"
            );
            let (attached, frame, _) = ui.native_panel_status(panel);
            assert!(attached);
            assert_eq!(frame, Some(false));
            ui.invoke_show_history();
            assert!(ui.native_panel_status(panel).0);
            assert!(panel.is_visible());
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            {
                // Let the owned window and workspace settle before requesting
                // a size that fits the canvas on a short runner display.
                slint::Timer::single_shot(Duration::from_millis(150), move || {
                    history.window().set_size(LogicalSize::new(340., 350.));
                    slint::Timer::single_shot(Duration::from_millis(150), move || {
                        check_owned_snap(ui, history);
                    });
                });
                return;
            }
        } else {
            ui.invoke_set_history_placement(PanelPlacement::Floating);
            main.take_snapshot().unwrap();
            assert!(ui.get_history_float_visible());
            assert!(ui.get_history_float().width > 0.);
            assert!(!panel.is_visible());
            assert!(!ui.native_panel_status(panel).0);
            capture_floating_panels(&ui).unwrap();
        }
        slint::quit_event_loop().unwrap();
    });
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn outer_rect(window: &slint::Window) -> (FloatRect, f32) {
    window
        .with_winit_window(|native| {
            let position = native.outer_position().unwrap();
            let size = native.outer_size();
            let scale = native.scale_factor() as f32;
            let units = if cfg!(target_os = "macos") {
                1.0 / scale
            } else {
                1.0
            };
            (
                FloatRect {
                    x: position.x as f32 * units,
                    y: position.y as f32 * units,
                    width: size.width as f32 * units,
                    height: size.height as f32 * units,
                },
                scale * units,
            )
        })
        .unwrap()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn startup_corner_ready(ui: &AppWindow, history: &slint::Window, deadline: Instant) -> bool {
    assert!(ui.get_tools_visible());
    assert!(
        ui.get_history_visible(),
        "startup history is closed with workspace {}×{}, canvas {}×{}, and modal state {}",
        ui.get_workspace_width(),
        ui.get_workspace_height(),
        ui.get_canvas_width(),
        ui.get_canvas_height(),
        ui.get_modal_visible(),
    );
    assert!(ui.get_layers_visible());
    assert!(ui.get_colors_visible());
    assert!(!ui.get_colors_expanded());
    let (right, top) = ui
        .window()
        .with_winit_window(|main| {
            let scale = main.scale_factor() as f32;
            let units = if cfg!(target_os = "macos") {
                scale.recip()
            } else {
                1.
            };
            let origin = main.inner_position().unwrap();
            (
                (origin.x as f32
                    + (ui.get_canvas_left() - ui.get_canvas_layout_x() + ui.get_workspace_width())
                        * scale)
                    * units,
                (origin.y as f32 + (ui.get_canvas_top() - ui.get_canvas_layout_y()) * scale)
                    * units,
            )
        })
        .unwrap();
    let (rect, _) = outer_rect(history);
    let ready = (rect.x + rect.width - right).abs() <= 1. && (rect.y - top).abs() <= 1.;
    if !ready && Instant::now() < deadline {
        return false;
    }
    assert!(
        ready,
        "startup history {rect:?} should meet workspace right {right} and top {top}"
    );
    true
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn check_owned_snap(ui: AppWindow, history: Rc<HistoryWindow>) {
    ui.window().take_snapshot().unwrap();
    let (main_right, main_top, workspace_height) = ui
        .window()
        .with_winit_window(|main| {
            let scale = main.scale_factor() as f32;
            let units = if cfg!(target_os = "macos") {
                1.0 / scale
            } else {
                1.0
            };
            let origin = main.inner_position().unwrap();
            (
                (origin.x as f32 + (ui.get_canvas_left() + ui.get_canvas_width()) * scale) * units,
                (origin.y as f32 + ui.get_canvas_top() * scale) * units,
                ui.get_canvas_height() * scale * units,
            )
        })
        .unwrap();
    let (start, panel_scale) = outer_rect(history.window());
    let dx = main_right - start.x - start.width - 5.;
    history.invoke_begin_move();
    history.invoke_move_moved(30., 12.);
    let available_y = (workspace_height - start.height).max(0.);
    let dy = main_top + 25_f32.min(available_y) - start.y;
    history.invoke_move_moved(30. + dx / panel_scale, 12. + dy / panel_scale);
    history.invoke_drag_ended();
    let (snapped, _) = outer_rect(history.window());
    assert!(
        (snapped.x + snapped.width - main_right).abs() <= 1.,
        "history should snap to the right edge: {snapped:?}, expected edge {main_right}"
    );

    let (main_start, _) = outer_rect(ui.window());
    ui.window().with_winit_window(|main| {
        let start = main.outer_position().unwrap();
        let scale = if cfg!(target_os = "macos") {
            main.scale_factor()
        } else {
            1.0
        };
        main.set_outer_position(dpi::PhysicalPosition::new(
            start.x + (80. * scale).round() as i32,
            start.y + (40. * scale).round() as i32,
        ));
    });
    slint::Timer::single_shot(Duration::from_millis(150), move || {
        let (main_end, _) = outer_rect(ui.window());
        let (actual, _) = outer_rect(history.window());
        // The window server may constrain the requested move to the display.
        let dx = main_end.x - main_start.x;
        let dy = main_end.y - main_start.y;
        assert!(dx.abs().max(dy.abs()) > 10., "the owner must move");
        assert!(
            (actual.x - snapped.x - dx).abs() <= 1. && (actual.y - snapped.y - dy).abs() <= 1.,
            "history should follow the owner by ({dx}, {dy}): before {snapped:?}, after {actual:?}"
        );
        check_owned_fade(ui, history);
    });
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn check_owned_fade(ui: AppWindow, history: Rc<HistoryWindow>) {
    // Leave room on the pasteboard for the native panel to move off the image.
    ui.invoke_zoom_at(0., 0., -5.);
    ui.invoke_pan_by(24. - ui.get_offset_x(), 24. - ui.get_offset_y());
    ui.window().take_snapshot().unwrap();
    // Park the cursor above the viewport.
    let origin = ui
        .window()
        .with_winit_window(|main| {
            main.set_cursor_position(dpi::PhysicalPosition::new(4, 4))
                .unwrap();
            main.inner_position().unwrap()
        })
        .unwrap();
    let scale = ui.window().scale_factor();
    let image = ui.get_image_rect();
    let left = ui.get_canvas_left() - ui.get_canvas_layout_x() + image.x;
    let top = ui.get_canvas_top() - ui.get_canvas_layout_y() + image.y;
    let right = origin.x + ((left + image.width) * scale).ceil() as i32;
    let left = origin.x + (left * scale).round() as i32;
    let top = origin.y + (top * scale).round() as i32;
    assert!(right - left > 20 && image.height * scale > 20.0);
    history
        .window()
        .set_position(PhysicalPosition::new(left + 12, top + 12));

    let faded = ui.global::<DesktopTheme>().get_floating_panel_opacity();
    wait_for_alpha(ui, history, faded, 40, move |ui, history| {
        let snapshot = history.window().take_snapshot().unwrap();
        assert!(snapshot.width() > 0 && snapshot.height() > 0);
        assert!(
            snapshot
                .as_slice()
                .iter()
                .any(|pixel| pixel.r != 0 || pixel.g != 0 || pixel.b != 0),
            "the faded panel must still render"
        );
        history
            .window()
            .set_position(PhysicalPosition::new(right + 16, top));
        wait_for_alpha(ui, history, 1.0, 40, move |ui, history| {
            assert!(
                history.window().position().x >= right,
                "the native window must actually be outside the image"
            );
            println!(
                "native owned panel alpha matches the theme over the image and is opaque off it"
            );
            check_owned_persistence(ui, history);
        });
    });
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn workspace_offset(ui: &AppWindow, history: &HistoryWindow) -> (f32, f32) {
    let (panel, _) = outer_rect(history.window());
    ui.window()
        .with_winit_window(|main| {
            let origin = main.inner_position().unwrap();
            let scale = main.scale_factor() as f32;
            let units = if cfg!(target_os = "macos") {
                scale.recip()
            } else {
                1.
            };
            (
                (panel.x - origin.x as f32 * units) / (scale * units)
                    - (ui.get_canvas_left() - ui.get_canvas_layout_x()),
                (panel.y - origin.y as f32 * units) / (scale * units)
                    - (ui.get_canvas_top() - ui.get_canvas_layout_y()),
            )
        })
        .unwrap()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn check_owned_persistence(ui: AppWindow, history: Rc<HistoryWindow>) {
    let root = tempfile::tempdir().unwrap();
    hoshi_desktop::enable_layout_persistence(&ui, Some(root.path().to_path_buf()));
    // Move History inside the workspace through its own chrome before saving.
    let (x, y) = workspace_offset(&ui, &history);
    history.invoke_begin_move();
    history.invoke_move_moved(30., 12.);
    history.invoke_move_moved(30. + 50. - x, 12. + 50. - y);
    history.invoke_drag_ended();
    ui.invoke_close_layers();
    ui.invoke_set_colors_expanded(true);
    slint::Timer::single_shot(Duration::from_millis(150), move || {
        let (x, y) = workspace_offset(&ui, &history);
        let size = ui.window().size();
        ui.invoke_file_action(hoshi_desktop::FileAction::Exit);
        assert!(!ui.window().is_visible());
        assert!(root.path().join("layout.json").is_file());

        // Start with a fresh native window registry, as on an ordinary relaunch.
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("panel_owner_smoke")
            .arg(root.path())
            .arg(serde_json::to_string(&(size.width, size.height, x, y)).unwrap())
            .env("RUST_BACKTRACE", "1")
            .status()
            .unwrap();
        assert!(status.success(), "native layout relaunch failed: {status}");
        slint::quit_event_loop().unwrap();
    });
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn check_restored_layout(
    root: std::path::PathBuf,
    (width, height, x, y): (u32, u32, f32, f32),
) -> Result<(), Box<dyn std::error::Error>> {
    let (restored, _, _, history) = create_app_with_panels()?;
    restored
        .window()
        .set_size(slint::PhysicalSize::new(width, height));
    hoshi_desktop::enable_layout_persistence(&restored, Some(root));
    restored.show()?;
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        restored.window().take_snapshot().unwrap();
        restored.invoke_layout_panels();
        assert!(history.window().is_visible());
        assert!(!restored.get_layers_visible());
        assert!(restored.get_colors_expanded());
        let actual = workspace_offset(&restored, &history);
        assert!(
            (actual.0 - x).abs() <= 1. && (actual.1 - y).abs() <= 1.,
            "restored history {actual:?}, expected ({x}, {y})"
        );
        restored.invoke_file_action(hoshi_desktop::FileAction::Exit);
        assert!(!restored.window().is_visible());
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop_until_quit()?;
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn wait_for_alpha(
    ui: AppWindow,
    history: Rc<HistoryWindow>,
    expected: f32,
    attempts: u8,
    then: impl FnOnce(AppWindow, Rc<HistoryWindow>) + 'static,
) {
    slint::Timer::single_shot(Duration::from_millis(50), move || {
        let actual = ui.native_panel_status(history.window()).2;
        if actual.is_some_and(|alpha| (alpha - expected).abs() <= 0.5 / 255.0) {
            then(ui, history);
        } else {
            assert!(
                attempts > 1,
                "native panel alpha should be {expected}, got {actual:?}; panel at {:?}, main at {:?}, canvas x={}, width={}, scale={}",
                history.window().position(),
                ui.window().position(),
                ui.get_canvas_left(),
                ui.get_canvas_width(),
                ui.window().scale_factor(),
            );
            wait_for_alpha(ui, history, expected, attempts - 1, then);
        }
    });
}

fn capture_floating_panels(ui: &AppWindow) -> Result<(), Box<dyn std::error::Error>> {
    // The runner creates the snapshot directory beside the build profiles.
    let exe = std::env::current_exe()?;
    let Some(target) = exe.ancestors().nth(3) else {
        return Ok(());
    };
    let output = target.join("smoke");
    if !output.is_dir() {
        return Ok(());
    }

    ui.invoke_close_history();
    ui.invoke_show_tools();
    ui.invoke_show_colors();
    ui.invoke_layout_panels();
    let mut colors = ui.get_colors_float();
    colors.x = (ui.get_workspace_width() - 680.).max(0.);
    let mut tools = ui.get_tools_float();
    tools.x = (colors.x - tools.width - 24.).max(0.);
    tools.y = 112.;
    ui.set_colors_float(colors);
    ui.set_tools_float(tools);

    for (expanded, name) in [
        (false, "in-window-panels.png"),
        (true, "in-window-panels-expanded.png"),
    ] {
        ui.invoke_set_colors_expanded(expanded);
        let image = ui.window().take_snapshot()?;
        image::save_buffer(
            output.join(name),
            image.as_bytes(),
            image.width(),
            image.height(),
            image::ColorType::Rgba8,
        )?;
    }
    Ok(())
}
