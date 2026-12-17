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
    ui.invoke_layout_panels();
}

/// Hide every auxiliary host before document/modal transitions so closing the main window leaves no orphan window.
pub(super) fn close_adjustment_panels(ui: &AppWindow) {
    ui.invoke_hide_colors();
    ui.invoke_close_history();
    ui.invoke_close_layers();
    ui.invoke_close_tools();
}
