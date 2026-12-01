//! Check the ownership link immediately after the production show callback.
use hoshi_desktop::{
    AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, PanelPlacement, ResizeEdge,
    ToolsWindow, create_app_with_panels,
};
use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, LogicalSize};
use std::time::Duration;

#[cfg(any(target_os = "windows", target_os = "macos"))]
use hoshi_desktop::{DesktopTheme, FloatRect};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use slint::{
    PhysicalPosition,
    winit_030::{WinitWindowAccessor, winit::dpi},
};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::rc::Rc;

// Keep the native checks in the same platform boundary as the ownership calls.
// This example reuses the checks without registering the app's callbacks again.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "../src/panel_windows.rs"]
mod panel_windows;

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (ui, _state, _colors, history) = create_app_with_panels()?;
    let owned = panel_windows::FLOATING == panel_windows::FloatingMode::OwnedWindow;
    ui.set_in_window_panels(!owned);
    if !owned {
        ui.window().set_size(LogicalSize::new(1120., 1000.));
    }
    ui.show()?;
    slint::Timer::single_shot(Duration::from_millis(150), move || {
        let main = ui.window();
        let panel = history.window();
        assert!(!panel_windows::is_attached(panel, main));

        ui.invoke_set_history_placement(PanelPlacement::Floating);
        if owned {
            assert!(panel.is_visible(), "floating history must be visible");
            assert!(
                main.window_handle().window_handle().is_ok()
                    && panel.window_handle().window_handle().is_ok(),
                "native handles must be available immediately after showing history"
            );
            assert!(panel_windows::is_attached(panel, main));
            assert_eq!(panel_windows::has_frame(panel, main), Some(false));
            panel_windows::attach(panel, main);
            assert!(panel_windows::is_attached(panel, main));
            assert!(panel.is_visible());
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            {
                check_owned_fade(ui, history);
                return;
            }
        } else {
            main.take_snapshot().unwrap();
            assert!(ui.get_history_float_visible());
            assert!(ui.get_history_float().width > 0.);
            assert!(!panel.is_visible());
            assert!(!panel_windows::is_attached(panel, main));
            capture_floating_panels(&ui).unwrap();
        }
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop()?;
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn check_owned_fade(ui: AppWindow, history: Rc<HistoryWindow>) {
    // Leave enough room to move the native panel off the canvas while it
    // remains on-screen, including on a runner with a small display.
    ui.invoke_set_colors_placement(PanelPlacement::Right);
    ui.invoke_set_layers_placement(PanelPlacement::Right);
    ui.invoke_layout_panels();
    ui.window().take_snapshot().unwrap();
    // Park the cursor above the viewport and give the owner keyboard focus.
    // Neither hover nor panel activity should keep the History window opaque.
    let origin = ui
        .window()
        .with_winit_window(|main| {
            main.focus_window();
            main.set_cursor_position(dpi::PhysicalPosition::new(4, 4))
                .unwrap();
            main.inner_position().unwrap()
        })
        .unwrap();
    let scale = ui.window().scale_factor();
    let left = origin.x + (ui.get_canvas_left() * scale).round() as i32;
    let top = origin.y + (ui.get_canvas_top() * scale).round() as i32;
    let width = (ui.get_canvas_width() * scale).round() as i32;
    let right = left + width;
    assert!(width > 20 && ui.get_canvas_height() > 20.0);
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
        wait_for_alpha(ui, history, 1.0, 40, move |_, history| {
            assert!(
                history.window().position().x >= right,
                "the native window must actually be outside the canvas"
            );
            println!(
                "native owned panel alpha matches the theme over the canvas and is opaque off it"
            );
            slint::quit_event_loop().unwrap();
        });
    });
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
        let actual = panel_windows::panel_alpha(history.window());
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
    ui.invoke_set_tools_placement(PanelPlacement::Floating);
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
