use hoshi_controller::{Color, Tool};
use hoshi_desktop::{AppWindow, ToolOptionsState, create_app, refresh_workspace};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

fn press(ui: &AppWindow) {
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(ui.get_canvas_left() + 30.0, ui.get_canvas_top() + 30.0),
        button: PointerEventButton::Left,
    });
}

fn release(ui: &AppWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

#[test]
fn drawing_tools_preserve_strokes_and_document_color_alpha() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.window().set_size(LogicalSize::new(1120.0, 760.0));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    ui.invoke_close_tools();
    ui.invoke_choose_tool("paintbrush".into());
    assert_eq!(state.borrow().tool(), Tool::Brush);
    ui.global::<ToolOptionsState>().invoke_edit_brush_width(2.5);
    assert_eq!(state.borrow().brush_width(), 2.5);
    assert_eq!(
        ui.global::<ToolOptionsState>().get_stroke_width_pixels(),
        2.5
    );
    let before = state.borrow().composite();
    press(&ui);
    let outside = LogicalPosition::new(-30.0, -30.0);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: outside });
    release(&ui, outside);
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_ne!(state.borrow().composite(), before);
    let painted = state.borrow().composite();
    ui.invoke_action(0);
    assert_eq!(state.borrow().composite(), before);
    ui.invoke_action(1);
    assert_eq!(state.borrow().composite(), painted);

    // PointerExited delivers TouchArea's cancel event during an active stroke.
    press(&ui);
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(ui.get_canvas_left() + 70.0, ui.get_canvas_top() + 70.0),
    });
    ui.window().dispatch_event(WindowEvent::PointerExited);
    assert_eq!(state.borrow().document().undo_len(), 2);
    assert!(!state.borrow().is_dragging());
    assert_ne!(state.borrow().composite(), painted);

    state
        .borrow_mut()
        .new_image(256, 256, 96.0, Color::rgba(80, 120, 160, 255))
        .unwrap();
    refresh_workspace(&ui, &state);
    ui.window().take_snapshot().unwrap();
    ui.invoke_choose_tool("eraser".into());
    assert_eq!(state.borrow().tool(), Tool::Eraser);
    press(&ui);
    release(
        &ui,
        LogicalPosition::new(ui.get_canvas_left() + 30.0, ui.get_canvas_top() + 30.0),
    );
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert!(state.borrow().composite().iter().any(|pixel| pixel.a < 255));

    let sampled = Color::rgba(43, 91, 157, 103);
    state
        .borrow_mut()
        .new_image(256, 256, 96.0, sampled)
        .unwrap();
    refresh_workspace(&ui, &state);
    ui.window().take_snapshot().unwrap();
    ui.invoke_choose_tool("color-picker".into());
    assert_eq!(state.borrow().tool(), Tool::Eyedropper);
    press(&ui);
    release(
        &ui,
        LogicalPosition::new(ui.get_canvas_left() + 30.0, ui.get_canvas_top() + 30.0),
    );
    assert_eq!(state.borrow().primary_color(), sampled);
    assert_eq!(state.borrow().document().undo_len(), 0);

    // Replace the OS boundary: this test checks the action's dispatch and state.
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let observed = calls.clone();
    ui.global::<ToolOptionsState>()
        .on_pick_screen(move || observed.set(observed.get() + 1));
    ui.global::<ToolOptionsState>().invoke_pick_screen();
    assert_eq!(calls.get(), 1);
    assert_eq!(state.borrow().tool(), Tool::Eyedropper);
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.hide().unwrap();
}

fn width_field(ui: &AppWindow) -> i_slint_backend_testing::ElementHandle {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(ui, "Brush width")
        .next()
        .unwrap()
}

fn enter_width(ui: &AppWindow, text: &str) {
    use slint::platform::Key;
    width_field(ui).mock_single_click(PointerEventButton::Left);
    let key = |text: slint::SharedString| {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    };
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    key("a".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    key(Key::Backspace.into());
    for character in text.chars() {
        key(character.to_string().into());
    }
    key(Key::Return.into());
}

#[test]
fn brush_width_rail_preserves_fractional_shared_width_and_rejects_invalid_edits() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1120.0, 760.0));
    ui.show().unwrap();
    ui.invoke_choose_tool("paintbrush".into());
    ui.global::<ToolOptionsState>()
        .invoke_edit_stroke_width_pixels(2.5);
    ui.window().take_snapshot().unwrap();
    assert_eq!(width_field(&ui).accessible_value().as_deref(), Some("2.5"));

    enter_width(&ui, "3.25");
    assert_eq!(state.borrow().brush_width(), 3.25);
    enter_width(&ui, "2.5");
    assert_eq!(state.borrow().brush_width(), 2.5);
    assert_eq!(state.borrow().stroke_width_pixels(), 2.5);
    assert_eq!(width_field(&ui).accessible_value().as_deref(), Some("2.5"));
    for invalid in [0.25, 2001.0, f32::NAN] {
        ui.global::<ToolOptionsState>()
            .invoke_edit_brush_width(invalid);
        assert_eq!(state.borrow().brush_width(), 2.5);
        assert_eq!(width_field(&ui).accessible_value().as_deref(), Some("2.5"));
    }
    for invalid in ["0", "invalid"] {
        enter_width(&ui, invalid);
        assert_eq!(state.borrow().brush_width(), 2.5);
        assert_eq!(width_field(&ui).accessible_value().as_deref(), Some("2.5"));
    }
    // Click a different tool so the width editor actually loses keyboard focus.
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, "Color Picker")
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    ui.global::<ToolOptionsState>()
        .invoke_edit_stroke_width_pixels(0.25);
    ui.invoke_choose_tool("eraser".into());
    ui.window().take_snapshot().unwrap();
    assert_eq!(width_field(&ui).accessible_value().as_deref(), Some("0.25"));
    assert_eq!(state.borrow().brush_width(), 0.25);
    ui.hide().unwrap();
}

