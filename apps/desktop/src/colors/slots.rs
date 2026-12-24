use super::{begin_comparison, sync_in_window, synchronize, update_colors};
use crate::{AppWindow, ColorPickerWindow, SharedController, refresh};
use hoshi_controller::{Color, ColorState};
use slint::ComponentHandle;
use std::{cell::Cell, rc::Rc};

pub(super) fn bind_slots(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    original: &Rc<Cell<Color>>,
    originals: &Rc<Cell<[Color; 2]>>,
) {
    let (main, colors, state, reference) = (
        ui.as_weak(),
        picker.as_weak(),
        controller.clone(),
        original.clone(),
    );
    let baselines = originals.clone();
    ui.on_select_color_slot(move |target| {
        if let (Some(ui), Some(picker)) = (main.upgrade(), colors.upgrade()) {
            let target = if target == 1 {
                hoshi_controller::ColorSlot::Secondary
            } else {
                hoshi_controller::ColorSlot::Primary
            };
            let mut workspace_colors = state.borrow().colors();
            if workspace_colors.slot == target || ui.get_screen_picking() {
                return;
            }
            workspace_colors.slot = target;
            if state.borrow_mut().set_colors(workspace_colors).is_err() {
                return;
            }
            picker.set_color_slot(if target == hoshi_controller::ColorSlot::Primary {
                0
            } else {
                1
            });
            let current = workspace_colors.selected();
            let baseline = baselines.get()[if target == hoshi_controller::ColorSlot::Primary {
                0
            } else {
                1
            }];
            begin_comparison(&ui, &picker, &reference, baseline);
            synchronize(&picker, current, None);
            sync_in_window(&ui, &picker);
            refresh(&ui, &state.borrow());
        }
    });
    let main = ui.as_weak();
    picker.on_select_color_slot(move |target| {
        if let Some(ui) = main.upgrade() {
            ui.invoke_select_color_slot(target);
        }
    });
}

pub(super) fn bind_swap_reset(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
) {
    for swap in [true, false] {
        let (main, state) = (ui.as_weak(), controller.clone());
        let action = move || {
            if let Some(ui) = main.upgrade() {
                if ui.get_screen_picking() {
                    return;
                }
                update_colors(&ui.as_weak(), &state, true, |colors| {
                    *colors = if swap {
                        colors.swapped()
                    } else {
                        ColorState {
                            slot: colors.slot,
                            ..ColorState::default()
                        }
                    };
                });
            }
        };
        if swap {
            ui.on_swap_colors(action);
        } else {
            ui.on_reset_colors(action);
        }
    }
    let main = ui.as_weak();
    picker.on_swap_colors(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_swap_colors();
        }
    });
    let main = ui.as_weak();
    picker.on_reset_colors(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_reset_colors();
        }
    });
}
