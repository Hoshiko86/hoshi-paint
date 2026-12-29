//! Projects workspace state into AppWindow properties without mutating documents.

use crate::{AppWindow, ControlKind, ControlPoint, ToolOptionsState, workspace};
use hoshi_controller::{ColorSlot, Controller, HandleKind, ShapeMode, Tool, Viewport, convert};
use hoshi_core::Document;
use slint::ComponentHandle;
use std::rc::Rc;

pub(crate) fn refresh(ui: &AppWindow, controller: &workspace::Workspace) {
    let active = controller.active();
    ui.set_has_document(active.is_some());
    refresh_document(ui, active);
    crate::effect_dialog::refresh_repeat(ui, active, controller.text());
    crate::render_canvas(ui, active);
    crate::history::refresh(ui, controller);
    crate::layers::refresh(ui, controller);
    ui.global::<ToolOptionsState>()
        .set_shape_mode(match controller.shape_mode() {
            ShapeMode::Fill => 0,
            ShapeMode::Outline => 1,
            ShapeMode::Both => 2,
        });
    crate::shape_rendering::refresh(ui, controller);
    crate::tool_options::refresh(ui, controller);
    crate::shape_bounds::refresh(ui, controller);
    let colors = controller.colors();
    ui.set_color_slot(if colors.slot == ColorSlot::Primary {
        0
    } else {
        1
    });
    let primary = colors.primary;
    let secondary = colors.secondary;
    let primary_ui = slint::Color::from_argb_u8(primary.a, primary.r, primary.g, primary.b);
    let secondary_ui =
        slint::Color::from_argb_u8(secondary.a, secondary.r, secondary.g, secondary.b);
    if ui.get_workspace_primary() != primary_ui {
        ui.set_workspace_primary(primary_ui);
        ui.set_workspace_primary_description(
            crate::colors::describe_workspace_color(primary).into(),
        );
    }
    if ui.get_workspace_secondary() != secondary_ui {
        ui.set_workspace_secondary(secondary_ui);
        ui.set_workspace_secondary_description(
            crate::colors::describe_workspace_color(secondary).into(),
        );
    }
    let color = colors.selected();
    ui.set_selected_color(slint::Color::from_argb_u8(
        color.a, color.r, color.g, color.b,
    ));
    ui.set_selected_hex(hoshi_controller::color::format_hex(color).into());
    ui.invoke_sync_color(
        color.r.into(),
        color.g.into(),
        color.b.into(),
        color.a.into(),
        active.is_some_and(|c| c.document().active_shape().is_some()),
    );
    if let Some(active) = active {
        refresh_document_status(ui, active, controller.text());
    }
    crate::documents::refresh(ui, controller);
}

fn refresh_document(ui: &AppWindow, active: Option<&Controller>) {
    // Keep the disabled layer field and the canvas geometry at their defaults with no tab.
    let default_document;
    let (document, viewport, tool) = if let Some(controller) = active {
        (
            controller.document(),
            controller.viewport(),
            controller.tool(),
        )
    } else {
        default_document = Document::default();
        (&default_document, Viewport::default(), Tool::Rectangle)
    };
    ui.set_image_width(document.width().cast_signed());
    ui.set_image_height(document.height().cast_signed());
    ui.set_zoom(convert::unit_f32(viewport.zoom));
    ui.set_offset_x(convert::unit_f32(viewport.offset_x));
    ui.set_offset_y(convert::unit_f32(viewport.offset_y));
    let tool_key = crate::tool_key(tool);
    if ui.get_selected_tool() != tool_key {
        ui.set_edit_cursor(0);
        ui.set_selected_tool(tool_key.into());
    }
    if let Some(layer) = document.layers().get(document.selected_layer()) {
        ui.set_layer_name(layer.name().into());
    }
    ui.set_can_flatten(
        active.is_some()
            && (document.layers().len() > 1
                || document
                    .layers()
                    .first()
                    .is_some_and(|layer| !layer.visible() || layer.opacity() != 255)),
    );
    ui.set_has_shape(
        active.is_some()
            && (document.active_shape().is_some()
                || document.active_line().is_some()
                || document.active_gradient().is_some()),
    );
    let has_floating = active.is_some_and(Controller::has_floating);
    ui.set_has_floating(has_floating);
    ui.set_has_selection(active.is_some_and(Controller::has_selection));
    ui.set_can_undo(has_floating || (active.is_some() && document.undo_len() > 0));
    // A completed pixel drag is a history state, even while its pixels float.
    let move_drag = active
        .is_some_and(|c| matches!(tool, Tool::MovePixels | Tool::MoveSelection) && c.is_dragging());
    ui.set_can_redo(active.is_some() && document.redo_len() > 0 && !move_drag);
    let points = active
        .map(Controller::handle_positions)
        .unwrap_or_default()
        .into_iter()
        .map(|p| ControlPoint {
            x: convert::unit_f32(p.x),
            y: convert::unit_f32(p.y),
            kind: match p.kind {
                HandleKind::Nub(_) => ControlKind::Nub,
                HandleKind::Resize(_) => ControlKind::Resize,
                HandleKind::Rotate => ControlKind::Rotate,
                HandleKind::Move => ControlKind::LineMove,
                HandleKind::Pivot => ControlKind::Pivot,
            },
        })
        .collect::<Vec<_>>();
    ui.set_control_points(Rc::new(slint::VecModel::from(points)).into());
}

fn refresh_document_status(
    ui: &AppWindow,
    controller: &Controller,
    text: &crate::localization::Localizer,
) {
    let document = controller.document();
    let shape = document
        .active_shape()
        .map(|s| {
            text.format(
                "status_shape",
                &[
                    ("width", &text.integer(i64::from(s.width))),
                    ("height", &text.integer(i64::from(s.height))),
                    ("x", &text.integer(i64::from(s.x))),
                    ("y", &text.integer(i64::from(s.y))),
                    (
                        "angle",
                        &text.integer(i64::from(s.rotation_degrees.rem_euclid(360))),
                    ),
                ],
            )
        })
        .unwrap_or_default();
    let percent = controller.viewport().zoom * 100.;
    let zoom_label = text.decimal(percent, if percent < 1. { 3 } else { 0 });
    let undo = i64::try_from(document.undo_len()).unwrap_or(i64::MAX);
    ui.set_status(
        text.format(
            "status_document",
            &[
                ("width", &text.integer(i64::from(document.width()))),
                ("height", &text.integer(i64::from(document.height()))),
                ("zoom", &zoom_label),
                ("undo", &text.integer(undo)),
                ("shape", &shape),
            ],
        )
        .into(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localization::{Localizer, select_preferred};

    #[test]
    fn status_formats_dimensions_and_zoom_in_both_locales() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = AppWindow::new().unwrap();
        for (locale, whole, fractional) in [
            (
                "en-US",
                "12,345 × 10 · 12% · Undo: 0",
                "12,345 × 10 · 0.125% · Undo: 0",
            ),
            (
                "es-ES",
                "12.345 × 10 · 12% · Deshacer: 0",
                "12.345 × 10 · 0,125% · Deshacer: 0",
            ),
        ] {
            let text = Localizer::new(&select_preferred([locale]));
            let mut controller = Controller::new(12345, 10).unwrap();
            controller.zoom_at(0., 0., 0.125).unwrap();
            refresh_document_status(&ui, &controller, &text);
            assert_eq!(ui.get_status(), whole);

            controller.zoom_at(0., 0., 0.01).unwrap();
            refresh_document_status(&ui, &controller, &text);
            assert_eq!(ui.get_status(), fractional);
        }
    }
}
