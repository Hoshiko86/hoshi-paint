use hoshi_controller::Color;
use hoshi_desktop::create_app;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

#[test]
fn resize_width_field_reflects_changes_to_image_settings_state() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _) = create_app().unwrap();
    ui.show().unwrap();
    ui.invoke_show_image_settings(hoshi_desktop::ImageDialog::Resize);

    let label = ui.global::<hoshi_desktop::DialogsText>().get_image_width();
    let width = i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, &label)
        .find(|element| element.accessible_value().is_some())
        .unwrap();
    ui.global::<hoshi_desktop::ImageSettingsState>()
        .set_image_width_text("731".into());
    assert_eq!(width.accessible_value().as_deref(), Some("731"));
    ui.hide().unwrap();
}

#[test]
fn image_dialogs_validate_cancel_and_apply_with_real_shortcuts_and_dynamic_canvas_bounds() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    let settings = ui.global::<hoshi_desktop::ImageSettingsState>();
    ui.window().set_size(LogicalSize::new(1120., 760.));
    ui.show().unwrap();
    ui.invoke_show_image_settings(hoshi_desktop::ImageDialog::NewImage);
    settings.invoke_select_image_aspect(false);
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Width, "96".into());
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Height, "64".into());
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Resolution, "144".into());
    settings.set_image_background(1);
    settings.invoke_apply_image_settings();
    assert_eq!(
        settings.get_image_dialog_kind(),
        hoshi_desktop::ImageDialog::Closed
    );
    assert_eq!((ui.get_image_width(), ui.get_image_height()), (96, 64));
    assert_eq!(state.borrow().document().resolution(), 144.);
    assert_eq!(
        (
            ui.get_canvas_image().size().width,
            ui.get_canvas_image().size().height
        ),
        (96, 64)
    );
    ui.window().take_snapshot().unwrap();
    ui.invoke_close_tools();
    let point = |x, y| LogicalPosition::new(ui.get_canvas_left() + x, ui.get_canvas_top() + y);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: point(10., 10.),
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: point(30., 20.),
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: point(30., 20.),
        button: PointerEventButton::Left,
    });
    let shape = state.borrow().document().active_shape();
    // The actual canvas shortcut must open Resize and move focus into the dialog.
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "r".into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "r".into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    assert_eq!(
        settings.get_image_dialog_kind(),
        hoshi_desktop::ImageDialog::Resize
    );
    ui.window().take_snapshot().unwrap();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    assert_eq!(
        settings.get_image_dialog_kind(),
        hoshi_desktop::ImageDialog::Closed
    );
    assert_eq!(state.borrow().document().active_shape(), shape);
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.invoke_show_image_settings(hoshi_desktop::ImageDialog::Resize);
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Width, "99999999".into());
    settings.invoke_apply_image_settings();
    assert_eq!(
        settings.get_image_dialog_kind(),
        hoshi_desktop::ImageDialog::Resize
    );
    assert!(!settings.get_image_error().is_empty());
    assert_eq!(state.borrow().document().active_shape(), shape);
    assert_eq!(state.borrow().document().undo_len(), 0);
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Width, "48".into());
    assert_eq!(settings.get_image_height_text(), "32");
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Resolution, "300".into());
    settings.invoke_apply_image_settings();
    assert_eq!(
        settings.get_image_dialog_kind(),
        hoshi_desktop::ImageDialog::Closed
    );
    assert_eq!((ui.get_image_width(), ui.get_image_height()), (48, 32));
    assert_eq!(state.borrow().document().undo_len(), 2);
    assert_eq!(state.borrow().document().resolution(), 300.);
    ui.invoke_action(0);
    assert_eq!((ui.get_image_width(), ui.get_image_height()), (96, 64));
    assert_eq!(state.borrow().document().resolution(), 144.);
    ui.invoke_action(1);
    ui.invoke_image_command(2);
    assert_eq!((ui.get_image_width(), ui.get_image_height()), (32, 48));
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "R".into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: "R".into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    assert_eq!(
        settings.get_image_dialog_kind(),
        hoshi_desktop::ImageDialog::CanvasSize
    );

    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Width, "64".into());
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Height, "64".into());
    settings.set_image_anchor(8);
    settings.invoke_apply_image_settings();
    assert_eq!((ui.get_image_width(), ui.get_image_height()), (64, 64));
    let snapshot = ui.window().take_snapshot().unwrap();
    let view = state.borrow().viewport();
    let x = (f64::from(ui.get_canvas_left()) + view.offset_x + 70.).round() as usize;
    let y = (f64::from(ui.get_canvas_top()) + view.offset_y + 30.).round() as usize;
    let pixel = snapshot.as_slice()[y * snapshot.width() as usize + x];
    assert_eq!(
        slint::Color::from_rgb_u8(pixel.r, pixel.g, pixel.b),
        ui.get_pasteboard_color(),
        "pixels beyond the resized image must show the canvas pasteboard"
    );
    // Unit switching and percentage previews never mutate the image before Apply.
    ui.invoke_show_image_settings(hoshi_desktop::ImageDialog::Resize);
    settings.invoke_select_image_units(1);
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Width, "0.5".into());
    assert!(settings.get_image_summary().starts_with("150 × 150 pixels"));
    ui.invoke_close_image_settings();
    assert_eq!(state.borrow().document().width(), 64);
    ui.invoke_show_image_settings(hoshi_desktop::ImageDialog::Resize);
    settings.invoke_select_image_percentage(true);
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Percent, "50".into());
    settings.invoke_apply_image_settings();
    assert_eq!((ui.get_image_width(), ui.get_image_height()), (32, 32));
    assert_eq!(state.borrow().primary_color(), Color::rgba(0, 0, 0, 255));
    // Physical-unit formatting must round-trip tiny sizes at high resolutions.
    ui.invoke_show_image_settings(hoshi_desktop::ImageDialog::NewImage);
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Width, "1".into());
    settings.invoke_edit_image_setting(hoshi_desktop::ImageField::Resolution, "100000".into());
    settings.invoke_select_image_units(1);
    assert_eq!(settings.get_image_width_text(), "0.00001");
    settings.invoke_apply_image_settings();
    assert_eq!((ui.get_image_width(), ui.get_image_height()), (1, 1));
    assert_eq!(state.borrow().document().resolution(), 100000.);
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.hide().unwrap();
}

