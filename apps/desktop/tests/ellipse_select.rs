use hoshi_controller::{Color, Controller, Tool};
use hoshi_core::geometry::{Frame, Point};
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
fn ellipse_button_and_canvas_drags_replace_add_subtract_and_deselect() {
    let (ui, state) = app();
    let text = ui.global::<Translations>();
    let tools = ui.global::<ToolsText>();
    let button = ElementHandle::find_by_accessible_label(&ui, &tools.get_ellipse_select())
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    button.mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().tool(), Tool::EllipseSelect);
    assert_eq!(button.accessible_checked(), Some(true));
    assert_eq!(text.get_hint_ellipse_select(), "S");
    ui.invoke_close_tools();
    ui.window().take_snapshot().unwrap();

    let mut expected = Controller::new(180, 120).unwrap();
    for (left, right, modifier, mode) in [
        (40., 100., None, SelectionMode::Replace),
        (70., 130., Some(Key::Control), SelectionMode::Add),
        (20., 80., Some(Key::Alt), SelectionMode::Subtract),
    ] {
        drag(&ui, left, right, modifier);
        let ellipse = SelectionArea::Ellipse(Frame {
            center: Point::new(f64::from(left + right) / 2., 50.),
            width: f64::from(right - left),
            height: 40.,
            angle_degrees: 0.,
            flip_horizontal: false,
            flip_vertical: false,
        });
        expected.select(ellipse, mode).unwrap();
        assert_eq!(
            state.borrow().selection_contours(),
            expected.selection_contours()
        );
        let row = ui
            .get_history_rows()
            .row_data(state.borrow().history_position())
            .unwrap();
        assert_eq!(row.label, tools.get_ellipse_select());
    }

    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Return.into(),
    });
    assert!(!ui.get_has_selection());
    assert_eq!(state.borrow().selection_bounds(), None);
}
