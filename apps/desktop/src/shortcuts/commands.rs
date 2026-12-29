use super::clipboard::clipboard_enabled;
use super::{
    Command, LayerCommand, Scroll, ToolCycle, Zoom, cycle_tool, implemented_group,
    text_input_has_focus,
};
use crate::layout::{self, Panel};
use crate::{AppWindow, ImageDialog, SelectionCommand, SharedController};
use hoshi_controller::{ScrollAnchor, ToolId};
use slint::{ComponentHandle, Model};
use std::cell::Cell;
use std::time::Instant;

pub(super) fn run(
    ui: &AppWindow,
    command: Command,
    cycle: &Cell<Option<ToolCycle>>,
    controller: &SharedController,
    now: Instant,
) -> bool {
    match command {
        Command::Tool { letter, reverse } => {
            return run_tool(ui, cycle, letter, reverse, now);
        }
        Command::File(action) => ui.invoke_file_action(action),
        Command::CycleDocument { backward } => ui.invoke_cycle_document(backward),
        Command::Undo => ui.invoke_action(0),
        Command::Redo => ui.invoke_action(1),
        Command::Clipboard(command) => {
            if !clipboard_enabled(ui, command) || text_input_has_focus(ui.window()) {
                return false;
            }
            ui.invoke_clipboard_command(command);
        }
        Command::Selection(selection) => {
            if !ui.get_has_document()
                || (!ui.get_has_selection()
                    && !matches!(
                        selection,
                        SelectionCommand::SelectAll | SelectionCommand::Invert
                    ))
            {
                return false;
            }
            ui.invoke_selection_command(selection);
        }
        Command::Commit { deselect } => {
            ui.invoke_action(2);
            // The commit refreshes has-selection, so a Rectangle Select commit
            // that already deselected does not add a second history entry.
            if deselect && ui.get_has_document() && ui.get_has_selection() {
                ui.invoke_selection_command(SelectionCommand::Deselect);
            }
        }
        Command::Resize | Command::CanvasSize => {
            if !ui.get_has_document() {
                return false;
            }
            let dialog = if command == Command::Resize {
                ImageDialog::Resize
            } else {
                ImageDialog::CanvasSize
            };
            ui.invoke_show_image_settings(dialog);
        }
        Command::Rotate { clockwise } => {
            if !ui.get_has_document() {
                return false;
            }
            ui.invoke_image_command(if clockwise { 2 } else { 3 });
        }
        Command::Effect(_) | Command::RepeatEffect
            if !ui.get_has_document() || ui.get_modal_visible() =>
        {
            return false;
        }
        Command::Effect(id) => ui
            .global::<crate::EffectDialogState>()
            .invoke_open(id.into()),
        Command::RepeatEffect => {
            if !ui.get_can_repeat_effect() {
                return false;
            }
            ui.invoke_repeat_effect();
        }
        Command::Flatten => ui.invoke_image_command(5),
        Command::SwitchColorSlot => ui.invoke_select_color_slot(1 - ui.get_color_slot()),
        Command::SwapColors => ui.invoke_swap_colors(),
        Command::ResetColors => ui.invoke_reset_colors(),
        Command::CycleShape { reverse } => {
            if !ui.get_has_document()
                || ToolId::from_key(ui.get_selected_tool().as_str()) != Some(ToolId::Shapes)
                || text_input_has_focus(ui.window())
            {
                return false;
            }
            ui.global::<crate::ToolOptionsState>()
                .invoke_cycle_shape_kind(reverse);
        }
        Command::TogglePanel(panel) => toggle_panel(ui, panel),
        Command::ResetLayout => layout::reset(ui, None),
        Command::ResetPanel(panel) => layout::reset(ui, Some(panel)),
        Command::Layer(layer) => return run_layer(ui, layer),
        Command::Scroll(scroll) => return run_scroll(ui, controller, scroll),
        Command::Zoom(zoom) => {
            if !ui.get_has_document() {
                return false;
            }
            match zoom {
                Zoom::In | Zoom::Out => ui.invoke_zoom_step(
                    ui.get_canvas_width() / 2.,
                    ui.get_canvas_height() / 2.,
                    zoom == Zoom::In,
                ),
                Zoom::Window => ui.invoke_fit_canvas(),
                Zoom::Selection => ui.invoke_zoom_to_selection(),
                Zoom::Actual => ui.invoke_action(4),
            }
        }
    }
    true
}

