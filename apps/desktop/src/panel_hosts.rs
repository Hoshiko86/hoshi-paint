//! Arrange floating panels and manage their visibility.
use crate::AppWindow;
use slint::ComponentHandle;
use std::{cell::Cell, rc::Rc};

fn arrange(ui: &AppWindow, floating_area: &Cell<Option<(f32, f32)>>) {
    super::floating_hosts::arrange(ui, floating_area);
}
pub(super) fn bind(ui: &AppWindow) {
    let weak = ui.as_weak();
    let arranging = Rc::new(Cell::new(false));
    let floating_area = Cell::new(None);
    ui.on_layout_panels(move || {
        if arranging.replace(true) {
            return;
        }
        if let Some(ui) = weak.upgrade() {
            arrange(&ui, &floating_area);
            super::panel_windows::refresh_alpha(ui.window());
        }
        arranging.set(false);
    });
    let weak = ui.as_weak();
    let before_modal = Cell::new(None);
    ui.on_modal_visibility_changed(move |visible| {
        let Some(ui) = weak.upgrade() else { return };
        if visible {
            before_modal.set(Some((
                ui.get_tools_visible(),
                ui.get_colors_visible(),
                ui.get_history_visible(),
                ui.get_layers_visible(),
            )));
            hide_panels(&ui);
        } else if let Some((tools, colors, history, layers)) = before_modal.take() {
            // The deferred change can run after Exit has hidden the main window.
            if !ui.window().is_visible() {
                return;
            }
            if tools {
                ui.invoke_show_tools();
            }
            if colors {
                ui.invoke_show_colors();
            }
            if history {
                ui.invoke_show_history();
            }
            if layers {
                ui.invoke_show_layers();
            }
        }
    });
    ui.invoke_layout_panels();
}

/// Hide auxiliary windows for an in-window modal or final shutdown.
pub(super) fn hide_panels(ui: &AppWindow) {
    ui.invoke_hide_colors();
    ui.invoke_close_history();
    ui.invoke_close_layers();
    ui.invoke_close_tools();
}
