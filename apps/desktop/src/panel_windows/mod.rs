//! Native ownership for floating panel windows (ADR 0008).
//!
//! Install only one winit filter per window. Windows and macOS use `owned.rs`
//! for the main window and `fade.rs` for panels. Linux uses `bind_alpha` here
//! for the main window. No other code may call `on_winit_window_event`.

use slint::Window;
#[cfg(not(target_os = "macos"))]
use slint::winit_030::WinitWindowAccessor;

use super::{AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, ToolsWindow};

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod fade;
#[cfg(any(test, target_os = "windows", target_os = "macos"))]
mod geometry;
#[cfg(target_os = "macos")]
mod native_macos;
#[cfg(target_os = "windows")]
mod native_windows;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod owned;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod window_rect;

#[cfg(target_os = "macos")]
use native_macos as native;
#[cfg(target_os = "windows")]
use native_windows as native;

/// Reads the native reduced-motion preference when available.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) fn reduce_motion() -> Option<bool> {
    native::reduce_motion()
}

/// Whether the platform replaces the native floating panel frame.
pub(crate) fn frameless() -> bool {
    FLOATING == FloatingMode::OwnedWindow
}

// Owned panels bind their gestures together in bind_alpha, where all peers and
// the owner are available. In-window panels use the main window's own chrome.
macro_rules! bind_chrome {
    ($panel:expr) => {{
        $panel.set_window_chrome($crate::panel_windows::frameless());
    }};
}
pub(crate) use bind_chrome;

/// How the desktop hosts a floating panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FloatingMode {
    OwnedWindow,
    InWindow,
}

/// The platform's floating mode. The in-window host is introduced in slice 3.
pub(crate) const FLOATING: FloatingMode = if cfg!(any(target_os = "windows", target_os = "macos")) {
    FloatingMode::OwnedWindow
} else {
    FloatingMode::InWindow
};

/// Reads the platform's frame style for the panel ownership smoke.
fn has_frame(panel: &Window, main: &Window) -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        with_pair(panel, main, |pair| pair.has_frame())
    }
    #[cfg(target_os = "windows")]
    {
        let _ = main;
        panel.with_winit_window(|native| {
            // Winit retains WS_CAPTION for Windows shell behavior, but replaces
            // WM_NCCALCSIZE so the client fills the window (apart from a possible
            // one-pixel shadow inset). Compare the actual native dimensions.
            let outer = native.outer_size();
            let client = native.inner_size();
            native.is_decorated()
                || outer.width.abs_diff(client.width) > 1
                || outer.height.abs_diff(client.height) > 1
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = main;
        panel.with_winit_window(|native| native.is_decorated())
    }
}

/// Links two live native windows after the panel is shown.
pub(crate) fn attach(panel: &Window, main: &Window) {
    if FLOATING == FloatingMode::OwnedWindow && !is_attached(panel, main) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let _ = with_pair(panel, main, |pair| pair.attach());
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    owned::shown(panel, main);
    refresh_alpha(main);
}

/// Registers native gestures, workspace following and fading for owned panels.
pub(crate) fn bind_alpha(
    ui: &AppWindow,
    colors: &ColorPickerWindow,
    history: &HistoryWindow,
    layers: &LayersWindow,
    tools: &ToolsWindow,
) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    owned::bind(ui, colors, history, layers, tools);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        use slint::{ComponentHandle, winit_030::EventResult};

        let _ = (colors, history, layers, tools);
        ui.window().on_winit_window_event(|_, event| {
            crate::key_position::capture(event);
            EventResult::Propagate
        });
    }
}

/// Places an owned panel using workspace-relative logical coordinates.
pub(crate) fn place(
    main: &AppWindow,
    panel: super::layout::Panel,
    rect: super::FloatRect,
    anchor: super::snap::Anchor,
) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    owned::place(main, panel, rect, anchor);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (main, panel, rect, anchor);
}

/// Reads saved native geometry in logical coordinates relative to the workspace.
pub(crate) fn state(
    main: &AppWindow,
    panel: super::layout::Panel,
) -> Option<super::layout::PanelState> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        owned::state(main, panel)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (main, panel);
        None
    }
}

