use hoshi_desktop::{ToolOptionsState, create_app, refresh_count};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

#[test]
fn software_rendered_canvas_accepts_real_input_events() {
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
    ui.invoke_choose_tool("paintbrush".into());
    ui.window().set_size(LogicalSize::new(1120.0, 760.0));
    ui.show().unwrap();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let initial = ui.window().take_snapshot().unwrap();
    assert_eq!((initial.width(), initial.height()), (1120, 760));
    // Inspect actual enabled button text, excluding its border. This also runs
    // with Windows' Fluent widgets in CI and with SLINT_STYLE=fluent locally.
    let left = ui.get_rectangle_tool_left() as usize + 8;
    let top = ui.get_rectangle_tool_top() as usize + 5;
    let right = (ui.get_rectangle_tool_left() + ui.get_rectangle_tool_width()) as usize - 8;
    let bottom = (ui.get_rectangle_tool_top() + ui.get_rectangle_tool_height()) as usize - 5;
    let dark_text_pixels = (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = initial.as_slice()[y * initial.width() as usize + x];
            p.r < 120 && p.g < 120 && p.b < 120
        })
        .count();
    assert!(
        dark_text_pixels > 30,
        "enabled labels must remain dark and readable on light surfaces"
    );
    let shapes = LogicalPosition::new(
        ui.get_rectangle_tool_left() + ui.get_rectangle_tool_width() / 2.,
        ui.get_rectangle_tool_top() + ui.get_rectangle_tool_height() / 2.,
    );
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: shapes,
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: shapes,
        button: PointerEventButton::Left,
    });
    assert_eq!(state.borrow().tool(), hoshi_controller::Tool::Rectangle);
    ui.invoke_close_tools();

    let x = ui.get_canvas_left();
    let y = ui.get_canvas_top();
    let pointer = |dx, dy| LogicalPosition::new(x + dx, y + dy);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: pointer(20.0, 20.0),
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: pointer(100.0, 80.0),
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: pointer(100.0, 80.0),
        button: PointerEventButton::Left,
    });
    assert!(ui.get_has_shape());
    assert_eq!(state.borrow().document().undo_len(), 0);
    assert!(
        state.borrow().document().layers()[0]
            .pixels()
            .iter()
            .all(|p| p.a == 0)
    );
    let preview = ui.window().take_snapshot().unwrap();
    let sample =
        preview.as_slice()[((y as usize + 40) * preview.width() as usize) + x as usize + 40];
    assert_eq!((sample.r, sample.g, sample.b, sample.a), (0, 0, 0, 255));
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(false));
    assert!(
        ui.get_has_shape(),
        "a settled editable shape survives window deactivation"
    );
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Return.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Return.into(),
    });
    assert!(!ui.get_has_shape());
    assert_eq!(state.borrow().document().undo_len(), 1);
    let committed = state.borrow().composite();
    let history = |state: &hoshi_desktop::SharedController| {
        let workspace = state.borrow();
        (
            workspace.document().undo_len(),
            workspace.document().redo_len(),
        )
    };
    // Ctrl+Z / Ctrl+Y undo and redo; uppercase text without Shift (Caps Lock)
    // behaves the same. Ctrl+Shift+Z is reserved for Layer Rotate / Zoom.
    shortcut(&ui, "z", false);
    assert_eq!(history(&state), (0, 1), "Ctrl+Z undoes");
    assert!(state.borrow().composite().iter().all(|p| p.a == 0));
    shortcut(&ui, "y", false);
    assert_eq!(history(&state), (1, 0), "Ctrl+Y redoes");
    assert_eq!(state.borrow().composite(), committed);
    shortcut(&ui, "Z", false);
    assert_eq!(history(&state), (0, 1), "Caps Lock Ctrl+Z undoes");
    shortcut(&ui, "Y", false);
    assert_eq!(history(&state), (1, 0), "Caps Lock Ctrl+Y redoes");
    shortcut(&ui, "Z", true);
    assert_eq!(history(&state), (1, 0), "Ctrl+Shift+Z is not undo/redo");
    shortcut(&ui, "z", true);
    assert_eq!(history(&state), (1, 0), "Ctrl+Shift+z is not undo/redo");
    shortcut(&ui, "z", false);
    assert_eq!(history(&state), (0, 1), "Ctrl+Z undoes from undo stack");
    shortcut(&ui, "Z", true);
    assert_eq!(history(&state), (0, 1), "Ctrl+Shift+Z does not redo");
    shortcut(&ui, "y", false);
    assert_eq!(history(&state), (1, 0));
    assert_eq!(state.borrow().composite(), committed);
    ui.invoke_action(0);
    assert!(state.borrow().composite().iter().all(|p| p.a == 0));
    ui.invoke_action(1);
    assert_eq!(state.borrow().composite(), committed);

    let text_point = LogicalPosition::new(
        ui.get_layer_input_left() + 20.0,
        ui.get_layer_input_top() + 15.0,
    );
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: text_point,
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: text_point,
        button: PointerEventButton::Left,
    });
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "z".into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "z".into() });
    assert!(state.borrow().document().layers()[0].name().contains('z'));
    assert_eq!(
        state.borrow().composite(),
        committed,
        "text editing must not modify canvas pixels"
    );
    let accepted_name = state.borrow().document().layers()[0].name().to_string();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: "a".repeat(512).into(),
    });
    assert_eq!(ui.get_layer_edit_text(), accepted_name);
    assert_eq!(state.borrow().document().layers()[0].name(), accepted_name);

    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: pointer(150.0, 150.0),
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: pointer(200.0, 200.0),
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: pointer(200.0, 200.0),
        button: PointerEventButton::Left,
    });
    let undo_before_escape = state.borrow().document().undo_len();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    // Escape commits the active shape (Paint.NET parity) as one history entry.
    assert!(!ui.get_has_shape());
    assert_eq!(state.borrow().document().undo_len(), undo_before_escape + 1);
    assert_ne!(state.borrow().composite(), committed);
    let committed = state.borrow().composite();
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: pointer(210.0, 210.0),
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: pointer(250.0, 250.0),
    });
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(false));
    assert!(!state.borrow().is_dragging());
    assert!(!ui.get_has_shape());
    assert_eq!(state.borrow().composite(), committed);

    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: pointer(30.0, 30.0),
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: pointer(90.0, 90.0),
    });
    assert!(state.borrow().is_dragging());
    ui.invoke_show_about();
    assert!(
        !state.borrow().is_dragging(),
        "opening a modal cancels an unfinished gesture before blocking callbacks"
    );
    assert!(!ui.get_has_shape());
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: pointer(30.0, 30.0),
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: pointer(90.0, 90.0),
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: pointer(90.0, 90.0),
        button: PointerEventButton::Left,
    });
    assert!(
        !ui.get_has_shape(),
        "modal backdrop must not leak drawing input"
    );
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    assert_eq!(state.borrow().composite(), committed);

    if let Some(path) = std::env::var_os("HOSHI_DESKTOP_SNAPSHOT") {
        let snapshot = ui.window().take_snapshot().unwrap();
        image::save_buffer(
            path,
            snapshot.as_bytes(),
            snapshot.width(),
            snapshot.height(),
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    ui.hide().unwrap();
}

/// Presses Ctrl (plus Shift when asked) around a real `key` press on the window.
fn shortcut(ui: &hoshi_desktop::AppWindow, key: &str, shift: bool) {
    let modifiers = [Some(Key::Control), shift.then_some(Key::Shift)];
    for modifier in modifiers.into_iter().flatten() {
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: modifier.into(),
        });
    }
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    for modifier in modifiers.into_iter().rev().flatten() {
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: modifier.into(),
        });
    }
}

