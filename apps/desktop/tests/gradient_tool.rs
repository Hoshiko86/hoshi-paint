use hoshi_core::GradientKind;
use hoshi_desktop::{
    AppWindow, ControlKind, SharedController, ToolsText, Translations, create_app,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

fn gradient_app() -> (AppWindow, SharedController) {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.invoke_close_tools();
    ui.invoke_choose_tool("gradient".into());
    ui.window().take_snapshot().unwrap();
    assert!(!state.borrow().active_tab().unwrap().dirty());

    (ui, state)
}

fn draw_gradient(ui: &AppWindow, state: &SharedController) {
    let point = |x| {
        LogicalPosition::new(
            ui.get_canvas_left() + ui.get_offset_x() + x * ui.get_zoom(),
            ui.get_canvas_top() + ui.get_offset_y() + 100. * ui.get_zoom(),
        )
    };
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: point(80.),
        button,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: point(240.),
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: point(240.),
        button,
    });
    ui.window().take_snapshot().unwrap();
    assert!(state.borrow().document().active_gradient().is_some());
    assert!(state.borrow().active_tab().unwrap().dirty());
    assert_eq!(state.borrow().document().undo_len(), 0);
}

fn live_gradient() -> (AppWindow, SharedController) {
    let (ui, state) = gradient_app();
    draw_gradient(&ui, &state);
    (ui, state)
}

#[test]
fn endpoint_nubs_are_visible_only_while_the_gradient_is_live() {
    let (ui, state) = gradient_app();
    assert!(!ui.get_show_transform_handles());

    draw_gradient(&ui, &state);
    assert!(ui.get_show_transform_handles());
    let gradient = state.borrow().document().active_gradient().unwrap();
    let viewport = state.borrow().viewport();
    let points = ui.get_control_points();
    assert_eq!(points.row_count(), 2);
    for (nub, endpoint) in points.iter().zip([gradient.start, gradient.end]) {
        assert_eq!(nub.kind, ControlKind::Nub);
        let (x, y) = viewport.to_logical(endpoint.x, endpoint.y);
        assert!((f64::from(nub.x) - x).abs() < 0.001);
        assert!((f64::from(nub.y) - y).abs() < 0.001);
    }

    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Return.into(),
    });
    assert!(state.borrow().document().active_gradient().is_none());
    assert!(!ui.get_show_transform_handles());
    assert_eq!(ui.get_control_points().row_count(), 0);
}

#[test]
fn cancel_restores_the_canvas_and_preserves_history() {
    let (ui, state) = gradient_app();
    let original = ui.get_canvas_image().to_rgba8().unwrap();
    let rows = ui.get_history_rows().row_count();
    draw_gradient(&ui, &state);
    assert_ne!(
        ui.get_canvas_image().to_rgba8().unwrap().as_bytes(),
        original.as_bytes()
    );

    ui.invoke_action(3);
    assert!(state.borrow().document().active_gradient().is_none());
    assert_eq!(
        ui.get_canvas_image().to_rgba8().unwrap().as_bytes(),
        original.as_bytes()
    );
    assert_eq!(state.borrow().document().undo_len(), 0);
    assert_eq!(ui.get_history_rows().row_count(), rows);
}

#[test]
fn escape_commits_the_live_gradient_once() {
    let (ui, state) = live_gradient();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    assert!(state.borrow().document().active_gradient().is_none());
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(ui.get_history_rows().row_data(1).unwrap().label, "Gradient");
}

#[test]
fn finish_commits_the_live_gradient_in_one_history_entry() {
    let (ui, state) = live_gradient();
    let before = state.borrow().document().active_gradient().unwrap();
    let diamond = ui.global::<ToolsText>().get_gradient_diamond();
    ElementHandle::find_by_accessible_label(&ui, &diamond)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    let after = state.borrow().document().active_gradient().unwrap();
    assert_eq!(after.kind, GradientKind::Diamond);
    assert_eq!((after.start, after.end), (before.start, before.end));
    assert_eq!(state.borrow().document().undo_len(), 0);

    let label = ui.global::<Translations>().get_finish_shape();
    let finish = ElementHandle::find_by_accessible_label(&ui, &label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    finish.mock_single_click(PointerEventButton::Left);
    assert!(state.borrow().document().active_gradient().is_none());
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(ui.get_history_rows().row_data(1).unwrap().label, "Gradient");
}

#[test]
fn closing_the_tab_prompts_for_the_live_gradient() {
    let (ui, state) = live_gradient();
    let id = state.borrow().active_id().unwrap();
    ui.invoke_close_document(i32::try_from(id).unwrap());
    assert!(ui.get_file_prompt_visible());
    ui.invoke_file_prompt_response(2);
    assert!(!ui.get_file_prompt_visible());
    assert_eq!(state.borrow().active_id(), Some(id));
    assert!(state.borrow().document().active_gradient().is_some());
}
