use hoshi_controller::{Color, Tool};
use hoshi_desktop::{
    AppWindow, SharedController, ToolOptionsState, ToolsText, Translations, create_app,
    refresh_workspace,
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
    ui.window().set_size(LogicalSize::new(1600., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    (ui, state)
}

fn stroke(ui: &AppWindow, x: f32, end: f32) {
    let point = |x| {
        LogicalPosition::new(
            ui.get_canvas_left() + ui.get_offset_x() + x * ui.get_zoom(),
            ui.get_canvas_top() + ui.get_offset_y() + 60. * ui.get_zoom(),
        )
    };
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: point(x),
        button,
    });
    if x != end {
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: point(end),
        });
    }
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: point(end),
        button,
    });
}

#[test]
fn button_and_l_select_clone_stamp() {
    let (ui, state) = app();
    let text = ui.global::<ToolsText>();
    let button = ElementHandle::find_by_accessible_label(&ui, &text.get_clone_stamp())
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    button.mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().tool(), Tool::CloneStamp);
    assert_eq!(button.accessible_checked(), Some(true));
    assert_eq!(text.get_hint_clone_stamp(), "L");

    ui.invoke_choose_tool("pencil".into());
    assert_eq!(button.accessible_checked(), Some(false));
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "l".into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "l".into() });
    assert_eq!(state.borrow().tool(), Tool::CloneStamp);
    assert_eq!(button.accessible_checked(), Some(true));
}

#[test]
fn control_click_sets_source_and_drag_copies_pixels_in_one_history_step() {
    let (ui, state) = app();
    ui.invoke_close_tools();
    ui.invoke_choose_tool("pencil".into());
    ui.window().take_snapshot().unwrap();
    stroke(&ui, 40., 60.);
    state
        .borrow_mut()
        .set_primary_color(Color::rgba(20, 90, 150, 255))
        .unwrap();
    ui.invoke_choose_tool("clone-stamp".into());
    ui.global::<ToolOptionsState>().invoke_edit_brush_width(3.);
    ui.global::<ToolOptionsState>()
        .invoke_toggle_shape_antialiasing(false);
    let before = state.borrow().history_position();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    assert_eq!(ui.get_selection_image().size().width, 0);
    stroke(&ui, 40., 40.);
    assert!(ui.get_selection_image().size().width > 0);
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    assert_eq!(state.borrow().history_position(), before);
    stroke(&ui, 100., 120.);
    let controller = state.borrow();
    let pixels = controller.document().layers()[0].pixels();
    for x in 40..=60 {
        assert_ne!(pixels.get(x, 60), Color::TRANSPARENT);
        assert_eq!(pixels.get(x + 60, 60), pixels.get(x, 60));
    }
    assert_eq!(controller.history_position(), before + 1);
    assert_eq!(
        ui.get_history_rows().row_data(before + 1).unwrap().label,
        "Clone Stamp"
    );
}

#[test]
fn brush_options_exclude_fill_in_the_bar_and_overflow() {
    let (ui, _) = app();
    ui.invoke_choose_tool("clone-stamp".into());
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<Translations>();
    let tools = ui.global::<ToolsText>();
    let check_options = || {
        for (label, role) in [
            (tools.get_brush_hardness(), AccessibleRole::TextInput),
            (tools.get_brush_spacing(), AccessibleRole::TextInput),
            (text.get_path_smoothing(), AccessibleRole::Checkbox),
        ] {
            assert!(
                ElementHandle::find_by_accessible_label(&ui, &label)
                    .any(|element| element.accessible_role() == Some(role)),
                "{label}"
            );
        }
        assert!(
            ElementHandle::find_by_accessible_label(&ui, &tools.get_brush_fill())
                .next()
                .is_none()
        );
    };
    assert!(
        ElementHandle::find_by_accessible_label(&ui, &tools.get_brush_width())
            .any(|element| element.accessible_value().is_some())
    );
    assert!(
        ElementHandle::find_by_accessible_label(&ui, &text.get_antialiasing())
            .any(|element| element.accessible_role() == Some(AccessibleRole::Checkbox))
    );
    check_options();
    ui.window().set_size(LogicalSize::new(650., 850.));
    ui.window().take_snapshot().unwrap();
    ElementHandle::find_by_accessible_label(&ui, &text.get_more_options())
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    check_options();
}