fn input_window() -> (hoshi_desktop::AppWindow, hoshi_desktop::SharedController) {
    let app = create_app().unwrap();
    // Let the initial panel layout refresh history and layers before measuring moves.
    slint::platform::update_timers_and_animations();
    app
}

#[test]
fn rectangle_moves_update_every_sample_and_refresh_once() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, state) = input_window();
    ui.invoke_pointer_down(20., 20.);
    let before = refresh_count();
    for width in 1..=50 {
        ui.invoke_pointer_move(20. + width as f32, 60.);
        let shape = state.borrow().document().active_shape().unwrap();
        assert_eq!((shape.width, shape.height), (width, 40));
    }
    assert_eq!(refresh_count(), before);
    slint::platform::update_timers_and_animations();
    assert_eq!(refresh_count(), before + 1);
    assert_eq!(ui.global::<ToolOptionsState>().get_shape_width_text(), "50");
    slint::platform::update_timers_and_animations();
    assert_eq!(refresh_count(), before + 1);
}

#[test]
fn brush_motion_matches_every_synchronous_sample() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, state) = input_window();
    let mut reference = hoshi_controller::Controller::new(512, 512).unwrap();
    reference.set_tool(hoshi_controller::Tool::Brush).unwrap();
    ui.invoke_choose_tool("paintbrush".into());
    reference.pointer_down(20., 20.).unwrap();
    ui.invoke_pointer_down(20., 20.);
    let before = refresh_count();
    for i in 1..=50 {
        let x = 20. + (i * 6) as f32;
        let y = if i % 2 == 0 { 20. } else { 50. };
        ui.invoke_pointer_motion(x, y, false, false, false);
        reference.pointer_move(x.into(), y.into()).unwrap();
    }
    assert_eq!(refresh_count(), before);
    ui.invoke_pointer_released(320., 20., false, false, false);
    reference.pointer_move(320., 20.).unwrap();
    reference.pointer_up().unwrap();
    assert_eq!(state.borrow().composite(), reference.composite());
    assert_eq!(state.borrow().document().undo_len(), 1);
}

