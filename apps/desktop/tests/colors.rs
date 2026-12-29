use hoshi_controller::Color;
use hoshi_desktop::{ColorsText, create_app_with_colors};
use slint::{ComponentHandle, LogicalSize};

#[test]
fn picker_controls_sync_live_color_alpha_and_repeat_edits() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state, picker) = create_app_with_colors().unwrap();
    ui.window().set_size(LogicalSize::new(1120.0, 760.0));
    ui.show().unwrap();
    // A committed source swatch, separate from the shape being edited.
    picker.invoke_set_hex("#3C87E0".into());
    ui.invoke_pointer_down(10.0, 10.0);
    ui.invoke_pointer_move(20.0, 20.0);
    ui.invoke_pointer_up(20.0, 20.0);
    ui.invoke_action(2);
    ui.window().take_snapshot().unwrap();
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
    let canvas_point =
        |x, y| slint::LogicalPosition::new(ui.get_canvas_left() + x, ui.get_canvas_top() + y);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position: canvas_point(40.0, 40.0),
            button: slint::platform::PointerEventButton::Left,
        });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: canvas_point(100.0, 80.0),
        });
    ui.invoke_show_colors();
    assert!(
        !state.borrow().is_dragging(),
        "opening Colors must settle the gesture without discarding its preview"
    );
    assert!(state.borrow().document().active_shape().is_some());
    picker.invoke_set_expanded(true);
    picker.window().set_size(LogicalSize::new(640.0, 680.0));
    picker.invoke_set_rgba(12, 34, 56, 128);
    assert_eq!(state.borrow().primary_color(), Color::rgba(12, 34, 56, 128));
    assert_eq!(picker.get_hex_value(), "#0C223880");
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(false));
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
    let before_click = state.borrow().primary_color();
    picker.window().take_snapshot().unwrap();
    let position = slint::LogicalPosition::new(
        picker.get_wheel_left() + picker.get_wheel_size() * 0.8,
        picker.get_wheel_top() + picker.get_wheel_size() * 0.2,
    );
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position,
            button: slint::platform::PointerEventButton::Left,
        });
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position,
            button: slint::platform::PointerEventButton::Left,
        });
    assert_ne!(
        state.borrow().primary_color(),
        before_click,
        "actual wheel pointer input must select a color"
    );
    assert_eq!(
        state.borrow().composite()[50 * 512 + 50],
        state.borrow().primary_color(),
        "picker input must update the released active shape while the main window is inactive"
    );
    assert!(picker.get_has_active_shape());
    let selected = state.borrow().primary_color();
    let canvas = ui.window().take_snapshot().unwrap();
    let pixel = canvas.as_slice()[(ui.get_canvas_top() as usize + 50) * canvas.width() as usize
        + ui.get_canvas_left() as usize
        + 50];
    let display = |channel: u8| {
        ((u32::from(channel) * u32::from(selected.a) + 224 * (255 - u32::from(selected.a)) + 127)
            / 255) as u8
    };
    assert_eq!(
        (pixel.r, pixel.g, pixel.b),
        (
            display(selected.r),
            display(selected.g),
            display(selected.b)
        ),
        "inactive main window must render the newly selected color"
    );
    let before_slider = state.borrow().primary_color();
    // Scroll the shared Colors body before reaching a control below the palette.
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(610., 200.),
            delta_x: 0.,
            delta_y: 440. - picker.get_red_slider_top(),
        });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
    picker.window().take_snapshot().unwrap();
    let position = slint::LogicalPosition::new(
        picker.get_red_slider_left() + picker.get_red_slider_width() * 0.9,
        picker.get_red_slider_top() + picker.get_red_slider_height() * 0.5,
    );
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerPressed {
            position,
            button: slint::platform::PointerEventButton::Left,
        });
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position,
            button: slint::platform::PointerEventButton::Left,
        });
    assert_ne!(
        state.borrow().primary_color().r,
        before_slider.r,
        "actual RGB slider input must change the color"
    );
    assert_eq!(
        state.borrow().composite()[50 * 512 + 50],
        state.borrow().primary_color()
    );
    picker.invoke_set_hsv(120.0, 100.0, 100.0);
    assert_eq!(state.borrow().primary_color(), Color::rgba(0, 255, 0, 128));
    assert_eq!(
        (picker.get_red(), picker.get_green(), picker.get_blue()),
        (0, 255, 0)
    );
    assert_eq!(
        state.borrow().composite()[50 * 512 + 50],
        Color::rgba(0, 255, 0, 128)
    );
    assert_eq!(state.borrow().document().undo_len(), 1);
    picker.invoke_set_hsv(240.0, 80.0, 0.0);
    assert_eq!(picker.get_hue(), 240.0);
    assert_eq!(picker.get_saturation(), 80.0);
    picker.invoke_set_hsv(picker.get_hue(), picker.get_saturation(), 100.0);
    assert_eq!(
        state.borrow().primary_color(),
        Color::rgba(51, 51, 255, 128)
    );
    picker.invoke_set_hex("#F008".into());
    assert_eq!(state.borrow().primary_color(), Color::rgba(255, 0, 0, 136));
    let before = state.borrow().primary_color();
    picker.invoke_set_hex("invalid".into());
    assert_eq!(state.borrow().primary_color(), before);
    assert!(!picker.get_error().is_empty());
    picker.invoke_set_hex("#3C87E0".into());
    assert!(picker.get_has_active_shape());
    picker.invoke_set_rgba(12, 34, 56, 255);
    assert_eq!(
        state.borrow().composite()[50 * 512 + 50],
        Color::rgba(12, 34, 56, 255)
    );
    picker.invoke_set_hex("#3C87E0".into());
    assert!(state.borrow().document().active_shape().is_some());
    assert_eq!(state.borrow().document().undo_len(), 1);
    ui.invoke_action(2);
    assert!(!picker.get_has_active_shape());
    assert_eq!(state.borrow().document().undo_len(), 2);
    picker.invoke_set_rgba(0, 0, 0, 255);
    assert_eq!(
        state.borrow().composite()[50 * 512 + 50],
        Color::rgba(60, 135, 224, 255)
    );
    ui.invoke_show_colors();
    let snapshot = picker.window().take_snapshot().unwrap();
    assert_eq!((snapshot.width(), snapshot.height()), (640, 680));
    if let Some(path) = std::env::var_os("HOSHI_COLOR_SNAPSHOT") {
        image::save_buffer(
            path,
            snapshot.as_bytes(),
            snapshot.width(),
            snapshot.height(),
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::CloseRequested);
    while ui.get_file_prompt_visible() {
        ui.invoke_file_prompt_response(1);
    }
    assert!(!ui.window().is_visible());
    assert!(
        !picker.window().is_visible(),
        "closing the app must not leave an orphaned color window"
    );
}

