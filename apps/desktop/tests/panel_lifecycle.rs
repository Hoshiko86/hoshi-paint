use hoshi_desktop::{Translations, create_app_with_all_panels, files};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalSize};

fn key(window: &slint::Window, text: impl Into<slint::SharedString>) {
    let text = text.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}
#[test]
fn pending_properties_are_saved_and_auxiliary_windows_close_for_modals_and_exit() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let app = create_app_with_all_panels().unwrap();
    let (ui, state, colors) = (app.ui, app.controller, app.colors);
    ui.set_in_window_panels(false);
    ui.window().set_size(LogicalSize::new(1120., 760.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    ui.invoke_show_colors();
    assert!(colors.window().is_visible());
    ui.invoke_show_image_settings(hoshi_desktop::ImageDialog::CanvasSize);
    assert!(!colors.window().is_visible());
    assert!(ui.get_modal_visible());
    ui.invoke_close_image_settings();
    ui.invoke_show_colors();
    ui.invoke_show_about();
    assert!(!colors.window().is_visible());
    assert!(ui.get_modal_visible());
    key(ui.window(), Key::Escape);
    ui.invoke_pointer_down(40., 50.);
    ui.invoke_pointer_move(120., 90.);
    ui.invoke_pointer_up(120., 90.);
    ui.invoke_show_colors();
    let more = ui.global::<Translations>().get_more_options();
    ElementHandle::find_by_accessible_label(&ui, &more)
        .find(|item| item.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, "Shape width")
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    key(ui.window(), "a");
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    for character in ["3", "0", "0"] {
        key(ui.window(), character);
    }
    assert_eq!(
        state.borrow().document().active_shape().unwrap().width,
        80,
        "typing alone is not yet applied"
    );
    let outside = slint::LogicalPosition::new(0., 0.);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: outside,
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: outside,
        button: PointerEventButton::Left,
    });
    assert_eq!(state.borrow().document().active_shape().unwrap().width, 300);
    let path = std::env::temp_dir().join(format!(
        "hoshi-panel-save-{}-{}.hoshi",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    ui.invoke_save_document_as(path.to_string_lossy().into_owned().into());
    assert!(
        !ui.get_modal_visible(),
        "save should complete without a prompt"
    );
    let saved = files::load(&path, "Background").unwrap();
    assert_eq!(
        saved.composite_pixel(339, 70, false).a,
        255,
        "Save must include the pending width before committing pixels"
    );
    assert!(
        colors.window().is_visible(),
        "saving an existing-format path does not dismiss tool windows"
    );
    assert!(!state.borrow().any_dirty());
    ui.invoke_file_action(hoshi_desktop::FileAction::Exit);
    assert!(!ui.window().is_visible());
    assert!(
        !colors.window().is_visible(),
        "Exit must not leave an orphan floating tool window"
    );
    std::fs::remove_file(path).unwrap();
}
