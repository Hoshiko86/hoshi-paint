use hoshi_controller::{Color, Tool};
use hoshi_core::{HistoryLabel, Resampling, SelectionArea, SelectionMode};
use hoshi_desktop::{
    AppWindow, DialogsText, SharedController, ToolOptionsState, ToolsText, Translations,
    create_app, refresh_workspace,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model, SharedString};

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
        .new_image(180, 120, 96., Color::rgba(20, 80, 180, 255))
        .unwrap();
    refresh_workspace(&ui, &state);
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    (ui, state)
}

fn control(ui: &AppWindow, label: &str, role: AccessibleRole) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|element| element.accessible_role() == Some(role))
}

fn key(ui: &AppWindow, text: SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn canvas_position(ui: &AppWindow, x: f32, y: f32) -> LogicalPosition {
    LogicalPosition::new(
        ui.get_canvas_left() + ui.get_offset_x() + x * ui.get_zoom(),
        ui.get_canvas_top() + ui.get_offset_y() + y * ui.get_zoom(),
    )
}

fn drag(ui: &AppWindow, from: LogicalPosition, to: LogicalPosition, button: PointerEventButton) {
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: from,
        button,
    });
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: to });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: to,
        button,
    });
}

fn start_move(ui: &AppWindow) {
    let text = ui.global::<ToolsText>();
    control(ui, &text.get_move_pixels(), AccessibleRole::Button)
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.invoke_close_tools();
    ui.window().take_snapshot().unwrap();
}

fn translate(ui: &AppWindow) {
    drag(
        ui,
        canvas_position(ui, 40., 40.),
        canvas_position(ui, 60., 50.),
        PointerEventButton::Left,
    );
}

fn assert_history(
    ui: &AppWindow,
    state: &SharedController,
    label: HistoryLabel,
    text: SharedString,
) {
    let state = state.borrow();
    let position = state.history_position();
    assert_eq!(state.history_steps()[position].label, label);
    assert_eq!(
        ui.get_history_rows().row_data(position).unwrap().label,
        text
    );
}

#[test]
fn tool_options_handles_and_finish_follow_move_pixels() {
    let (ui, state) = app();
    let labels = ui.global::<Translations>();
    let resampling = labels.get_resampling_label();
    let finish = labels.get_finish_pixels();
    assert!(control(&ui, &resampling, AccessibleRole::Combobox).is_none());

    start_move(&ui);
    assert_eq!(state.borrow().tool(), Tool::MovePixels);
    assert_eq!(ui.get_control_points().row_count(), 9);
    let position = canvas_position(&ui, 40., 40.);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    assert_eq!(ui.get_edit_cursor(), 1);
    assert_eq!(
        control(&ui, &resampling, AccessibleRole::Combobox)
            .unwrap()
            .accessible_value()
            .unwrap(),
        ui.global::<DialogsText>().get_resample_bicubic()
    );
    assert_eq!(
        control(&ui, &finish, AccessibleRole::Button)
            .unwrap()
            .accessible_enabled(),
        Some(false)
    );

    let before = state.borrow().composite();
    translate(&ui);
    assert!(state.borrow().composite() != before);
    assert!(ui.get_has_floating());
    assert!(ui.get_can_undo());
    assert_history(&ui, &state, HistoryLabel::MovePixels, "Move Pixels".into());
    key(&ui, Key::Escape.into());
    assert!(!ui.get_has_floating());
    assert_history(
        &ui,
        &state,
        HistoryLabel::FinishPixels,
        "Finish Pixels".into(),
    );

    ui.invoke_action(0);
    assert!(ui.get_has_floating());
    assert!(ui.get_can_redo());
    assert_history(&ui, &state, HistoryLabel::MovePixels, "Move Pixels".into());
    ui.invoke_action(1);
    assert!(!ui.get_has_floating());
    assert_history(
        &ui,
        &state,
        HistoryLabel::FinishPixels,
        "Finish Pixels".into(),
    );

    translate(&ui);
    let button = control(&ui, &finish, AccessibleRole::Button).unwrap();
    assert_eq!(button.accessible_enabled(), Some(true));
    button.mock_single_click(PointerEventButton::Left);
    assert!(!ui.get_has_floating());
    assert_history(
        &ui,
        &state,
        HistoryLabel::FinishPixels,
        "Finish Pixels".into(),
    );

    translate(&ui);
    ui.invoke_choose_tool("paintbrush".into());
    assert!(!ui.get_has_floating());
    assert_eq!(ui.get_control_points().row_count(), 0);
    assert_eq!(ui.get_edit_cursor(), 0);
    assert_history(
        &ui,
        &state,
        HistoryLabel::FinishPixels,
        "Finish Pixels".into(),
    );
    assert!(control(&ui, &resampling, AccessibleRole::Combobox).is_none());
    assert!(control(&ui, &finish, AccessibleRole::Button).is_none());

    key(&ui, "m".into());
    assert_eq!(state.borrow().tool(), Tool::MovePixels);
    assert!(control(&ui, &resampling, AccessibleRole::Combobox).is_some());

    // Enter finishes the pixels, then deselects as its own step (Paint.NET).
    translate(&ui);
    assert!(ui.get_has_selection());
    key(&ui, Key::Return.into());
    assert!(!ui.get_has_floating());
    assert!(!ui.get_has_selection());
    assert_history(&ui, &state, HistoryLabel::DeselectAll, "Deselect".into());
    ui.invoke_action(0);
    assert!(ui.get_has_selection());
    assert_history(
        &ui,
        &state,
        HistoryLabel::FinishPixels,
        "Finish Pixels".into(),
    );
    ui.hide().unwrap();
}