#[test]
fn rail_offers_canvas_color_picker_without_screen_picker() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1120.0, 760.0));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    let find = |label: &str| {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, label).count()
    };
    select_line_from_rail(&ui);
    assert_eq!(state.borrow().tool(), Tool::LineCurve);
    // Icons are not exposed to ElementHandle; the smoke snapshots show them.
    assert_eq!(find("Color Picker"), 1);
    assert_eq!(find("Pick color from screen"), 0);
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, "Color Picker")
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().tool(), Tool::Eyedropper);
    ui.hide().unwrap();
}

#[test]
fn line_curve_rail_draw_and_finish_commit_once() {
    use hoshi_desktop::ControlKind::{LineMove, Nub};
    use i_slint_backend_testing::ElementHandle;
    use slint::Model;

    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.window().set_size(LogicalSize::new(1120.0, 760.0));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    ui.invoke_choose_tool("line-curve".into());
    assert_eq!(state.borrow().tool(), Tool::LineCurve);
    ui.invoke_close_tools();
    ui.window().take_snapshot().unwrap();
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(ui.get_canvas_left() + 80., ui.get_canvas_top() + 100.),
        button: PointerEventButton::Left,
    });
    let position = LogicalPosition::new(ui.get_canvas_left() + 180., ui.get_canvas_top() + 120.);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    release(&ui, position);
    ui.window().take_snapshot().unwrap();
    assert!(state.borrow().document().active_line().is_some());
    assert!(ui.get_has_shape());
    assert_eq!(
        ui.get_control_points()
            .iter()
            .map(|p| p.kind)
            .collect::<Vec<_>>(),
        [Nub, Nub, Nub, Nub, LineMove]
    );
    let nub = ui.get_control_points().row_data(1).unwrap();
    let mut position =
        LogicalPosition::new(ui.get_canvas_left() + nub.x, ui.get_canvas_top() + nub.y);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    position.y += 35.;
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    release(&ui, position);
    assert!(ui.get_control_points().row_data(1).unwrap().y > nub.y);
    assert_eq!(state.borrow().document().undo_len(), 0);
    let finish = ElementHandle::find_by_accessible_label(&ui, "Finish shape")
        .next()
        .unwrap();
    assert_eq!(finish.accessible_enabled(), Some(true));
    finish.mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert!(!ui.get_has_shape());
    assert_eq!(ui.get_control_points().row_count(), 0);
    ui.hide().unwrap();
}

fn select_line_from_rail(ui: &AppWindow) {
    let button = |label: &str| {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(ui, label)
            .next()
            .unwrap()
    };
    let positions = [
        "Move Pixels",
        "Line / Curve",
        "Shapes",
        "Brush",
        "Eraser",
        "Pencil",
        "Color Picker",
    ]
    .map(|label| button(label).absolute_position());
    for [a, b] in positions.array_windows() {
        assert!(a.y < b.y || (a.y == b.y && a.x < b.x));
    }
    let line = button("Line / Curve");
    line.mock_single_click(PointerEventButton::Left);
    assert_eq!(line.accessible_checked(), Some(true));
}

#[test]
fn pencil_draws_one_pixel_lines_in_both_colors_regardless_of_brush_width() {
    use hoshi_desktop::ToolsText;
    use i_slint_backend_testing::{ElementHandle, TestingBackend, TestingBackendOptions};
    use slint::Model;

    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    let primary = Color::rgba(23, 42, 77, 255);
    let secondary = Color::rgba(210, 100, 20, 255);
    {
        let mut controller = state.borrow_mut();
        controller
            .new_image(128, 128, 96., Color::TRANSPARENT)
            .unwrap();
        controller.set_primary_color(primary).unwrap();
        controller.set_secondary_color(secondary).unwrap();
    }
    refresh_workspace(&ui, &state);
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1120., 760.));
    ui.show().unwrap();
    ui.invoke_choose_tool("paintbrush".into());
    ui.global::<ToolOptionsState>()
        .invoke_edit_stroke_width_pixels(25.);
    assert_eq!(state.borrow().brush_width(), 25.);
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<ToolsText>();
    assert_eq!(text.get_hint_pencil(), "P");
    ElementHandle::find_by_accessible_label(&ui, &text.get_pencil())
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().tool(), Tool::Pencil);
    ui.invoke_close_tools();
    ui.window().take_snapshot().unwrap();
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "Brush width")
            .next()
            .is_none()
    );

    let mut expected = vec![Color::TRANSPARENT; 128 * 128];
    for (button, y, color) in [
        (PointerEventButton::Left, 40, primary),
        (PointerEventButton::Right, 80, secondary),
    ] {
        pencil_drag(&ui, button, y as f32);
        expected[y * 128 + 32..=y * 128 + 96].fill(color);
        assert_eq!(state.borrow().composite(), expected);
        let position = state.borrow().history_position();
        assert_eq!(
            ui.get_history_rows().row_data(position).unwrap().label,
            "Pencil"
        );
    }
    assert_eq!(state.borrow().document().undo_len(), 2);
    ui.hide().unwrap();
}

fn pencil_drag(ui: &AppWindow, button: PointerEventButton, y: f32) {
    let point = |x: f32| {
        LogicalPosition::new(
            ui.get_canvas_left() + ui.get_offset_x() + (x + 0.5) * ui.get_zoom(),
            ui.get_canvas_top() + ui.get_offset_y() + (y + 0.5) * ui.get_zoom(),
        )
    };
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: point(32.),
        button,
    });
    let position = point(96.);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}
