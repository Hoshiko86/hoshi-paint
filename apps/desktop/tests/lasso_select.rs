use hoshi_controller::{Color, Controller, Tool};
use hoshi_core::geometry::Point;
use hoshi_core::{SelectionArea, SelectionMode};
use hoshi_desktop::{
    AppWindow, SharedController, ToolsText, Translations, create_app, refresh_workspace,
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

fn drag(ui: &AppWindow, vertices: [Point; 3], modifier: Option<Key>) {
    let [start, middle, end] = vertices.map(|point| {
        LogicalPosition::new(
            ui.get_canvas_left() + ui.get_offset_x() + point.x as f32 * ui.get_zoom(),
            ui.get_canvas_top() + ui.get_offset_y() + point.y as f32 * ui.get_zoom(),
        )
    });
    if let Some(key) = modifier {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    }
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: start,
        button,
    });
    for position in [middle, end] {
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
    }
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: end,
        button,
    });
    if let Some(key) = modifier {
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    }
}

#[test]
fn lasso_button_and_freehand_drags_replace_add_and_subtract() {
    let (ui, state) = app();
    let text = ui.global::<Translations>();
    let tools = ui.global::<ToolsText>();
    let button = ElementHandle::find_by_accessible_label(&ui, &tools.get_lasso_select())
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    button.mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().tool(), Tool::LassoSelect);
    assert_eq!(button.accessible_checked(), Some(true));
    assert_eq!(text.get_hint_lasso_select(), "S");
    ui.invoke_close_tools();
    ui.window().take_snapshot().unwrap();

    let mut expected = Controller::new(180, 120).unwrap();
    for (left, modifier, mode) in [
        (40., None, SelectionMode::Replace),
        (70., Some(Key::Control), SelectionMode::Add),
        (20., Some(Key::Alt), SelectionMode::Subtract),
    ] {
        let vertices = [
            Point::new(left, 30.),
            Point::new(left + 60., 30.),
            Point::new(left, 70.),
        ];
        let previous = state.borrow().history_position();
        drag(&ui, vertices, modifier);
        expected
            .select(SelectionArea::Lasso(&vertices), mode)
            .unwrap();
        assert_eq!(
            state.borrow().selection_contours(),
            expected.selection_contours()
        );
        assert_eq!(state.borrow().history_position(), previous + 1);
        let row = ui
            .get_history_rows()
            .row_data(state.borrow().history_position())
            .unwrap();
        assert_eq!(row.label, tools.get_lasso_select());
    }
}
