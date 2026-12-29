use hoshi_core::GradientKind;
use hoshi_desktop::{AppWindow, SharedController, ToolsText, Translations, create_app};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

fn live_gradient() -> (AppWindow, SharedController) {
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
    (ui, state)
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