#[test]
fn image_dialog_shortcuts_select_enum_variants_and_cancel_closes() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, _) = create_app().unwrap();
    let settings = ui.global::<hoshi_desktop::ImageSettingsState>();
    ui.show().unwrap();
    ui.invoke_close_image_settings();
    for (shift, expected) in [
        (false, hoshi_desktop::ImageDialog::Resize),
        (true, hoshi_desktop::ImageDialog::CanvasSize),
    ] {
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        if shift {
            ui.window().dispatch_event(WindowEvent::KeyPressed {
                text: Key::Shift.into(),
            });
        }
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: "r".into() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: "r".into() });
        if shift {
            ui.window().dispatch_event(WindowEvent::KeyReleased {
                text: Key::Shift.into(),
            });
        }
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        assert_eq!(settings.get_image_dialog_kind(), expected);
        ui.window().take_snapshot().unwrap();
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Escape.into(),
        });
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Escape.into(),
        });
        assert_eq!(
            settings.get_image_dialog_kind(),
            hoshi_desktop::ImageDialog::Closed
        );
    }
    ui.hide().unwrap();
}

#[test]
fn canvas_size_fills_only_the_new_background_area() {
    use hoshi_desktop::{ImageDialog, ImageField};

    i_slint_backend_testing::init_no_event_loop();
    let (ui, state) = create_app().unwrap();
    let settings = ui.global::<hoshi_desktop::ImageSettingsState>();
    state.borrow_mut().add_layer("overlay").unwrap();
    let mut colors = state.borrow().colors();
    colors.primary = Color::rgba(12, 34, 56, 78);
    colors.secondary = Color::rgba(90, 87, 65, 43);
    state.borrow_mut().set_colors(colors).unwrap();

    for (choice, expected) in [
        (0, Color::TRANSPARENT),
        (1, colors.primary),
        (2, colors.secondary),
        (3, Color::rgba(255, 255, 255, 255)),
        (4, Color::rgba(0, 0, 0, 255)),
    ] {
        let width = state.borrow().document().width();
        let original = state.borrow().document().layers()[0].pixels().get(0, 0);
        ui.invoke_show_image_settings(ImageDialog::CanvasSize);
        assert_eq!(settings.get_image_background(), 0);
        settings.set_image_anchor(0);
        settings.invoke_edit_image_setting(ImageField::Width, (width + 1).to_string().into());
        settings.set_image_background(choice);
        settings.invoke_apply_image_settings();
        assert_eq!(settings.get_image_dialog_kind(), ImageDialog::Closed);
        let workspace = state.borrow();
        let document = workspace.document();
        assert_eq!(document.width(), width + 1);
        let layers = document.layers();
        assert_eq!(layers[0].pixels().get(0, 0), original);
        assert_eq!(layers[0].pixels().get(width, 0), expected);
        assert_eq!(layers[1].pixels().get(width, 0), Color::TRANSPARENT);
    }
}

#[test]
fn canvas_size_rejects_an_out_of_range_fill_choice() {
    use hoshi_desktop::{ImageDialog, ImageField};

    i_slint_backend_testing::init_no_event_loop();
    let (ui, state) = create_app().unwrap();
    let settings = ui.global::<hoshi_desktop::ImageSettingsState>();
    let width = state.borrow().document().width();
    ui.invoke_show_image_settings(ImageDialog::CanvasSize);
    settings.invoke_edit_image_setting(ImageField::Width, (width + 1).to_string().into());
    settings.set_image_background(5);
    settings.invoke_apply_image_settings();
    assert_eq!(settings.get_image_dialog_kind(), ImageDialog::CanvasSize);
    assert_eq!(state.borrow().document().width(), width);
    let error = settings.get_image_error();
    assert!(
        [
            include_str!("../i18n/en-US/dialogs.json"),
            include_str!("../i18n/es-ES/dialogs.json"),
        ]
        .iter()
        .any(|catalog| {
            let entries: serde_json::Value = serde_json::from_str(catalog).unwrap();
            entries["image_error_invalid_choice"] == error.as_str()
        })
    );
}