fn gradient_app() -> (
    hoshi_desktop::AppWindow,
    hoshi_desktop::SharedController,
    std::rc::Rc<hoshi_desktop::ColorPickerWindow>,
) {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state, picker) = create_app_with_colors().unwrap();
    ui.show().unwrap();
    ui.invoke_show_colors();
    picker.invoke_set_expanded(true);
    picker.window().set_size(LogicalSize::new(640., 1200.));
    picker.window().take_snapshot().unwrap();
    (ui, state, picker)
}
fn channel_control(
    picker: &hoshi_desktop::ColorPickerWindow,
    label: &str,
    role: i_slint_backend_testing::AccessibleRole,
) -> i_slint_backend_testing::ElementHandle {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(picker, label)
        .find(|e| e.accessible_role() == Some(role))
        .unwrap()
}
fn gradient_key(picker: &hoshi_desktop::ColorPickerWindow, key: slint::platform::Key) {
    let text: slint::SharedString = key.into();
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
}
fn pointer(picker: &hoshi_desktop::ColorPickerWindow, x: f32, y: f32, pressed: bool) {
    let position = slint::LogicalPosition::new(x, y);
    let button = slint::platform::PointerEventButton::Left;
    picker.window().dispatch_event(if pressed {
        slint::platform::WindowEvent::PointerPressed { position, button }
    } else {
        slint::platform::WindowEvent::PointerReleased { position, button }
    });
}