fn run_scroll(ui: &AppWindow, controller: &SharedController, scroll: Scroll) -> bool {
    if !ui.get_has_document() {
        return false;
    }
    let w = f64::from(ui.get_canvas_width());
    let h = f64::from(ui.get_canvas_height());
    crate::update(&ui.as_weak(), controller, |c| {
        let anchor = match scroll {
            Scroll::Up => return c.pan(0., 0.9 * h),
            Scroll::Down => return c.pan(0., -0.9 * h),
            Scroll::Left => return c.pan(0.9 * w, 0.),
            Scroll::Right => return c.pan(-0.9 * w, 0.),
            Scroll::TopLeft => ScrollAnchor::TopLeft,
            Scroll::BottomRight => ScrollAnchor::BottomRight,
            Scroll::TopLeftToCenter => ScrollAnchor::TopLeftToCenter,
            Scroll::BottomRightToCenter => ScrollAnchor::BottomRightToCenter,
        };
        c.scroll_to(anchor, w, h)
    });
    true
}

fn run_tool(
    ui: &AppWindow,
    cycle: &Cell<Option<ToolCycle>>,
    letter: char,
    reverse: bool,
    now: Instant,
) -> bool {
    if !ui.get_has_document() {
        return false;
    }
    let group = implemented_group(letter);
    let active = ToolId::from_key(ui.get_selected_tool().as_str());
    let Some((tool, press)) = cycle_tool(&group, cycle.get(), active, letter, reverse, now) else {
        // An unavailable tool letter still breaks a sequence of repeated letters.
        cycle.set(None);
        return false;
    };
    cycle.set(Some(press));
    ui.invoke_choose_tool(tool.key().into());
    true
}

fn run_layer(ui: &AppWindow, command: LayerCommand) -> bool {
    if !ui.get_has_document() {
        return false;
    }
    match command {
        LayerCommand::Add if ui.get_layers_can_add() => ui.invoke_layer_add(),
        LayerCommand::Delete if ui.get_layers_can_delete() => ui.invoke_layer_delete(),
        LayerCommand::Duplicate if ui.get_layers_can_add() => ui.invoke_layer_duplicate(),
        LayerCommand::MergeDown if ui.get_layers_can_merge() => ui.invoke_layer_merge(),
        LayerCommand::SelectTop if ui.get_layers_can_up() => ui.invoke_layer_select_top(),
        LayerCommand::SelectBottom if ui.get_layers_can_down() => ui.invoke_layer_select_bottom(),
        LayerCommand::MoveTop if ui.get_layers_can_up() => ui.invoke_layer_move_top(),
        LayerCommand::MoveBottom if ui.get_layers_can_down() => ui.invoke_layer_move_bottom(),
        LayerCommand::MoveUp if ui.get_layers_can_up() => ui.invoke_layer_up(),
        LayerCommand::MoveDown if ui.get_layers_can_down() => ui.invoke_layer_down(),
        LayerCommand::Properties => ui.invoke_show_layer_properties(),
        LayerCommand::ToggleVisibility | LayerCommand::SelectAbove | LayerCommand::SelectBelow => {
            return navigate_layer(ui, command);
        }
        _ => return false,
    }
    true
}

fn navigate_layer(ui: &AppWindow, command: LayerCommand) -> bool {
    let Some(row) = ui.get_layers_rows().iter().find(|row| row.selected) else {
        return false;
    };
    match command {
        LayerCommand::ToggleVisibility => ui.invoke_layer_visible(row.index, !row.visible),
        LayerCommand::SelectAbove if ui.get_layers_can_up() => {
            ui.invoke_layer_select(row.index + 1)
        }
        LayerCommand::SelectBelow if ui.get_layers_can_down() => {
            ui.invoke_layer_select(row.index - 1)
        }
        _ => return false,
    }
    true
}

fn toggle_panel(ui: &AppWindow, panel: Panel) {
    match panel {
        Panel::Tools => {
            if ui.get_tools_visible() {
                ui.invoke_close_tools();
            } else {
                ui.invoke_show_tools();
            }
        }
        Panel::History => {
            if ui.get_history_visible() {
                ui.invoke_close_history();
            } else {
                ui.invoke_show_history();
            }
        }
        Panel::Layers => {
            if ui.get_layers_visible() {
                ui.invoke_close_layers();
            } else {
                ui.invoke_show_layers();
            }
        }
        Panel::Colors => {
            if ui.get_colors_visible() {
                ui.invoke_close_colors();
            } else {
                ui.invoke_show_colors();
            }
        }
    }
}
