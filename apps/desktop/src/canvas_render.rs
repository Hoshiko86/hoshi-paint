use crate::{AppWindow, SharedController, error_text, refresh, selection_overlay};
use hoshi_controller::{Controller, ControllerError, convert};
use slint::ComponentHandle;

/// Slint-owned RGBA pixels shared by the canvas and selection overlay renderers.
pub(crate) struct CanvasPixels(pub(crate) slint::SharedPixelBuffer<slint::Rgba8Pixel>);

impl hoshi_controller::PreviewBuffer for CanvasPixels {
    fn with_size(width: u32, height: u32) -> Self {
        Self(slint::SharedPixelBuffer::new(width, height))
    }

    fn rgba_mut(&mut self) -> &mut [u8] {
        self.0.make_mut_bytes()
    }
}

/// Refreshes the selection overlay and renders directly into Slint's pixel buffer.
pub(crate) fn render_canvas(ui: &AppWindow, controller: Option<&Controller>) {
    selection_overlay::refresh(ui, controller);
    let Some(controller) = controller else {
        ui.set_canvas_image(slint::Image::default());
        return;
    };
    let document = controller.document();
    let large = u64::from(document.width()) * u64::from(document.height()) > 1_048_576;
    let scale = f64::from(ui.window().scale_factor());
    let viewport = large || controller.viewport().zoom * scale < 1.;
    ui.set_viewport_preview(viewport);
    let pixels = if viewport {
        controller.cached_viewport_into::<CanvasPixels>(
            convert::saturating_u32(f64::from(ui.get_canvas_width().ceil().max(1.))),
            convert::saturating_u32(f64::from(ui.get_canvas_height().ceil().max(1.))),
            scale,
        )
    } else {
        controller.cached_document_into::<CanvasPixels>()
    };
    ui.set_canvas_image(slint::Image::from_rgba8(pixels.0));
}

/// Connects the canvas view and rendering callbacks to the shared workspace.
pub(crate) fn bind_rendering(ui: &AppWindow, state: SharedController) {
    let weak = ui.as_weak();
    let center_state = state.clone();
    ui.on_initialize_canvas_view(move || {
        let weak = weak.clone();
        let center_state = center_state.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade()
                && ui.window().is_visible()
                && let Ok(mut state) = center_state.try_borrow_mut()
                && let Some(controller) = state.active_mut()
            {
                let _ = controller.center_viewport(
                    f64::from(ui.get_canvas_width()),
                    f64::from(ui.get_canvas_height()),
                );
                refresh(&ui, &state);
            }
        });
    });
    ui.on_fit_canvas(fit_callback(ui, state.clone(), Controller::fit_viewport));
    ui.on_zoom_to_selection(fit_callback(
        ui,
        state.clone(),
        Controller::zoom_to_selection,
    ));
    let weak = ui.as_weak();
    ui.on_render_viewport(move || {
        if let Some(ui) = weak.upgrade()
            && let Ok(state) = state.try_borrow()
        {
            render_canvas(&ui, state.active());
        }
    });
}

fn fit_callback(
    ui: &AppWindow,
    state: SharedController,
    fit: fn(&mut Controller, f64, f64) -> Result<(), ControllerError>,
) -> impl Fn() + use<> {
    let weak = ui.as_weak();
    move || {
        if let Some(ui) = weak.upgrade()
            && !ui.get_modal_visible()
            && let Ok(mut state) = state.try_borrow_mut()
            && let Some(controller) = state.active_mut()
        {
            let result = fit(
                controller,
                f64::from(ui.get_canvas_width()),
                f64::from(ui.get_canvas_height()),
            );
            refresh(&ui, &state);
            if let Err(error) = result {
                ui.set_status(error_text::controller(state.text(), &error).into());
            }
        }
    }
}