#[test]
fn gradient_red_drag_and_midpoint_preserve_other_rgba_channels() {
    let (ui, state, picker) = gradient_app();
    picker.invoke_set_rgba(12, 34, 56, 128);
    picker.window().take_snapshot().unwrap();
    let (x, y, width) = (
        picker.get_red_slider_left(),
        picker.get_red_slider_top() + picker.get_red_slider_height() / 2.,
        picker.get_red_slider_width(),
    );
    pointer(&picker, x + 0.01, y, true);
    assert_eq!(state.borrow().primary_color(), Color::rgba(0, 34, 56, 128));
    picker
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x + width - 0.01, y),
        });
    pointer(&picker, x + width - 0.01, y, false);
    assert_eq!(
        state.borrow().primary_color(),
        Color::rgba(255, 34, 56, 128)
    );
    pointer(&picker, x + width / 2., y, true);
    pointer(&picker, x + width / 2., y, false);
    let color = state.borrow().primary_color();
    assert!((i16::from(color.r) - 128).abs() <= 1);
    assert_eq!((color.g, color.b, color.a), (34, 56, 128));
    assert_eq!(state.borrow().document().undo_len(), 0);
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn gradient_keyboard_and_accessibility_follow_the_red_channel_and_clamp() {
    use i_slint_backend_testing::AccessibleRole;
    use slint::platform::{Key, PointerEventButton};
    let (ui, state, picker) = gradient_app();
    picker.invoke_set_rgba(12, 34, 56, 128);
    let slider = channel_control(&picker, "R", AccessibleRole::Slider);
    assert_eq!(
        slider.accessible_value().unwrap().parse::<f32>().unwrap(),
        12.
    );
    assert_eq!(slider.accessible_value_minimum(), Some(0.));
    assert_eq!(slider.accessible_value_maximum(), Some(255.));
    assert_eq!(slider.accessible_value_step(), Some(1.));
    slider.mock_single_click(PointerEventButton::Left);
    let before = picker.get_red();
    gradient_key(&picker, Key::RightArrow);
    assert_eq!(picker.get_red(), before + 1);
    gradient_key(&picker, Key::PageUp);
    assert_eq!(picker.get_red(), before + 11);
    for (key, expected) in [
        (Key::Home, 0),
        (Key::LeftArrow, 0),
        (Key::End, 255),
        (Key::RightArrow, 255),
        (Key::PageDown, 245),
    ] {
        gradient_key(&picker, key);
        assert_eq!(picker.get_red(), expected);
        assert_eq!(
            slider.accessible_value().unwrap().parse::<f32>().unwrap(),
            expected as f32
        );
    }
    slider.invoke_accessible_decrement_action();
    assert_eq!(picker.get_red(), 244);
    slider.invoke_accessible_increment_action();
    assert_eq!(picker.get_red(), 245);
    assert_eq!(
        state.borrow().primary_color(),
        Color::rgba(245, 34, 56, 128)
    );
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn gradient_hsv_and_alpha_edit_only_their_channel_and_keep_spinboxes_in_sync() {
    use hoshi_desktop::Translations;
    use i_slint_backend_testing::AccessibleRole;
    use slint::platform::{Key, PointerEventButton};
    let (ui, state, picker) = gradient_app();
    let alpha = picker.global::<Translations>().get_alpha();
    for label in ["H", "S", "V", alpha.as_str()] {
        picker.invoke_set_rgba(12, 34, 56, 90);
        picker.invoke_set_hsv(120., 40., 60.);
        let before = (
            picker.get_hue(),
            picker.get_saturation(),
            picker.get_brightness(),
        );
        let rgb = state.borrow().primary_color();
        let slider = channel_control(&picker, label, AccessibleRole::Slider);
        slider.mock_single_click(PointerEventButton::Left);
        gradient_key(&picker, Key::RightArrow);
        let value = slider.accessible_value().unwrap().parse::<f32>().unwrap();
        let spin = channel_control(&picker, label, AccessibleRole::Spinbox);
        assert_eq!(
            spin.accessible_value().unwrap().parse::<f32>().unwrap(),
            value.round()
        );
        match label {
            "H" => {
                assert_eq!(
                    (picker.get_saturation(), picker.get_brightness()),
                    (before.1, before.2)
                );
                assert_eq!(picker.get_hue(), value);
            }
            "S" => {
                assert_eq!(
                    (picker.get_hue(), picker.get_brightness()),
                    (before.0, before.2)
                );
                assert_eq!(picker.get_saturation(), value);
            }
            "V" => {
                assert_eq!(
                    (picker.get_hue(), picker.get_saturation()),
                    (before.0, before.1)
                );
                assert_eq!(picker.get_brightness(), value);
            }
            _ => {
                let color = state.borrow().primary_color();
                assert_eq!((color.r, color.g, color.b), (rgb.r, rgb.g, rgb.b));
                assert_eq!(f32::from(color.a), value);
            }
        }
        if label != alpha.as_str() {
            assert_eq!(state.borrow().primary_color().a, 90);
        }
    }
    assert_eq!(state.borrow().document().undo_len(), 0);
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn gradient_track_reacts_to_other_channels_without_changing_its_own_value() {
    let (ui, _, picker) = gradient_app();
    picker.invoke_set_rgba(12, 34, 56, 128);
    let sample = || {
        let snapshot = picker.window().take_snapshot().unwrap();
        let x = (picker.get_red_slider_left() + picker.get_red_slider_width() * 0.25) as usize;
        let y = (picker.get_red_slider_top() + picker.get_red_slider_height() * 0.5) as usize;
        snapshot.as_slice()[y * snapshot.width() as usize + x]
    };
    let first = sample();
    assert_eq!((first.g, first.b), (34, 56));
    picker.invoke_set_rgba(12, 200, 56, 128);
    let second = sample();
    assert_eq!((second.g, second.b), (200, 56));
    assert_eq!(picker.get_red(), 12);
    picker.hide().unwrap();
    ui.hide().unwrap();
}

fn wheel_pointer(window: &slint::Window, position: slint::LogicalPosition, down: bool) {
    let button = slint::platform::PointerEventButton::Left;
    window.dispatch_event(if down {
        slint::platform::WindowEvent::PointerPressed { position, button }
    } else {
        slint::platform::WindowEvent::PointerReleased { position, button }
    });
}

fn wheel_geometry<'a>(
    ui: &'a hoshi_desktop::AppWindow,
    picker: &'a hoshi_desktop::ColorPickerWindow,
    in_window: bool,
) -> (&'a slint::Window, f32, f32, f32) {
    let window = if in_window {
        ui.window()
    } else {
        picker.window()
    };
    window.take_snapshot().unwrap();
    let (left, top, size) = if in_window {
        (
            ui.get_color_wheel_left(),
            ui.get_color_wheel_top(),
            ui.get_color_wheel_size(),
        )
    } else {
        (
            picker.get_wheel_left(),
            picker.get_wheel_top(),
            picker.get_wheel_size(),
        )
    };
    (window, left, top, size)
}

fn check_inactive_wheel_drag(
    window: &slint::Window,
    state: &hoshi_desktop::SharedController,
    picker: &hoshi_desktop::ColorPickerWindow,
    right: slint::LogicalPosition,
    upper: slint::LogicalPosition,
) {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    let before = state.borrow().colors();
    let editor = || {
        (
            picker.get_hue(),
            picker.get_saturation(),
            picker.get_brightness(),
            picker.get_alpha(),
            picker.get_hex_value(),
            picker.get_color_slot(),
        )
    };
    let original = editor();
    let button = PointerEventButton::Right;
    window.dispatch_event(WindowEvent::PointerPressed {
        position: right,
        button,
    });
    assert_eq!(
        state.borrow().colors().secondary,
        Color::rgba(204, 0, 0, 73)
    );
    assert_eq!(state.borrow().colors().primary, before.primary);
    assert_eq!(state.borrow().colors().slot, before.slot);
    assert_eq!(editor(), original);
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Alt.into(),
    });
    window.dispatch_event(WindowEvent::PointerMoved { position: upper });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: upper,
        button,
    });
    // Alt pressed mid-drag restores the original blue spoke.
    assert_eq!(
        state.borrow().colors().secondary,
        Color::rgba(0, 0, 204, 73)
    );
    assert_eq!(editor(), original);
    window.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Alt.into(),
    });
}

