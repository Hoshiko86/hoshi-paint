//! Layer-property drafts stay in the modal until one controller command applies them.
use crate::{AppWindow, LayerPropertiesState, LayersWindow, SharedController, update};
use slint::ComponentHandle;
use std::{cell::Cell, rc::Rc};

/// Registers the modal and the floating host's Properties forwarder.
pub(super) fn bind(ui: &AppWindow, state: SharedController, window: &LayersWindow) {
    let target = Rc::new(Cell::new(None::<(u32, usize)>));
    bind_open(ui, state.clone(), target.clone());
    bind_apply(ui, state, target.clone());
    let (main, selected) = (ui.as_weak(), target);
    ui.on_cancel_layer_properties(move || {
        selected.set(None);
        if let Some(ui) = main.upgrade() {
            ui.global::<LayerPropertiesState>()
                .set_layer_properties_open(false);
        }
    });
    let main = ui.as_weak();
    window.on_show_properties(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_show_layer_properties();
        }
    });
}

fn bind_open(ui: &AppWindow, state: SharedController, target: Rc<Cell<Option<(u32, usize)>>>) {
    let (main, controller, selected) = (ui.as_weak(), state, target);
    ui.on_show_layer_properties(move || {
        let Some(ui) = main.upgrade() else {
            return;
        };
        if !ui.get_has_document() || ui.get_modal_visible() {
            return;
        }
        let mut ended = false;
        update(&main, &controller, |c| {
            c.pointer_up()?;
            ended = true;
            Ok(())
        });
        if !ended {
            return;
        }
        let draft = {
            let c = controller.borrow();
            let Some(tab) = c.active_tab() else {
                return;
            };
            let document = tab.controller.document();
            let index = document.selected_layer();
            let Some(layer) = document.layers().get(index) else {
                return;
            };
            (
                tab.id,
                index,
                layer.name().to_owned(),
                layer.visible(),
                layer.opacity(),
            )
        };
        ui.invoke_clear_navigation_state();
        selected.set(Some((draft.0, draft.1)));
        let properties = ui.global::<LayerPropertiesState>();
        properties.set_layer_properties_name(draft.2.into());
        properties.set_layer_properties_visible(draft.3);
        properties.set_layer_properties_opacity(i32::from(draft.4));
        properties.set_layer_properties_open(true);
    });
}
fn bind_apply(ui: &AppWindow, state: SharedController, target: Rc<Cell<Option<(u32, usize)>>>) {
    let (main, controller, selected) = (ui.as_weak(), state, target);
    ui.on_apply_layer_properties(move || {
        let Some(ui) = main.upgrade() else {
            return;
        };
        let properties = ui.global::<LayerPropertiesState>();
        if !properties.get_layer_properties_open() {
            return;
        }
        let Ok(opacity) = u8::try_from(properties.get_layer_properties_opacity()) else {
            return;
        };
        let Some((id, index)) = selected.take() else {
            return;
        };
        let visible = properties.get_layer_properties_visible();
        properties.set_layer_properties_open(false);
        if !ui.get_has_document() {
            return;
        }
        let matches = {
            let c = controller.borrow();
            c.active_tab().is_some_and(|tab| {
                tab.id == id && tab.controller.document().selected_layer() == index
            })
        };
        if matches {
            update(&main, &controller, |c| {
                c.set_layer_properties(index, visible, opacity)
            });
        }
    });
}
