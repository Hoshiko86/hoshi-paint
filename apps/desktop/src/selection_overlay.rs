//! Renders the canvas overlay independently of the canvas composite.

use crate::{AppWindow, CanvasPixels, DesktopTheme, SharedController};
use hoshi_controller::{Color, Controller, OverlayOptions, Tool, convert};
use slint::{ComponentHandle, Image, Timer, TimerMode};
use std::time::Duration;

pub(super) fn bind(ui: &AppWindow, state: SharedController) {
    let weak = ui.as_weak();
    let workspace = state.clone();
    ui.on_refresh_pixel_grid(move || {
        if let Some(ui) = weak.upgrade()
            && let Ok(state) = workspace.try_borrow()
        {
            refresh(&ui, state.active());
        }
    });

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
    if selected.is_none() {
        ui.set_selection_phase(0);
    }
    if let Some(controller) = controller.filter(|c| {
        selected.is_some()
            || ui.get_pixel_grid()
            || (c.tool() == Tool::CloneStamp && c.clone_source().is_some())
    }) {
        render(ui, controller);
    } else {
        ui.set_selection_image(Image::default());
    }
}

fn render(ui: &AppWindow, controller: &Controller) {
    let grid = ui.get_pixel_grid().then(|| {
        let color = ui.global::<DesktopTheme>().get_canvas_grid();
        Color::rgba(color.red(), color.green(), color.blue(), color.alpha())
    });
    let pixels = controller.canvas_overlay_into::<CanvasPixels>(
        convert::saturating_u32(f64::from(ui.get_canvas_width().ceil().max(1.))),
        convert::saturating_u32(f64::from(ui.get_canvas_height().ceil().max(1.))),
        f64::from(ui.window().scale_factor()),
        OverlayOptions {
            ants_phase: controller
                .has_selection()
                .then(|| ui.get_selection_phase().cast_unsigned()),
            grid,
            clone_marks: true,
        },
    );
    ui.set_selection_image(if pixels.0.width() == 0 {
        Image::default()
    } else {
        Image::from_rgba8(pixels.0)
    });
}
