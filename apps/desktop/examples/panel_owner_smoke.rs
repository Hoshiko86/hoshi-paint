//! Check the ownership link immediately after the production show callback.
use hoshi_desktop::{PanelPlacement, ResizeEdge, create_app_with_panels};
use raw_window_handle::HasWindowHandle;
use slint::ComponentHandle;
use std::time::Duration;

#[cfg(test)]
use hoshi_desktop::{AppWindow, HistoryWindow};

// Keep the native checks in the same platform boundary as the ownership calls.
// This example reuses the checks without registering the app's callbacks again.
#[allow(dead_code, unused_imports, unused_macros)]
#[path = "../src/panel_windows.rs"]
mod panel_windows;

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (ui, _state, _colors, history) = create_app_with_panels()?;
    ui.show()?;
    slint::Timer::single_shot(Duration::from_millis(150), move || {
        let main = ui.window();
        let panel = history.window();
        let owned = panel_windows::FLOATING == panel_windows::FloatingMode::OwnedWindow;
        assert!(!panel_windows::is_attached(panel, main));

        ui.invoke_set_history_placement(PanelPlacement::Floating);
        assert!(panel.is_visible(), "floating history must be visible");
        if owned {
            assert!(
                main.window_handle().window_handle().is_ok()
                    && panel.window_handle().window_handle().is_ok(),
                "native handles must be available immediately after showing history"
            );
        }
        assert_eq!(panel_windows::is_attached(panel, main), owned);

        assert_eq!(panel_windows::has_frame(panel, main), Some(!owned));

        panel_windows::attach(panel, main);
        assert_eq!(panel_windows::is_attached(panel, main), owned);
        assert!(panel.is_visible());
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop()?;
    Ok(())
}
