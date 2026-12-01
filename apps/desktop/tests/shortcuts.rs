use hoshi_desktop::{
    AppPanels, AppWindow, ImageDialog, PanelPlacement, Translations, refresh_workspace,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::Cell, rc::Rc};

fn app() -> AppPanels {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let app = hoshi_desktop::create_app_with_all_panels().unwrap();
    app.ui.window().set_size(LogicalSize::new(1120., 850.));
    app.ui.show().unwrap();
    app.ui.window().take_snapshot().unwrap();
    app
}

fn key(ui: &AppWindow, text: impl Into<SharedString>, pressed: bool) {
    let text = text.into();
    ui.window().dispatch_event(if pressed {
        WindowEvent::KeyPressed { text }
    } else {
        WindowEvent::KeyReleased { text }
    });
}

fn tap(ui: &AppWindow, text: impl Into<SharedString>) {
    let text = text.into();
    key(ui, text.clone(), true);
    key(ui, text, false);
}

fn canvas_point(ui: &AppWindow, x: f32, y: f32) -> LogicalPosition {
    LogicalPosition::new(ui.get_canvas_left() + x, ui.get_canvas_top() + y)
}

fn press(ui: &AppWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
}

fn release(ui: &AppWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

fn draw_rectangle(app: &AppPanels) {
    let ui = &app.ui;
    let end = canvas_point(ui, 120., 90.);
    press(ui, canvas_point(ui, 40., 50.));
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: end });
    release(ui, end);
    assert!(app.controller.borrow().document().active_shape().is_some());
}

#[test]
fn shortcuts_reach_the_application_from_a_docked_panel_button() {
    let app = app();
    let ui = &app.ui;
    ui.invoke_set_layers_placement(PanelPlacement::Right);
    ui.invoke_show_layers();
    ui.window().take_snapshot().unwrap();
    draw_rectangle(&app);
    ui.invoke_action(2);
    assert_eq!(app.controller.borrow().document().undo_len(), 1);

    // Keep Add focusable without changing the shape history under test.
    let clicks = Rc::new(Cell::new(0));
    let observed = clicks.clone();
    ui.on_layer_add(move || observed.set(observed.get() + 1));
    let label = ui.global::<Translations>().get_layer_add();
    ElementHandle::find_by_accessible_label(ui, &label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    tap(ui, Key::Space);
    assert_eq!(clicks.get(), 2);

    let primary = app.controller.borrow().primary_color();
    let secondary = app.controller.borrow().secondary_color();
    assert_ne!(primary, secondary);
    tap(ui, "x");
    assert_eq!(app.controller.borrow().primary_color(), secondary);
    assert_eq!(app.controller.borrow().secondary_color(), primary);
    key(ui, Key::Control, true);
    tap(ui, "z");
    key(ui, Key::Control, false);
    assert_eq!(app.controller.borrow().document().undo_len(), 0);
    assert_eq!(app.controller.borrow().document().redo_len(), 1);
    ui.hide().unwrap();
}

#[test]
fn layer_name_keeps_text_input_and_escape_does_not_commit() {
    let app = app();
    let ui = &app.ui;
    draw_rectangle(&app);
    let position = LogicalPosition::new(
        ui.get_layer_input_left() + 50.,
        ui.get_layer_input_top() + 12.,
    );
    press(ui, position);
    release(ui, position);
    tap(ui, Key::Escape);
    assert!(app.controller.borrow().document().active_shape().is_some());
    assert_eq!(app.controller.borrow().document().undo_len(), 0);

    let primary = app.controller.borrow().primary_color();
    let secondary = app.controller.borrow().secondary_color();
    assert!(!ui.get_layer_edit_text().contains('x'));
    tap(ui, "x");
    assert!(ui.get_layer_edit_text().contains('x'));
    assert_eq!(app.controller.borrow().primary_color(), primary);
    assert_eq!(app.controller.borrow().secondary_color(), secondary);

    let action = Rc::new(Cell::new(None));
    let observed = action.clone();
    ui.on_file_action(move |value| observed.set(Some(value)));
    key(ui, Key::Control, true);
    tap(ui, "s");
    key(ui, Key::Control, false);
    assert_eq!(action.get(), Some(hoshi_desktop::FileAction::Save));
    ui.hide().unwrap();
}

#[test]
fn about_blocks_the_dispatcher_without_changing_the_document() {
    let app = app();
    draw_rectangle(&app);
    app.ui.invoke_action(2);
    app.ui.invoke_show_about();
    assert!(app.ui.get_modal_visible());
    let pixels = app.controller.borrow().composite();
    assert!(
        !app.ui
            .invoke_shortcut("z".into(), true, false, false, false)
    );
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    assert_eq!(app.controller.borrow().composite(), pixels);
    app.ui.hide().unwrap();
}

#[test]
fn unmatched_chords_and_resize_without_a_document_are_rejected() {
    let app = app();
    let ui = &app.ui;
    let opens = Rc::new(Cell::new(0));
    let observed = opens.clone();
    ui.on_file_action(move |_| observed.set(observed.get() + 1));
    assert!(!ui.invoke_shortcut("O".into(), true, true, false, false));
    assert_eq!(opens.get(), 0);

    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(ui, &app.controller);
    assert!(!ui.get_has_document());
    assert!(!ui.invoke_shortcut("r".into(), true, false, false, false));
    assert!(!ui.invoke_shortcut("R".into(), true, true, false, false));
    assert_eq!(ui.get_image_dialog_kind(), ImageDialog::Closed);
    ui.hide().unwrap();
}

#[test]
fn escape_ends_a_space_pan_before_it_can_commit_the_active_shape() {
    let app = app();
    let ui = &app.ui;
    draw_rectangle(&app);
    let origin = canvas_point(ui, 200., 220.);
    key(ui, Key::Space, true);
    press(ui, origin);
    assert!(app.controller.borrow().is_dragging());
    tap(ui, Key::Escape);
    assert!(!app.controller.borrow().is_dragging());
    assert!(app.controller.borrow().document().active_shape().is_some());
    assert_eq!(app.controller.borrow().document().undo_len(), 0);
    release(ui, origin);
    key(ui, Key::Space, false);

    tap(ui, Key::Escape);
    assert!(app.controller.borrow().document().active_shape().is_none());
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    ui.hide().unwrap();
}