/// Releases native ownership before the main window and hidden panels are suspended.
pub(crate) fn release_ownership(main: &AppWindow) {
    #[cfg(target_os = "windows")]
    owned::release_ownership(main);
    #[cfg(not(target_os = "windows"))]
    let _ = main;
}

/// Updates the owned panels after the main window's canvas layout changes.
pub(crate) fn refresh_alpha(main: &Window) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    owned::refresh(main);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = main;
}

/// Sets the opacity of a native owned panel.
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn set_panel_alpha(panel: &Window, alpha: f32) {
    let _ = with_panel(panel, |panel| panel.set_alpha(alpha.clamp(0.0, 1.0)));
}

/// Reads native alpha for the owned-panel smoke on Windows and macOS.
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn panel_alpha(panel: &Window) -> Option<f32> {
    with_panel(panel, |panel| panel.alpha()).flatten()
}

// Tools alone opens automatically before the first native layout. A late
// workspace must not replay startup over an already configured panel host.
#[cfg(any(target_os = "windows", target_os = "macos", feature = "test-support"))]
fn apply_startup_layout(ui: &AppWindow) {
    if ui.get_tools_visible()
        && !ui.get_history_visible()
        && !ui.get_layers_visible()
        && !ui.get_colors_visible()
        && !ui.get_colors_expanded()
    {
        crate::layout::initial(ui);
    }
}

impl AppWindow {
    /// Exercises the deferred native layout step without a winit event loop.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn apply_deferred_panel_layout(&self) {
        apply_startup_layout(self);
    }

    /// Reports whether the native panel owner has initialized its workspace.
    #[doc(hidden)]
    pub fn native_layout_initialized(&self) -> bool {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            use slint::ComponentHandle;
            owned::initialized(self.window())
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        false
    }

    /// Reads native ownership, frame and opacity for the desktop smoke checks.
    #[doc(hidden)]
    pub fn native_panel_status(&self, panel: &Window) -> (bool, Option<bool>, Option<f32>) {
        use slint::ComponentHandle;

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let alpha = panel_alpha(panel);
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let alpha = None;
        (
            is_attached(panel, self.window()),
            has_frame(panel, self.window()),
            alpha,
        )
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn with_panel<T>(window: &Window, visit: impl FnOnce(native::Panel) -> T) -> Option<T> {
    use raw_window_handle::HasWindowHandle;

    let window = window.window_handle();
    let handle = window.window_handle().ok()?;
    native::Panel::new(handle.as_raw()).map(visit)
}

/// Reads native ownership and, on Windows, the taskbar-related styles.
pub(crate) fn is_attached(panel: &Window, main: &Window) -> bool {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        with_pair(panel, main, |pair| pair.is_attached()).unwrap_or_default()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (panel, main);
        false
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn with_pair<T>(
    panel: &Window,
    main: &Window,
    use_pair: impl FnOnce(native::Pair) -> T,
) -> Option<T> {
    use raw_window_handle::HasWindowHandle;

    let panel = panel.window_handle();
    let main = main.window_handle();
    let panel_handle = panel.window_handle().ok()?;
    let main_handle = main.window_handle().ok()?;
    native::Pair::new(panel_handle.as_raw(), main_handle.as_raw()).map(use_pair)
}

#[cfg(test)]
mod tests {
    use super::super::{AppWindow, HistoryWindow};
    use super::*;
    use slint::ComponentHandle;

    #[test]
    fn floating_mode_matches_platform() {
        assert_eq!(
            FLOATING == FloatingMode::OwnedWindow,
            cfg!(any(target_os = "windows", target_os = "macos"))
        );
    }

    #[test]
    fn attaching_windows_without_native_handles_is_a_no_op() {
        i_slint_backend_testing::init_no_event_loop();
        let main = AppWindow::new().unwrap();
        let panel = HistoryWindow::new().unwrap();
        attach(panel.window(), main.window());
        assert!(!is_attached(panel.window(), main.window()));
    }
}
