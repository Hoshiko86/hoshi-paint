use super::{begin_comparison, synchronize, wheel_image};
use crate::{AppWindow, ColorPickerWindow, SharedController, refresh};
use hoshi_controller::Color;
use slint::ComponentHandle;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn resize_picker(picker: &ColorPickerWindow) {
    let position = picker.window().position();
    picker.window().set_size(slint::LogicalSize::new(
        picker.get_preferred_panel_width(),
        picker.get_preferred_panel_height(),
    ));
    picker.window().set_position(position);
}

pub(super) fn bind_expansion(ui: &AppWindow, picker: &ColorPickerWindow) {
    let (main, colors) = (ui.as_weak(), picker.as_weak());
    picker.on_set_expanded(move |expanded| {
        if let (Some(ui), Some(picker)) = (main.upgrade(), colors.upgrade()) {
            if picker.get_expanded() == expanded {
                return;
            }
            picker.set_expanded(expanded);
            ui.set_colors_expanded(expanded);
            ui.invoke_layout_panels();
            if ui.get_in_window_panels() {
                let mut rect = ui.get_colors_float();
                if rect.width > 0.0 {
                    rect.width = picker.get_preferred_panel_width();
                    rect.height = picker.get_preferred_panel_height();
                    ui.set_colors_float(rect);
                }
            } else {
                resize_picker(&picker);
            }
        }
    });
    let colors = picker.as_weak();
    ui.on_set_colors_expanded(move |expanded| {
        if let Some(picker) = colors.upgrade() {
            picker.invoke_set_expanded(expanded);
        }
    });
}

pub(super) fn bind_visibility(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    original: &Cell<Color>,
) {
    let weak = picker.as_weak();
    ui.on_close_colors(move || {
        if let Some(p) = weak.upgrade() {
            p.invoke_close_picker();
        }
    });
    let colors = picker.as_weak();
    let main = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_history();
        }
        if let Some(p) = colors.upgrade() {
            p.invoke_close_picker();
        }
        slint::CloseRequestResponse::HideWindow
    });
    synchronize(picker, controller.borrow().colors().selected(), None);
    let has_active_shape = controller
        .borrow()
        .active()
        .is_some_and(|active| active.document().active_shape().is_some());
    picker.set_has_active_shape(has_active_shape);
    begin_comparison(ui, picker, original, original.get());
    let weak = picker.as_weak();
    ui.on_hide_colors(move || {
        if let Some(p) = weak.upgrade() {
            p.invoke_close_picker();
        }
    });
}

pub(super) fn bind_show_colors(
    ui: &AppWindow,
    picker: &Rc<ColorPickerWindow>,
    controller: &SharedController,
    original: &Rc<Cell<Color>>,
    originals: &Rc<Cell<[Color; 2]>>,
) {
    let (colors, main, state) = (picker.clone(), ui.as_weak(), controller.clone());
    let reference = original.clone();
    let baselines = originals.clone();
    ui.on_show_colors(move || {
        if let Some(ui) = main.upgrade() {
            if ui.get_modal_visible() {
                return;
            }
            ui.invoke_refresh_palette_library();
            if !ui.get_colors_visible() {
                let workspace_colors = state.borrow().colors();
                baselines.set([workspace_colors.primary, workspace_colors.secondary]);
                begin_comparison(&ui, &colors, &reference, workspace_colors.selected());
            }
            // Switching to our color window must preserve the editable preview,
            // even if native pointer release/capture has not settled yet.
            {
                // A drag that cannot finish keeps the color window closed.
                if state.borrow_mut().active_mut().is_some_and(|active| {
                    active.pointer_up().is_err() || active.set_aspect_lock(false).is_err()
                }) {
                    return;
                }
            }
            refresh(&ui, &state.borrow());
            ui.set_colors_visible(true);
            if !ui.get_in_window_panels() {
                match colors.show() {
                    Ok(()) => crate::panel_windows::attach(colors.window(), ui.window()),
                    Err(error) => {
                        ui.set_colors_visible(false);
                        eprintln!("show color picker: {error}");
                    }
                }
            }
        }
    });
}

pub(super) fn bind_picker_close(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    request: &Rc<RefCell<Option<crate::screen_pick::ScreenPick>>>,
    timer: &Rc<slint::Timer>,
) {
    let colors = picker.as_weak();
    let weak = picker.as_weak();
    picker.window().on_close_requested(move || {
        if let Some(p) = weak.upgrade() {
            p.invoke_close_picker();
        }
        slint::CloseRequestResponse::HideWindow
    });
    let main = ui.as_weak();
    let (request, timer) = (request.clone(), timer.clone());
    picker.on_close_picker(move || {
        if let Some(ui) = main.upgrade() {
            ui.set_colors_visible(false);
            ui.set_screen_picking(false);
        }
        request.borrow_mut().take();
        timer.stop();
        if let Some(p) = colors.upgrade() {
            p.set_screen_picking(false);
            p.set_error("".into());
            let _ = p.hide();
        }
    });
}

pub(super) fn sync_in_window(ui: &AppWindow, picker: &ColorPickerWindow) {
    ui.set_color_original(picker.get_original_color());
    ui.set_color_original_description(picker.get_original_description());
    ui.set_color_current_description(picker.get_current_description());
    ui.set_color_r(picker.get_red());
    ui.set_color_g(picker.get_green());
    ui.set_color_b(picker.get_blue());
    ui.set_color_a(picker.get_alpha());
    ui.set_color_h(picker.get_hue());
    ui.set_color_s(picker.get_saturation());
    ui.set_color_hex(picker.get_hex_value());
    ui.set_color_error(picker.get_error());
    if let Some(image) = wheel_image(
        &ui.get_color_wheel_image(),
        ui.get_color_v(),
        picker.get_brightness(),
        ui.get_color_wheel_size(),
    ) {
        ui.set_color_wheel_image(image);
    }
    ui.set_color_v(picker.get_brightness());
    ui.set_color_wheel_marker_x(picker.get_wheel_marker_x());
    ui.set_color_wheel_marker_y(picker.get_wheel_marker_y());
    ui.set_screen_picking(picker.get_screen_picking());
}