#[test]
fn copy_rotate_resize_and_resample_use_the_canvas_and_shared_settings() {
    let (ui, state) = app();
    state
        .borrow_mut()
        .new_image(180, 120, 96., Color::TRANSPARENT)
        .unwrap();
    refresh_workspace(&ui, &state);
    ui.invoke_close_tools();
    ui.invoke_choose_tool("paintbrush".into());
    ui.global::<ToolOptionsState>().invoke_edit_brush_width(12.);
    drag(
        &ui,
        canvas_position(&ui, 26., 26.),
        canvas_position(&ui, 55., 45.),
        PointerEventButton::Left,
    );
    ui.invoke_show_tools();
    ui.window().take_snapshot().unwrap();
    state
        .borrow_mut()
        .select(
            SelectionArea::Rectangle {
                x: 20.,
                y: 20.,
                width: 100.,
                height: 70.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
    refresh_workspace(&ui, &state);
    start_move(&ui);
    let initial_history = state.borrow().history_position();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    translate(&ui);
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    assert_eq!(state.borrow().document().sampler(true).pixel(26, 26).a, 255);
    assert_eq!(
        state.borrow().document().floating_bounds(),
        Some((40, 30, 100, 70))
    );
    assert_eq!(state.borrow().history_position(), initial_history + 1);

    let before = state.borrow().composite();
    drag(
        &ui,
        canvas_position(&ui, 130., 55.),
        canvas_position(&ui, 116., 100.),
        PointerEventButton::Right,
    );
    assert!(state.borrow().composite() != before);
    assert_eq!(state.borrow().history_position(), initial_history + 2);

    let corner = ui.get_control_points().row_data(4).unwrap();
    let from = LogicalPosition::new(
        ui.get_canvas_left() + corner.x,
        ui.get_canvas_top() + corner.y,
    );
    let before = state.borrow().composite();
    drag(
        &ui,
        from,
        LogicalPosition::new(from.x + 20., from.y + 15.),
        PointerEventButton::Left,
    );
    assert!(state.borrow().composite() != before);
    assert_eq!(state.borrow().history_position(), initial_history + 3);

    let before = state.borrow().composite();
    let labels = ui.global::<Translations>();
    control(
        &ui,
        &labels.get_resampling_label(),
        AccessibleRole::Combobox,
    )
    .unwrap()
    .mock_single_click(PointerEventButton::Left);
    for _ in 0..7 {
        key(&ui, Key::DownArrow.into());
    }
    key(&ui, Key::Return.into());
    assert_eq!(
        state.borrow().settings().pixel_resampling,
        Resampling::Nearest
    );
    assert!(state.borrow().composite() != before);
    assert_eq!(state.borrow().history_position(), initial_history + 3);

    let previous = state.borrow().active_id().unwrap();
    state
        .borrow_mut()
        .new_image(180, 120, 96., Color::rgba(0, 0, 0, 0))
        .unwrap();
    refresh_workspace(&ui, &state);
    assert_eq!(
        state.borrow().document().pixel_resampling(),
        Resampling::Nearest
    );
    ui.invoke_activate_document(previous as i32);
    // The shared Nearest setting follows the tab switch.
    assert_eq!(ui.global::<ToolOptionsState>().get_pixel_resampling(), 7);
    ui.hide().unwrap();
}
