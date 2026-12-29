use hoshi_desktop::{
    AppPanels, AppWindow, ImageDialog, Translations, create_app_with_all_panels,
    create_app_with_dialogs, documents::FileDialogs, files,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, PointerEventButton, WindowEvent, update_timers_and_animations};
use slint::{ComponentHandle, LogicalSize};
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn key(window: &slint::Window, text: impl Into<slint::SharedString>) {
    let text = text.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

fn init_backend() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
}

fn open_panels(ui: &AppWindow) {
    ui.set_in_window_panels(false);
    ui.show().unwrap();
    ui.invoke_show_tools();
    ui.invoke_show_colors();
    ui.invoke_show_history();
    ui.invoke_show_layers();
    assert_eq!(visibility(ui), [true; 4]);
}

fn visibility(ui: &AppWindow) -> [bool; 4] {
    [
        ui.get_tools_visible(),
        ui.get_colors_visible(),
        ui.get_history_visible(),
        ui.get_layers_visible(),
    ]
}

fn app() -> AppPanels {
    init_backend();
    let app = create_app_with_all_panels().unwrap();
    open_panels(&app.ui);
    assert_panels(&app, [true; 4]);
    app
}

fn assert_panels(app: &AppPanels, expected: [bool; 4]) {
    update_timers_and_animations();
    assert_eq!(visibility(&app.ui), expected);
    assert_eq!(
        [
            app.tools.window().is_visible(),
            app.colors.window().is_visible(),
            app.history.window().is_visible(),
            app.layers.window().is_visible(),
        ],
        expected
    );
}

struct ImportDialog(PathBuf);

impl FileDialogs for ImportDialog {
    fn open(&self, _: &slint::Window) -> Option<Vec<PathBuf>> {
        Some(vec![self.0.clone()])
    }

    fn save(&self, _: &slint::Window, _: &Path) -> Option<PathBuf> {
        None
    }
}

#[test]
fn failed_import_preserves_panels_across_the_error_prompt() {
    init_backend();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("invalid.png");
    std::fs::write(&path, b"invalid").unwrap();
    let (ui, _) = create_app_with_dialogs(Rc::new(ImportDialog(path))).unwrap();
    open_panels(&ui);
    ui.invoke_import_from_file();
    assert!(!ui.get_file_error().is_empty());
    // The command itself leaves panels alone until the deferred modal change.
    assert_eq!(visibility(&ui), [true; 4]);
    update_timers_and_animations();
    assert_eq!(visibility(&ui), [false; 4]);
    ui.invoke_dismiss_file_error();
    update_timers_and_animations();
    assert_eq!(visibility(&ui), [true; 4]);
}

#[test]
fn cycling_documents_keeps_panels_open() {
    let app = app();
    let ui = &app.ui;
    let first = app.controller.borrow().active_id();
    ui.invoke_show_image_settings(ImageDialog::NewImage);
    assert_panels(&app, [false; 4]);
    ui.global::<hoshi_desktop::ImageSettingsState>()
        .invoke_apply_image_settings();
    assert_ne!(app.controller.borrow().active_id(), first);
    assert_panels(&app, [true; 4]);
    ui.invoke_cycle_document(false);
    assert_eq!(app.controller.borrow().active_id(), first);
    assert_panels(&app, [true; 4]);
}

#[test]
fn cancel_resize_restores_all_panels() {
    let app = app();
    app.ui.invoke_show_image_settings(ImageDialog::Resize);
    assert_panels(&app, [false; 4]);
    app.ui.invoke_close_image_settings();
    assert_panels(&app, [true; 4]);
}

#[test]
fn cancel_layer_properties_keeps_history_closed() {
    let app = app();
    app.ui.invoke_close_history();
    app.ui.invoke_show_layer_properties();
    assert_panels(&app, [false; 4]);
    app.ui.invoke_cancel_layer_properties();
    assert_panels(&app, [true, true, false, true]);
}

#[test]
fn dismissing_an_open_error_restores_all_panels() {
    let app = app();
    let root = tempfile::tempdir().unwrap();
    app.ui.invoke_open_document(
        root.path()
            .join("missing.png")
            .to_string_lossy()
            .as_ref()
            .into(),
    );
    super::documents::wait_for_open(&app.ui);
    assert!(!app.ui.get_file_error().is_empty());
    assert_panels(&app, [false; 4]);
    app.ui.invoke_dismiss_file_error();
    assert_panels(&app, [true; 4]);
}

#[test]
fn pending_properties_are_saved_and_auxiliary_windows_close_for_modals_and_exit() {
    init_backend();
    let app = create_app_with_all_panels().unwrap();
    let (ui, state, colors) = (app.ui, app.controller, app.colors);
    ui.set_in_window_panels(false);
    ui.window().set_size(LogicalSize::new(1120., 760.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    ui.invoke_show_colors();
    assert!(colors.window().is_visible());
    ui.invoke_show_image_settings(ImageDialog::CanvasSize);
    update_timers_and_animations();
    assert!(!colors.window().is_visible());
    assert!(ui.get_modal_visible());
    ui.invoke_close_image_settings();
    update_timers_and_animations();
    assert!(colors.window().is_visible());
    ui.invoke_show_about();
    update_timers_and_animations();
    assert!(!colors.window().is_visible());
    assert!(ui.get_modal_visible());
    key(ui.window(), Key::Escape);
    update_timers_and_animations();
    assert!(colors.window().is_visible());
    let point = |x, y| {
        (
            ui.get_offset_x() + x * ui.get_zoom(),
            ui.get_offset_y() + y * ui.get_zoom(),
        )
    };
    let start = point(40., 50.);
    let end = point(120., 90.);
    ui.invoke_pointer_down(start.0, start.1);
    ui.invoke_pointer_move(end.0, end.1);
    ui.invoke_pointer_up(end.0, end.1);
    assert!(ui.get_has_shape());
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
