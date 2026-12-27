use hoshi_controller::{Color, Tool};
use hoshi_core::{HistoryLabel, SelectionArea, SelectionMode};
use hoshi_desktop::{
    AppWindow, ControlKind, SharedController, ToolsText, create_app, refresh_workspace,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use slint::platform::{PointerEventButton, WindowEvent};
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
        .new_image(180, 120, 96., Color::rgba(20, 80, 180, 255))
        .unwrap();
    refresh_workspace(&ui, &state);
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    (ui, state)
}

fn select_rectangle(ui: &AppWindow, state: &SharedController) {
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
    refresh_workspace(ui, state);
}

#[test]
fn button_selects_move_selection_and_handles_require_a_selection() {
    let (ui, state) = app();
    let label = ui.global::<ToolsText>().get_move_selection();
    ElementHandle::find_by_accessible_label(&ui, &label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().tool(), Tool::MoveSelection);
    assert_eq!(ui.get_control_points().row_count(), 0);

    select_rectangle(&ui, &state);
    let points = ui.get_control_points();
    assert_eq!(points.row_count(), 9);
    assert_eq!(
        points
            .iter()
            .filter(|p| p.kind == ControlKind::Resize)
            .count(),
        8
    );
    assert_eq!(
        points
            .iter()
            .filter(|p| p.kind == ControlKind::Pivot)
            .count(),
        1
    );
    ui.hide().unwrap();
}

#[test]
fn repeated_m_cycles_between_both_move_tools() {
    let (ui, state) = app();
    for expected in [Tool::MovePixels, Tool::MoveSelection, Tool::MovePixels] {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: "m".into() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: "m".into() });
        assert_eq!(state.borrow().tool(), expected);
    }
    ui.hide().unwrap();
}

#[test]
fn canvas_drag_moves_only_the_outline_in_one_history_step() {
    let (ui, state) = app();
    select_rectangle(&ui, &state);
    ui.invoke_choose_tool("move-selection".into());
    ui.invoke_close_tools();
    ui.window().take_snapshot().unwrap();
    let before = state.borrow().document().layers()[0].pixels().clone();
    let history = state.borrow().history_position();
    let point = |x: f32, y: f32| {
        LogicalPosition::new(
            ui.get_canvas_left() + ui.get_offset_x() + x * ui.get_zoom(),
            ui.get_canvas_top() + ui.get_offset_y() + y * ui.get_zoom(),
        )
    };
    let button = PointerEventButton::Left;
    let start = point(40., 40.);
    let end = point(60., 50.);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: start });
    assert_eq!(ui.get_edit_cursor(), 1);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: start,
        button,
    });
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: end });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: end,
        button,
    });

    {
        let state = state.borrow();
        assert_eq!(state.selection_bounds(), Some((40, 30, 140, 100)));
        assert_eq!(state.history_position(), history + 1);
        assert_eq!(
            state.history_steps()[history + 1].label,
            HistoryLabel::MoveSelection
        );
        assert_eq!(state.document().layers()[0].pixels(), &before);
    }
    assert_eq!(
        ui.get_history_rows().row_data(history + 1).unwrap().label,
        "Move Selection"
    );

    ui.invoke_action(0);
    assert!(ui.get_can_redo());
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: start,
        button,
    });
    assert!(!ui.get_can_redo());
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: start,
        button,
    });
    ui.hide().unwrap();
}
