use hoshi_desktop::{AppWindow, PasteCanvasChoice};
use slint::{
    ComponentHandle, LogicalSize,
    platform::{Key, WindowEvent},
};
use std::{cell::Cell, rc::Rc, time::Duration};

fn window() -> AppWindow {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui
}

fn tap(ui: &AppWindow, key: Key) {
    i_slint_backend_testing::mock_elapsed_time(Duration::ZERO);
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

#[test]
fn opening_focuses_cancel_and_escape_still_cancels() {
    let ui = window();
    let cancelled = Rc::new(Cell::new(false));
    let result = Rc::clone(&cancelled);
    ui.on_cancel_open(move || result.set(true));
    ui.set_opening_title("image.png".into());
    assert!(ui.get_opening_visible());

    for key in [Key::Space, Key::Escape] {
        tap(&ui, key);
        assert!(cancelled.take());
    }
}

#[test]
fn save_defaults_to_cancel_and_tabs_in_visual_order() {
    let ui = window();
    let response = Rc::new(Cell::new(None));
    let result = Rc::clone(&response);
    ui.on_file_prompt_response(move |choice| result.set(Some(choice)));
    ui.set_file_prompt_visible(true);

    // The callback records the choice without closing the prompt.
    tap(&ui, Key::Return);
    assert_eq!(response.take(), Some(2));
    tap(&ui, Key::Escape);
    assert_eq!(response.take(), Some(2));

    tap(&ui, Key::Tab);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(0)); // Save
    tap(&ui, Key::Tab);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(1)); // Don't Save
    tap(&ui, Key::Backtab);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(0));
    tap(&ui, Key::Backtab);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(2));
}

#[test]
fn file_error_focuses_ok_and_enter_dismisses() {
    let ui = window();
    for key in [Key::Return, Key::Space, Key::Escape] {
        ui.set_file_error("image.png".into());
        tap(&ui, key);
        assert!(ui.get_file_error().is_empty());
        i_slint_backend_testing::mock_elapsed_time(Duration::ZERO);
    }
}

#[test]
fn paste_canvas_focuses_cancel() {
    let ui = window();
    let response = Rc::new(Cell::new(None));
    let result = Rc::clone(&response);
    ui.on_paste_canvas_response(move |choice| result.set(Some(choice)));
    ui.set_paste_canvas_visible(true);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(PasteCanvasChoice::Cancel));
    tap(&ui, Key::Tab);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(PasteCanvasChoice::Expand));
    tap(&ui, Key::Escape);
    assert_eq!(response.take(), Some(PasteCanvasChoice::Cancel));
}

#[test]
fn save_configuration_focuses_cancel_before_save() {
    let ui = window();
    let response = Rc::new(Cell::new(None));
    let result = Rc::clone(&response);
    ui.on_confirm_save_configuration(move |save| result.set(Some(save)));
    ui.set_save_config_jpeg(true);
    ui.set_save_config_visible(true);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(false));
    tap(&ui, Key::Tab);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(true));
    tap(&ui, Key::Tab);
    tap(&ui, Key::UpArrow);
    assert_eq!(ui.get_save_quality(), 96);
    tap(&ui, Key::Backtab);
    tap(&ui, Key::Space);
    assert_eq!(response.take(), Some(true));
    tap(&ui, Key::Escape);
    assert_eq!(response.take(), Some(false));
}
