use hoshi_core::Color;
use hoshi_desktop::{
    AppWindow, EffectDialogState, SharedController, create_app, refresh_workspace,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{PointerEventButton, WindowEvent},
};

const GRAY: Color = Color::rgba(128, 128, 128, 255);

fn open() -> (AppWindow, SharedController) {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    state.borrow_mut().new_image(4, 4, 96., GRAY).unwrap();
    refresh_workspace(&ui, &state);
    ui.window().set_size(slint::LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    assert!(ui.invoke_shortcut("m".into(), true, true, false, false));
    ui.window().take_snapshot().unwrap();
    (ui, state)
}

#[test]
fn shortcut_opens_luminosity_and_drag_commits_one_curves_entry() {
    let (ui, state) = open();
    let dialog = ui.global::<EffectDialogState>();
    assert!(dialog.get_open_dialog() && dialog.get_has_curves());
    assert_eq!(dialog.get_effect_id(), "adjust.curves");
    assert_eq!(dialog.get_rows().row_data(0).unwrap().value, 0.);
    assert_eq!(dialog.get_curve_handles().row_count(), 2);
    let graph = ElementHandle::find_by_accessible_label(&ui, &dialog.get_curve_label())
        .find(|e| e.accessible_role() == Some(AccessibleRole::Groupbox))
        .unwrap();
    let origin = graph.absolute_position();
    let size = graph.size();
    let midpoint = |output: f32| {
        LogicalPosition::new(
            origin.x + size.width * 128. / 255.,
            origin.y + size.height * (255. - output) / 255.,
        )
    };
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: midpoint(128.),
        button,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: midpoint(200.),
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: midpoint(200.),
        button,
    });
    dialog.invoke_curve_move(128, 50);
    assert_eq!(dialog.get_curve_handles().row_data(1).unwrap().y, 200);
    let preview = state.borrow().document().composite(true);
    assert_eq!(preview, vec![Color::rgba(200, 200, 200, 255); 16]);
    assert_eq!(state.borrow().document().composite(false), vec![GRAY; 16]);
    assert_eq!(state.borrow().document().undo_len(), 0);
    dialog.invoke_apply();
    assert_eq!(state.borrow().document().composite(false), preview);
    assert_eq!(state.borrow().document().undo_len(), 1);
    let position = state.borrow().history_position();
    assert_eq!(
        ui.get_history_rows().row_data(position).unwrap().label,
        "Curves"
    );
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Curves");
}

#[test]
fn rgb_edits_only_red_and_cancel_restores_the_layer() {
    let (ui, state) = open();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_edit_param(0, 1.);
    ui.window().take_snapshot().unwrap();
    assert!(dialog.get_rows().iter().skip(2).all(|row| row.ticked));
    for i in 0..3 {
        dialog.invoke_curve_channel(i, false);
    }
    dialog.invoke_curve_press(128, 180, false);
    assert_eq!(dialog.get_curve_handles().row_count(), 0);
    assert_eq!(state.borrow().document().composite(true), vec![GRAY; 16]);
    dialog.invoke_curve_channel(0, true);
    dialog.invoke_curve_press(128, 200, false);
    dialog.invoke_curve_release();
    assert_eq!(
        state.borrow().document().composite(true),
        vec![Color::rgba(200, 128, 128, 255); 16]
    );
    dialog.invoke_cancel();
    assert!(!state.borrow().has_effect_preview());
    assert_eq!(state.borrow().document().composite(true), vec![GRAY; 16]);
    assert_eq!(state.borrow().document().undo_len(), 0);
}