#[test]
fn release_refreshes_final_position_and_cancels_the_move_timer() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, state) = input_window();
    ui.invoke_pointer_down(20., 20.);
    let before = refresh_count();
    ui.invoke_pointer_move(40., 30.);
    ui.invoke_pointer_move(70., 60.);
    ui.invoke_pointer_up(100., 90.);
    let shape = state.borrow().document().active_shape().unwrap();
    assert_eq!(
        (shape.x, shape.y, shape.width, shape.height),
        (20, 20, 80, 70)
    );
    assert!(!state.borrow().is_dragging());
    let options = ui.global::<ToolOptionsState>();
    assert_eq!(options.get_shape_width_text(), "80");
    assert_eq!(options.get_shape_height_text(), "70");
    assert_eq!(refresh_count(), before + 1);
    slint::platform::update_timers_and_animations();
    assert_eq!(refresh_count(), before + 1);
}

#[test]
fn hover_refresh_retries_when_busy_and_preserves_the_latest_error() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, state) = input_window();
    let before = refresh_count();
    let original = ui.get_status();
    ui.invoke_pointer_motion(20., 30., false, false, false);
    ui.invoke_pointer_move(f32::NAN, 30.);
    let error = ui.get_status();
    assert_ne!(error, original);
    let busy = state.borrow_mut();
    slint::platform::update_timers_and_animations();
    assert_eq!(refresh_count(), before);
    drop(busy);
    slint::platform::update_timers_and_animations();
    assert_eq!(refresh_count(), before + 1);
    assert_eq!(ui.get_status(), error);
}

#[test]
fn synchronous_refresh_only_cancels_moves_in_its_own_window() {
    i_slint_backend_testing::init_no_event_loop();
    let (first, state) = input_window();
    let (second, _other) = input_window();
    first.invoke_pointer_down(20., 20.);
    second.invoke_pointer_down(20., 20.);
    let before = refresh_count();
    first.invoke_pointer_move(60., 60.);
    second.invoke_pointer_move(90., 90.);
    hoshi_desktop::refresh_workspace(&first, &state);
    assert!(first.get_has_shape());
    assert!(!second.get_has_shape());
    assert_eq!(refresh_count(), before + 1);
    slint::platform::update_timers_and_animations();
    assert!(second.get_has_shape());
    assert_eq!(refresh_count(), before + 2);
}
