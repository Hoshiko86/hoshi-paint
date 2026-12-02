//! Keep the docked and floating Tools hosts on the main window's tool state.
use crate::{AppWindow, PanelPlacement, ToolsWindow, localization, shortcuts};
use slint::ComponentHandle;
use std::rc::Rc;

/// Opens Tools in the floating host before the first panel layout.
pub(super) fn install(ui: &AppWindow) {
    ui.set_tools_placement(PanelPlacement::Floating);
    ui.set_tools_visible(true);
}

fn sync(ui: &AppWindow, window: &ToolsWindow) {
    window.set_selected_tool(ui.get_selected_tool());
    window.set_has_document(ui.get_has_document());
}

/// Connects both hosts to the existing tool callbacks and placement state.
pub(super) fn bind_window(
    ui: &AppWindow,
    text: &localization::Localizer,
) -> Result<Rc<ToolsWindow>, slint::PlatformError> {
    let window = Rc::new(ToolsWindow::new()?);
    crate::panel_windows::bind_chrome!(window);
    localization::apply_tools(&window, text);
    sync(ui, &window);
    let (main, tools) = (ui.as_weak(), window.as_weak());
    ui.on_sync_tools(move || {
        if let (Some(ui), Some(window)) = (main.upgrade(), tools.upgrade()) {
            sync(&ui, &window);
        }
    });
    let main = ui.as_weak();
    ui.on_show_tools(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_set_tools_placement(ui.get_tools_placement());
        }
    });
    // Keep the host alive even for constructors that return only the main UI.
    let (main, window_handle) = (ui.as_weak(), window.clone());
    ui.on_set_tools_placement(move |placement| {
        if let Some(ui) = main.upgrade() {
            if ui.get_modal_visible() {
                return;
            }
            ui.set_tools_placement(placement);
            ui.set_tools_visible(true);
            if placement == PanelPlacement::Floating {
                if !ui.get_in_window_panels() {
                    let _ = window_handle.show();
                    crate::panel_windows::attach(window_handle.window(), ui.window());
                }
            } else {
                let _ = window_handle.hide();
            }
        }
    });
    let (main, tools) = (ui.as_weak(), window.as_weak());
    ui.on_close_tools(move || {
        if let Some(ui) = main.upgrade() {
            ui.set_tools_visible(false);
        }
        if let Some(window) = tools.upgrade() {
            let _ = window.hide();
        }
    });
    bind_forwarders(ui, &window);
    // Wait for the owner window to be shown before attaching startup Tools.
    if crate::panel_windows::FLOATING == crate::panel_windows::FloatingMode::OwnedWindow {
        let main = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = main
                .upgrade()
                .filter(|ui| ui.window().is_visible() && ui.get_tools_visible())
            {
                ui.invoke_show_tools();
            }
        });
    }
    Ok(window)
}

fn bind_forwarders(ui: &AppWindow, window: &ToolsWindow) {
    let main = ui.as_weak();
    window.on_choose_tool(move |tool| {
        if let Some(ui) = main.upgrade() {
            ui.invoke_choose_tool(tool);
        }
    });
    let main = ui.as_weak();
    window.on_choose_shapes(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_choose_shapes();
        }
    });
    let main = ui.as_weak();
    window.on_close_panel(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_tools();
        }
    });
    let main = ui.as_weak();
    window.window().on_close_requested(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_tools();
        }
        slint::CloseRequestResponse::HideWindow
    });
    window.on_shortcut(shortcuts::forward(ui.as_weak()));
}
