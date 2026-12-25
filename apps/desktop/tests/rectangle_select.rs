use hoshi_controller::{Color, Tool};
use hoshi_desktop::{
    AppWindow, SelectModeChoice, SharedController, ToolOptionsState, ToolsText, Translations,
    create_app, refresh_workspace,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

fn app() -> (AppWindow, SharedController) {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    state
        .borrow_mut()
        .new_image(180, 120, 96., Color::TRANSPARENT)
        .unwrap();
    refresh_workspace(&ui, &state);
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    (ui, state)
}

#[test]
fn repeated_s_cycles_through_rectangle_lasso_and_ellipse_select() {
    let (ui, state) = app();
    let text = ui.global::<Translations>();
    let tools = ui.global::<ToolsText>();
    let button = ElementHandle::find_by_accessible_label(&ui, &tools.get_rectangle_select())
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    button.mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().tool(), Tool::RectangleSelect);
    assert_eq!(text.get_hint_rectangle_select(), "S");

    ui.invoke_choose_tool("paintbrush".into());
    assert_eq!(button.accessible_checked(), Some(false));
    let lasso = ElementHandle::find_by_accessible_label(&ui, &tools.get_lasso_select())
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    let ellipse = ElementHandle::find_by_accessible_label(&ui, &tools.get_ellipse_select())
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    for tool in [
        Tool::RectangleSelect,
        Tool::LassoSelect,
        Tool::EllipseSelect,
    ] {
        assert!(ui.invoke_shortcut("s".into(), false, false, false, false));
        assert_eq!(state.borrow().tool(), tool);
        assert_eq!(
            button.accessible_checked(),
            Some(tool == Tool::RectangleSelect)
        );
        assert_eq!(lasso.accessible_checked(), Some(tool == Tool::LassoSelect));
        assert_eq!(
            ellipse.accessible_checked(),
            Some(tool == Tool::EllipseSelect)
        );
    }
}

fn drag(ui: &AppWindow, left: f32, right: f32, modifier: Option<Key>) {
    let point = |x: f32, y: f32| {
        LogicalPosition::new(
            ui.get_canvas_left() + ui.get_offset_x() + x * ui.get_zoom(),
            ui.get_canvas_top() + ui.get_offset_y() + y * ui.get_zoom(),
        )
    };
    if let Some(key) = modifier {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    }
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: point(left, 30.),
        button,
    });
    let position = point(right, 70.);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    if let Some(key) = modifier {
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    }
}

#[test]
fn canvas_drags_replace_add_and_subtract_then_enter_deselects() {
    let (ui, state) = app();
    ui.invoke_close_tools();
    ui.invoke_choose_tool("rectangle-select".into());
    ui.window().take_snapshot().unwrap();

    drag(&ui, 40., 80., None);
    assert_eq!(state.borrow().selection_bounds(), Some((40, 30, 80, 70)));
    let row = ui
        .get_history_rows()
        .row_data(state.borrow().history_position())
        .unwrap();
    assert_eq!(row.label, ui.global::<ToolsText>().get_rectangle_select());

    drag(&ui, 60., 110., Some(Key::Control));
    assert_eq!(state.borrow().selection_bounds(), Some((40, 30, 110, 70)));
    drag(&ui, 20., 50., Some(Key::Alt));
    assert_eq!(state.borrow().selection_bounds(), Some((50, 30, 110, 70)));

    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Return.into(),
    });
    assert!(!ui.get_has_selection());
    assert_eq!(state.borrow().selection_bounds(), None);
}

#[test]
fn fixed_size_drag_uses_the_requested_pixel_dimensions() {
    let (ui, state) = app();
    ui.invoke_close_tools();
    ui.invoke_choose_tool("rectangle-select".into());
    ui.global::<ToolOptionsState>().invoke_edit_select(
        SelectModeChoice::FixedSize,
        "10".into(),
        "5".into(),
    );
    ui.window().take_snapshot().unwrap();

    drag(&ui, 40., 80., None);
    let (left, top, right, bottom) = state.borrow().selection_bounds().unwrap();
    assert_eq!((right - left, bottom - top), (10, 5));
}
