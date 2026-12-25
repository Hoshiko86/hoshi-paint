//! Present exact integer bounds without passing coordinates through UI floats.
use crate::{AppWindow, SharedController, ToolOptionsState, update, workspace::Workspace};
use hoshi_controller::BoundsField;
use slint::ComponentHandle;

pub(super) fn refresh(ui: &AppWindow, state: &Workspace) {
    let options = ui.global::<ToolOptionsState>();
    let shape = state
        .active()
        .and_then(|active| active.document().active_shape());
    options.set_shape_x_text(shape.map(|s| s.x.to_string()).unwrap_or_default().into());
    options.set_shape_y_text(shape.map(|s| s.y.to_string()).unwrap_or_default().into());
    options.set_shape_width_text(
        shape
            .map(|s| s.width.to_string())
            .unwrap_or_default()
            .into(),
    );
    options.set_shape_height_text(
        shape
            .map(|s| s.height.to_string())
            .unwrap_or_default()
            .into(),
    );
}
pub(super) fn bind(ui: &AppWindow, controller: SharedController) {
    let options = ui.global::<ToolOptionsState>();
    let (weak, state) = (ui.as_weak(), controller.clone());
    options.on_bounds_lock_changed(move |enabled| {
        update(&weak, &state, |c| {
            c.set_numeric_aspect_lock(enabled);
            Ok(())
        });
    });
    let weak = ui.as_weak();
    options.on_edit_shape_bound(move |field, value, locked| {
        if controller
            .borrow()
            .active()
            .and_then(|active| active.document().active_shape())
            .is_none()
        {
            return;
        }
        let field = match field {
            0 => BoundsField::X,
            1 => BoundsField::Y,
            2 => BoundsField::Width,
            3 => BoundsField::Height,
            _ => return,
        };
        let value = value.trim().parse::<i64>();
        let invalid = if let Ok(value) = value {
            let mut invalid = false;
            update(&weak, &controller, |c| {
                let result = c.edit_shape_bound(field, value, locked);
                invalid = result.is_err();
                result
            });
            invalid
        } else {
            true
        };
        if invalid && let Some(ui) = weak.upgrade() {
            let key = match field {
                BoundsField::X | BoundsField::Y => "bounds_error_position",
                BoundsField::Width | BoundsField::Height => "bounds_error_size",
            };
            let message = controller.borrow().text().text(key).to_owned();
            ui.set_status(message.into());
        }
    });
}
