//! Keep the floating Tools hosts on the main window's tool state.
use crate::{AppWindow, ToolsWindow, localization, shortcuts};
use slint::ComponentHandle;
use std::rc::Rc;

/// Opens Tools in the floating host before the first panel layout.
pub(super) fn install(ui: &AppWindow) {
    ui.set_tools_visible(true);
}

fn sync(ui: &AppWindow, window: &ToolsWindow) {
    window.set_selected_tool(ui.get_selected_tool());
    window.set_has_document(ui.get_has_document());
}

/// Connects both hosts to the main window’s tool callbacks.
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
    // Keep the host alive even for constructors that return only the main UI.
    let (main, window_handle) = (ui.as_weak(), window.clone());
    ui.on_show_tools(move || {
        if let Some(ui) = main.upgrade().filter(|ui| !ui.get_modal_visible()) {
            ui.set_tools_visible(true);
            if !ui.get_in_window_panels() {
                let _ = window_handle.show();
                crate::panel_windows::attach(window_handle.window(), ui.window());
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