#[test]
fn wheel_right_drag_and_modifier_presses_work_in_both_hosts_without_history() {
    use slint::platform::{Key, WindowEvent};
    let (ui, state, picker) = gradient_app();
    ui.window().set_size(LogicalSize::new(1280., 1000.));
    for in_window in [false, true] {
        if in_window {
            ui.invoke_close_colors();
            ui.set_in_window_panels(true);
            ui.invoke_show_colors();
        }
        ui.invoke_select_color_slot(1);
        picker.invoke_set_rgba(0, 0, 255, 73);
        ui.invoke_select_color_slot(0);
        picker.invoke_set_hsv(120., 60., 80.);
        let (window, left, top, size) = wheel_geometry(&ui, &picker, in_window);
        let right = slint::LogicalPosition::new(left + size - 0.01, top + size / 2.);
        let upper = slint::LogicalPosition::new(left + size / 2., top + 0.01);
        check_inactive_wheel_drag(window, &state, &picker, right, upper);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Alt.into(),
        });
        wheel_pointer(window, right, true);
        wheel_pointer(window, right, false);
        window.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Alt.into(),
        });
        assert_eq!(picker.get_hue(), 120.);
        assert!((picker.get_saturation() - 100.).abs() < 0.5);
        picker.invoke_set_hsv(120., 60., 80.);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        wheel_pointer(window, upper, true);
        wheel_pointer(window, upper, false);
        window.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        assert_eq!(picker.get_saturation(), 60.);
        assert!((picker.get_hue() - 90.).abs() < 0.5);
        assert_eq!(state.borrow().document().undo_len(), 0);
    }
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn wheel_press_center_and_live_drag_work_in_both_hosts_without_history() {
    use hoshi_desktop::Translations;
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    let (ui, state, picker) = gradient_app();
    ui.window().set_size(LogicalSize::new(1280., 1000.));
    for in_window in [false, true] {
        if in_window {
            ui.invoke_close_colors();
            ui.set_in_window_panels(true);
            ui.invoke_show_colors();
        }
        picker.invoke_set_rgba(12, 34, 56, 128);
        picker.invoke_set_hsv(120., 60., 80.);
        let (window, left, top, size) = wheel_geometry(&ui, &picker, in_window);
        let right = slint::LogicalPosition::new(left + size - 0.01, top + size / 2.);
        wheel_pointer(window, right, true);
        assert!(picker.get_hue().abs() < 0.5);
        assert!((picker.get_saturation() - 100.).abs() < 0.5);
        assert_eq!(state.borrow().primary_color(), Color::rgba(204, 0, 0, 128));
        let upper = slint::LogicalPosition::new(left + size / 2., top + 0.01);
        window.dispatch_event(slint::platform::WindowEvent::PointerMoved { position: upper });
        assert!((picker.get_hue() - 90.).abs() < 0.5);
        assert!((picker.get_saturation() - 100.).abs() < 0.5);
        assert_ne!(state.borrow().primary_color(), Color::rgba(204, 0, 0, 128));
        wheel_pointer(window, upper, false);
        let center = slint::LogicalPosition::new(left + size / 2., top + size / 2.);
        wheel_pointer(window, center, true);
        wheel_pointer(window, center, false);
        assert!((picker.get_hue() - 90.).abs() < 0.5);
        assert!(picker.get_saturation().abs() < 0.5);
        assert_eq!(picker.get_brightness(), 80.);
        assert_eq!(
            state.borrow().primary_color(),
            Color::rgba(204, 204, 204, 128)
        );
        assert_eq!(state.borrow().document().undo_len(), 0);
    }
    let label = picker.global::<Translations>().get_hue_saturation_wheel();
    assert!(
        ElementHandle::find_by_accessible_label(picker.as_ref(), &label)
            .any(|e| e.accessible_role() == Some(AccessibleRole::Image))
    );
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn wheel_hosts_cache_images_by_value_and_match_displayed_size() {
    let (ui, _, picker) = gradient_app();
    picker.invoke_set_hsv(0., 60., 80.);
    picker.window().take_snapshot().unwrap();
    let first = picker.get_wheel_image();
    assert_eq!(
        first.size().width,
        picker.get_wheel_size().min(256.).ceil() as u32
    );
    assert!(first.size().width > 0);
    picker.invoke_set_hsv(120., 30., 80.);
    assert_eq!(picker.get_wheel_image(), first);
    picker.invoke_set_rgba(143, 204, 143, 30);
    assert_eq!(
        picker.get_wheel_image(),
        first,
        "alpha and hue do not redraw the wheel"
    );
    picker.invoke_set_hsv(120., 30., 40.);
    let dimmed = picker.get_wheel_image();
    assert_ne!(dimmed, first);
    for value in [62.5, 99.] {
        picker.invoke_set_hsv(0., 80., value);
        let cached = picker.get_wheel_image();
        picker.invoke_set_hsv(120., 30., value);
        assert_eq!(picker.get_wheel_image(), cached);
        let color = (picker.get_red(), picker.get_green(), picker.get_blue());
        picker.invoke_set_rgba(color.0, color.1, color.2, 60);
        assert_eq!(picker.get_wheel_image(), cached);
        assert_eq!(picker.get_brightness(), value);
    }
    picker.invoke_set_hsv(120., 30., 40.);
    ui.window().set_size(LogicalSize::new(1280., 1000.));
    ui.invoke_close_colors();
    ui.set_in_window_panels(true);
    ui.invoke_show_colors();
    ui.window().take_snapshot().unwrap();
    slint::platform::update_timers_and_animations();
    assert_eq!(
        ui.get_color_wheel_image().size().width,
        ui.get_color_wheel_size().min(256.).ceil() as u32
    );
    let in_window = ui.get_color_wheel_image();
    ui.invoke_edit_hsv(240., 80., 40.);
    assert_eq!(ui.get_color_wheel_image(), in_window);
    ui.invoke_edit_hsv(240., 80., 60.);
    assert_ne!(ui.get_color_wheel_image(), in_window);
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn wheel_rejects_non_finite_pointer_coordinates_and_zero_size() {
    let (ui, state, picker) = gradient_app();
    let before = state.borrow().primary_color();
    for (x, y, size) in [
        (f32::NAN, 0., 180.),
        (0., f32::INFINITY, 180.),
        (0., 0., f32::NAN),
        (0., 0., 0.),
    ] {
        picker.invoke_pick_wheel(x, y, size, false, false, false, false, true);
        ui.invoke_pick_color_wheel(x, y, size, false, false, false, false, true);
        assert_eq!(state.borrow().primary_color(), before);
    }
    assert_eq!(state.borrow().document().undo_len(), 0);
    picker.hide().unwrap();
    ui.hide().unwrap();
}

fn compact_app() -> (
    hoshi_desktop::AppWindow,
    hoshi_desktop::SharedController,
    std::rc::Rc<hoshi_desktop::ColorPickerWindow>,
) {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state, picker) = create_app_with_colors().unwrap();
    ui.show().unwrap();
    ui.invoke_show_colors();
    picker.window().take_snapshot().unwrap();
    (ui, state, picker)
}

fn color_element(
    picker: &hoshi_desktop::ColorPickerWindow,
    label: &str,
) -> i_slint_backend_testing::ElementHandle {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(picker, label)
        .next()
        .unwrap()
}

#[test]
fn colors_open_compact_with_only_wheel_swatches_and_more() {
    use hoshi_desktop::Translations;
    use i_slint_backend_testing::ElementHandle;
    let (ui, state, picker) = compact_app();
    let text = picker.global::<Translations>();
    let colors = picker.global::<ColorsText>();
    assert!(!picker.get_expanded());
    assert!(!ui.get_colors_expanded());
    for absent in [
        "R",
        "H",
        "S",
        "V",
        text.get_alpha().as_str(),
        colors.get_color_name().as_str(),
        text.get_restore_original_color().as_str(),
    ] {
        assert!(
            ElementHandle::find_by_accessible_label(picker.as_ref(), absent)
                .next()
                .is_none(),
            "compact must remove {absent}"
        );
    }
    for present in [
        colors.get_colors_more(),
        text.get_hue_saturation_wheel(),
        text.get_primary_color(),
        text.get_secondary_color(),
        text.get_swap_colors_label(),
        text.get_reset_colors_label(),
    ] {
        assert!(
            ElementHandle::find_by_accessible_label(picker.as_ref(), &present)
                .next()
                .is_some(),
            "missing compact control {present}"
        );
    }
    color_element(&picker, &text.get_secondary_color())
        .mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(
        state.borrow().color_slot(),
        hoshi_controller::ColorSlot::Secondary
    );
    color_element(&picker, &text.get_primary_color())
        .mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(
        state.borrow().color_slot(),
        hoshi_controller::ColorSlot::Primary
    );
    let secondary = state.borrow().secondary_color();
    color_element(&picker, &text.get_swap_colors_label())
        .mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(state.borrow().primary_color(), secondary);
    color_element(&picker, &text.get_reset_colors_label())
        .mock_single_click(slint::platform::PointerEventButton::Left);
    assert_eq!(state.borrow().primary_color(), Color::rgba(0, 0, 0, 255));
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn more_less_sync_hosts_resize_preserve_origin_and_keep_wheel_color() {
    use i_slint_backend_testing::AccessibleRole;
    let (ui, state, picker) = compact_app();
    picker.invoke_set_rgba(12, 34, 56, 128);
    let size = picker.get_wheel_size();
    let point = (
        picker.get_wheel_left() + size - 0.01,
        picker.get_wheel_top() + size / 2.,
    );
    pointer(&picker, point.0, point.1, true);
    pointer(&picker, point.0, point.1, false);
    let chosen = state.borrow().primary_color();
    let compact = picker.window().size();
    let origin = picker.window().position();
    let text = picker.global::<ColorsText>();
    color_element(&picker, &text.get_colors_more())
        .mock_single_click(slint::platform::PointerEventButton::Left);
    picker.window().take_snapshot().unwrap();
    assert!(picker.get_expanded() && ui.get_colors_expanded());
    assert_eq!(state.borrow().primary_color(), chosen);
    let expanded = picker.window().size();
    assert!(expanded.width > compact.width && expanded.height > compact.height);
    assert_eq!(picker.window().position(), origin);
    let red = channel_control(&picker, "R", AccessibleRole::Slider);
    red.invoke_accessible_increment_action();
    assert_eq!(state.borrow().primary_color().r, chosen.r + 1);
    color_element(&picker, &text.get_colors_less())
        .mock_single_click(slint::platform::PointerEventButton::Left);
    picker.window().take_snapshot().unwrap();
    assert!(!picker.get_expanded() && !ui.get_colors_expanded());
    assert_eq!(picker.window().size(), compact);
    assert_eq!(picker.window().position(), origin);
    assert_eq!(state.borrow().document().undo_len(), 0);
    picker.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn spanish_compact_header_controls_fit_inside_the_window() {
    const NAME: &str = "colors::spanish_compact_header_controls_fit_inside_the_window";
    if std::env::var("HOSHI_SPANISH_COMPACT_CHILD").as_deref() != Ok("1") {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--test-threads=1"])
            .env("HOSHI_LOCALE", "es-ES")
            .env("HOSHI_SPANISH_COMPACT_CHILD", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("running 1 test"));
        return;
    }
    use hoshi_desktop::Translations;
    let (ui, _, picker) = compact_app();
    let text = picker.global::<Translations>();
    let colors = picker.global::<ColorsText>();
    assert_eq!(colors.get_colors_more(), "Más >>");
    let bounds = picker.window().size();
    for label in [
        colors.get_colors_more(),
        text.get_primary_color(),
        text.get_secondary_color(),
        text.get_swap_colors_label(),
        text.get_reset_colors_label(),
        text.get_close_panel(),
    ] {
        let element = color_element(&picker, &label);
        let point = element.absolute_position();
        let size = element.size();
        assert!(point.x >= 0. && point.y >= 0.);
        assert!(
            point.x + size.width <= bounds.width as f32 + 0.5,
            "clipped {label}"
        );
        assert!(
            point.y + size.height <= bounds.height as f32 + 0.5,
            "clipped {label}"
        );
    }
    picker.hide().unwrap();
    ui.hide().unwrap();
}
