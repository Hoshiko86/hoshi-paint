//! Renders the selection layer independently of the canvas composite.

use crate::{AppWindow, CanvasPixels, SharedController};
use hoshi_controller::Controller;
use slint::{ComponentHandle, Image, Timer, TimerMode};
use std::time::Duration;

pub(super) fn bind(ui: &AppWindow, state: SharedController) {
    let timer = Timer::default();
    let weak = ui.as_weak();
    ui.on_animate_selection(move |selected| {
        if !selected {
            timer.stop();
        } else if !timer.running() {
            let weak = weak.clone();
            let state = state.clone();
            timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
                if let Some(ui) = weak.upgrade()
                    && ui.window().is_visible()
                    && let Ok(state) = state.try_borrow()
                    && let Some(controller) = state.active().filter(|c| c.has_selection())
                {
                    ui.set_selection_phase((ui.get_selection_phase() + 1) % 8);
                    render(&ui, controller);
                }
            });
        }
    });
}

pub(super) fn refresh(ui: &AppWindow, controller: Option<&Controller>) {
    let selected = controller.filter(|c| c.has_selection());
    ui.invoke_animate_selection(selected.is_some());
    if let Some(controller) = selected {
        render(ui, controller);
    } else {
        ui.set_selection_phase(0);
        ui.set_selection_image(Image::default());
    }
}

fn render(ui: &AppWindow, controller: &Controller) {
    let pixels = controller.selection_overlay_into::<CanvasPixels>(
        ui.get_canvas_width().ceil().max(1.) as u32,
        ui.get_canvas_height().ceil().max(1.) as u32,
        f64::from(ui.window().scale_factor()),
        ui.get_selection_phase() as u32,
    );
    ui.set_selection_image(Image::from_rgba8(pixels.0));
}
