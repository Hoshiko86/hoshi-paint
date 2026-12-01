//! Check the ownership link immediately after the production show callback.
use hoshi_desktop::{AppWindow, PanelPlacement, ResizeEdge, create_app_with_panels};
use raw_window_handle::HasWindowHandle;
use slint::{ComponentHandle, LogicalSize};
use std::time::Duration;

#[cfg(any(test, target_os = "windows"))]
use hoshi_desktop::HistoryWindow;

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
            #[cfg(target_os = "windows")]
            {
                assert_eq!(panel_windows::probe_panel_alpha(panel, main), Some(153));
                // Give the software renderer an event-loop turn after the style change.
                slint::Timer::single_shot(Duration::from_millis(150), move || {
                    check_layered_panel(&ui, &history);
                    // Winit can defer native events while a timer callback runs.
                    slint::Timer::single_shot(Duration::from_millis(150), move || {
                        assert!(
                            ui.window().is_visible()
                                && !ui.get_history_visible()
                                && !history.window().is_visible(),
                            "the layered panel must respond to the click"
                        );
                        println!(
                            "windows layered alpha 153: nonzero software snapshot and native click passed"
                        );
                        slint::quit_event_loop().unwrap();
                    });
                });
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

#[cfg(target_os = "windows")]
fn check_layered_panel(ui: &AppWindow, history: &HistoryWindow) {
    use hoshi_desktop::Translations;
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};

    let panel = history.window();
    let snapshot = panel.take_snapshot().unwrap();
    assert!(snapshot.width() > 0 && snapshot.height() > 0);
    assert!(
        snapshot
            .as_bytes()
            .chunks_exact(4)
            .any(|pixel| pixel[..3].iter().any(|&channel| channel != 0)),
        "layered panel must still render nonzero color"
    );

    let label = ui.global::<Translations>().get_close_panel();
    let button = ElementHandle::find_by_accessible_label(history, &label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    let origin = button.absolute_position();
    let size = button.size();
    let center =
        slint::LogicalPosition::new(origin.x + size.width / 2., origin.y + size.height / 2.);
    assert!(
        panel_windows::probe_panel_click(panel, ui.window(), center),
        "the layered window must own the close button's native hit point"
    );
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
