use hoshi_controller::{FillPattern, LineStyle};
use hoshi_desktop::{ToolOptionsState, create_app};
use i_slint_backend_testing::ElementHandle;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, LogicalSize};

fn key(ui: &impl ComponentHandle, text: impl Into<slint::SharedString>, pressed: bool) {
    let text = text.into();
    ui.window().dispatch_event(if pressed {
        WindowEvent::KeyPressed { text }
    } else {
        WindowEvent::KeyReleased { text }
    });
}
#[test]
fn rendering_controls_update_preview_defaults_and_preserve_text_focus() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    let options = ui.global::<ToolOptionsState>();
    options.invoke_select_shape_mode(2);
    ui.invoke_pointer_down(40., 50.);
    ui.invoke_pointer_move(200., 150.);
    ui.invoke_pointer_up(200., 150.);
    let original = state.borrow().composite();
    options.invoke_edit_stroke_width_pixels(0.01);
    assert_eq!(state.borrow().stroke_width_pixels(), 0.01);
    options.invoke_edit_stroke_width_pixels(6.5);
    assert_eq!(state.borrow().stroke_width_pixels(), 6.5);
    assert_ne!(state.borrow().composite(), original);
    options.invoke_select_line_style(3);
    assert_eq!(state.borrow().line_style(), LineStyle::DashDot);
    options.invoke_select_fill_pattern(7);
    assert_eq!(state.borrow().fill_pattern(), FillPattern::Checkerboard);
    options.invoke_toggle_shape_antialiasing(false);
    assert!(!state.borrow().antialiasing());
    assert_eq!(
        state.borrow().document().undo_len(),
        0,
        "preview adjustments must not commit"
    );
    assert!(state.borrow().document().active_shape().is_some());
    ui.window().take_snapshot().unwrap();
    // Actual decimal input keeps the trailing decimal point until typing finishes.
    ElementHandle::find_by_accessible_label(&ui, "Outline width in canvas pixels")
        .find(|element| element.accessible_value().is_some())
        .unwrap()
        .mock_single_click(slint::platform::PointerEventButton::Left);
    key(&ui, Key::Control, true);
    key(&ui, "a", true);
    key(&ui, "a", false);
    key(&ui, Key::Control, false);
    for character in ["3", ".", "2", "5"] {
        key(&ui, character, true);
        key(&ui, character, false);
    }
    assert_eq!(state.borrow().stroke_width_pixels(), 3.25);
    key(&ui, "]", true);
    key(&ui, "]", false);
    assert_eq!(
        state.borrow().stroke_width_pixels(),
        3.25,
        "brackets in a text field must not run canvas shortcuts"
    );
    ui.invoke_focus_canvas();
    key(&ui, "]", true);
    key(&ui, "]", false);
    assert_eq!(state.borrow().stroke_width_pixels(), 4.25);
    key(&ui, Key::Control, true);
    key(&ui, "]", true);
    key(&ui, "]", false);
    key(&ui, Key::Control, false);
    assert_eq!(state.borrow().stroke_width_pixels(), 9.25);
    ui.invoke_action(2);
    assert_eq!(state.borrow().document().undo_len(), 1);
    let point = |x, y| {
        (
            ui.get_offset_x() + x * ui.get_zoom(),
            ui.get_offset_y() + y * ui.get_zoom(),
        )
    };
    let start = point(230., 50.);
    let end = point(350., 150.);
    ui.invoke_pointer_down(start.0, start.1);
    ui.invoke_pointer_move(end.0, end.1);
    ui.invoke_pointer_up(end.0, end.1);
    assert_eq!(state.borrow().stroke_width_pixels(), 9.25);
    assert_eq!(state.borrow().line_style(), LineStyle::DashDot);
    assert_eq!(state.borrow().fill_pattern(), FillPattern::Checkerboard);
    assert!(!state.borrow().antialiasing());
    let next = state.borrow().document().active_shape().unwrap();
    assert_eq!(next.rendering.line_style, LineStyle::DashDot);
    assert_eq!(next.rendering.fill_pattern, FillPattern::Checkerboard);
    assert!(!next.rendering.antialias);
    assert!(matches!(
        next.style,
        hoshi_core::ShapeStyle::Both { width: 9.25, .. }
    ));

    ui.hide().unwrap();
}
