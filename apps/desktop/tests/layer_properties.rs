use hoshi_core::{Color, HistoryLabel};
use hoshi_desktop::{AppPanels, LayerPropertiesState, LayersText, Translations, refresh_workspace};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize,
    platform::{Key, PointerEventButton, WindowEvent},
};

fn app() -> AppPanels {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let app = hoshi_desktop::create_app_with_all_panels().unwrap();
    app.ui.window().set_size(LogicalSize::new(1120., 850.));
    app.ui.show().unwrap();
    app.ui.window().take_snapshot().unwrap();
    app
}
fn button(ui: &impl ComponentHandle, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
}
fn click(ui: &impl ComponentHandle, label: &str) {
    ui.window().take_snapshot().unwrap();
    button(ui, label).mock_single_click(PointerEventButton::Left);
}
fn key(ui: &impl ComponentHandle, value: Key) {
    let text: slint::SharedString = value.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}
fn rectangle(app: &AppPanels) {
    let (a, b) = {
        let c = app.controller.borrow();
        (
            c.viewport().to_logical(1., 1.),
            c.viewport().to_logical(7., 7.),
        )
    };
    app.ui.invoke_pointer_down(a.0 as f32, a.1 as f32);
    app.ui.invoke_pointer_move(b.0 as f32, b.1 as f32);
    app.ui.invoke_pointer_up(b.0 as f32, b.1 as f32);
    assert!(app.controller.borrow().document().active_shape().is_some());
}
#[test]
fn combined_properties_make_one_labelled_entry_and_one_ui_undo_restores_them() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    app.ui.invoke_show_layers();
    let labels = app.ui.global::<LayersText>();
    click(app.layers.as_ref(), &labels.get_layer_properties());
    assert!(properties.get_layer_properties_open() && app.ui.get_modal_visible());
    let before = app.controller.borrow().document().snapshot();
    let length = app.controller.borrow().document().undo_len();
    properties.set_layer_properties_visible(false);
    properties.set_layer_properties_opacity(128);
    assert_eq!(app.controller.borrow().document().snapshot(), before);
    click(&app.ui, &app.ui.global::<Translations>().get_ok());
    assert!(!properties.get_layer_properties_open());
    {
        let c = app.controller.borrow();
        let d = c.document();
        assert_eq!(d.layers()[0].opacity(), 128);
        assert!(!d.layers()[0].visible());
        assert_eq!(d.undo_len(), length + 1);
        assert_eq!(
            d.history_step(d.history_position()).unwrap().label,
            HistoryLabel::LayerProperties
        );
    }
    app.ui.invoke_action(0);
    assert_eq!(app.controller.borrow().document().snapshot(), before);
    assert_eq!(app.controller.borrow().document().undo_len(), length);
}
#[test]
fn applying_opacity_from_global_changes_the_selected_layer_in_one_history_step() {
    let app = app();
    let length = app.controller.borrow().document().undo_len();
    app.ui.invoke_show_layer_properties();
    let properties = app.ui.global::<LayerPropertiesState>();
    assert!(properties.get_layer_properties_open());
    properties.set_layer_properties_opacity(87);
    app.ui.invoke_apply_layer_properties();

    let controller = app.controller.borrow();
    let document = controller.document();
    assert_eq!(document.layers()[document.selected_layer()].opacity(), 87);
    assert_eq!(document.undo_len(), length + 1);
}
#[test]
fn cancel_and_escape_discard_drafts_without_history_or_document_changes() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    let before = app.controller.borrow().document().snapshot();
    let length = app.controller.borrow().document().undo_len();
    for escape in [false, true] {
        app.ui.invoke_show_layer_properties();
        properties.set_layer_properties_visible(false);
        properties.set_layer_properties_opacity(100);
        if escape {
            key(&app.ui, Key::Escape);
        } else {
            click(&app.ui, &app.ui.global::<Translations>().get_cancel());
        }
        assert!(!properties.get_layer_properties_open());
        assert!(!app.ui.get_modal_visible());
        assert_eq!(app.controller.borrow().document().snapshot(), before);
        assert_eq!(app.controller.borrow().document().undo_len(), length);
    }
}
#[test]
fn unchanged_ok_is_a_noop_even_with_an_active_shape() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    for active in [false, true] {
        if active {
            rectangle(&app);
        }
        let length = app.controller.borrow().document().undo_len();
        let shape = app.controller.borrow().document().active_shape();
        app.ui.invoke_show_layer_properties();
        key(&app.ui, Key::Return);
        assert!(!properties.get_layer_properties_open());
        assert_eq!(app.controller.borrow().document().undo_len(), length);
        assert_eq!(app.controller.borrow().document().active_shape(), shape);
    }
}
#[test]
fn ok_commits_the_live_rectangle_before_properties_while_cancel_keeps_it_active() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    rectangle(&app);
    let shape = app.controller.borrow().document().active_shape();
    let length = app.controller.borrow().document().undo_len();
    app.ui.invoke_show_layer_properties();
    properties.set_layer_properties_opacity(128);
    app.ui.invoke_cancel_layer_properties();
    assert_eq!(app.controller.borrow().document().active_shape(), shape);
    assert_eq!(app.controller.borrow().document().undo_len(), length);
    app.ui.invoke_show_layer_properties();
    properties.set_layer_properties_opacity(128);
    key(&app.ui, Key::Return);
    assert!(!properties.get_layer_properties_open());
    assert_eq!(app.controller.borrow().document().undo_len(), length + 2);
    assert!(app.controller.borrow().document().active_shape().is_none());
    assert_ne!(
        app.controller.borrow().document().layers()[0]
            .pixels()
            .get(3, 3)
            .a,
        0
    );
    app.ui.invoke_action(0);
    assert_eq!(
        app.controller.borrow().document().layers()[0].opacity(),
        255
    );
    app.ui.invoke_action(0);
    assert_eq!(
        app.controller.borrow().document().layers()[0]
            .pixels()
            .get(3, 3)
            .a,
        0
    );
}
fn double_click(ui: &impl ComponentHandle, label: &str) {
    ui.window().take_snapshot().unwrap();
    let e = button(ui, label);
    let p = e.absolute_position();
    let s = e.size();
    let position = LogicalPosition::new(p.x + s.width / 2., p.y + s.height / 2.);
    for _ in 0..2 {
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    }
}
#[test]
fn double_clicking_a_nonselected_name_selects_it_and_opens_its_values_in_both_floating_hosts() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    app.controller
        .borrow_mut()
        .set_layer_properties(0, false, 77)
        .unwrap();
    refresh_workspace(&app.ui, &app.controller);
    app.ui.invoke_layer_add();
    let name = app.controller.borrow().document().layers()[0]
        .name()
        .to_owned();
    for in_window in [true, false] {
        app.ui.set_in_window_panels(in_window);
        app.ui.invoke_layer_select(1);
        app.ui.invoke_show_layers();
        if !in_window {
            double_click(app.layers.as_ref(), &name);
        } else {
            double_click(&app.ui, &name);
        }
        assert_eq!(app.controller.borrow().document().selected_layer(), 0);
        assert!(properties.get_layer_properties_open());
        assert_eq!(properties.get_layer_properties_name(), name);
        assert!(!properties.get_layer_properties_visible());
        assert_eq!(properties.get_layer_properties_opacity(), 77);
        app.ui.invoke_cancel_layer_properties();
    }
}
#[test]
fn half_opacity_blends_over_an_opaque_layer_and_drafts_do_not_preview() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    app.controller
        .borrow_mut()
        .new_image(8, 8, 96., Color::rgba(255, 255, 255, 255))
        .unwrap();
    refresh_workspace(&app.ui, &app.controller);
    app.ui.invoke_layer_add();
    app.controller
        .borrow_mut()
        .set_primary_color(Color::rgba(255, 0, 0, 255))
        .unwrap();
    refresh_workspace(&app.ui, &app.controller);
    rectangle(&app);
    app.ui.invoke_action(2);
    let red = Color::rgba(255, 0, 0, 255);
    assert_eq!(
        app.controller
            .borrow()
            .document()
            .composite_pixel(3, 3, true),
        red
    );
    app.ui.invoke_show_layer_properties();
    properties.set_layer_properties_opacity(128);
    assert_eq!(
        app.controller
            .borrow()
            .document()
            .composite_pixel(3, 3, true),
        red
    );
    app.ui.invoke_apply_layer_properties();
    assert_eq!(
        app.controller
            .borrow()
            .document()
            .composite_pixel(3, 3, true),
        Color::rgba(255, 127, 127, 255)
    );
    app.ui.invoke_action(0);
    assert_eq!(
        app.controller
            .borrow()
            .document()
            .composite_pixel(3, 3, true),
        red
    );
}
#[test]
fn invalid_opacity_stays_open_and_modal_or_empty_workspaces_cannot_open() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    app.ui.set_file_prompt_visible(true);
    app.ui.invoke_show_layer_properties();
    assert!(!properties.get_layer_properties_open());
    app.ui.set_file_prompt_visible(false);
    app.ui.invoke_show_layer_properties();
    let before = app.controller.borrow().document().snapshot();
    let length = app.controller.borrow().document().undo_len();
    for value in [-1, 256, i32::MAX] {
        properties.set_layer_properties_visible(false);
        properties.set_layer_properties_opacity(value);
        app.ui.invoke_apply_layer_properties();
        assert!(properties.get_layer_properties_open());
        assert_eq!(app.controller.borrow().document().snapshot(), before);
        assert_eq!(app.controller.borrow().document().undo_len(), length);
    }
    properties.set_layer_properties_opacity(-1);
    click(&app.ui, &app.ui.global::<Translations>().get_ok());
    assert!(properties.get_layer_properties_open());
    key(&app.ui, Key::Escape);
    assert!(!properties.get_layer_properties_open());
    app.ui.invoke_cancel_layer_properties();
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(&app.ui, &app.controller);
    app.ui.invoke_show_layer_properties();
    assert!(!properties.get_layer_properties_open());
    app.ui.invoke_apply_layer_properties();
    assert!(!app.controller.borrow().has_document());
    assert!(app.ui.get_file_error().is_empty());
}
#[test]
fn floating_properties_button_opens_the_same_modal() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    app.ui.invoke_show_layers();
    let labels = app.layers.global::<LayersText>();
    click(app.layers.as_ref(), &labels.get_layer_properties());
    assert!(properties.get_layer_properties_open());
    assert!(!app.layers.window().is_visible());
    properties.set_layer_properties_opacity(50);
    app.ui.invoke_apply_layer_properties();
    assert_eq!(app.controller.borrow().document().layers()[0].opacity(), 50);
}
#[test]
fn slider_spinbox_and_checkbox_edit_only_drafts_and_enter_applies_their_values() {
    let app = app();
    let properties = app.ui.global::<LayerPropertiesState>();
    app.ui.invoke_show_layer_properties();
    properties.set_layer_properties_opacity(96);
    app.ui.window().take_snapshot().unwrap();
    let labels = app.ui.global::<LayersText>();
    let control = |role| {
        ElementHandle::find_by_accessible_label(&app.ui, &labels.get_layer_opacity())
            .find(|e| e.accessible_role() == Some(role))
            .unwrap()
    };
    let slider = control(AccessibleRole::Slider);
    let spinbox = control(AccessibleRole::Spinbox);
    assert_eq!(
        slider.accessible_value().unwrap().parse::<f32>().unwrap(),
        96.
    );
    assert_eq!(
        spinbox.accessible_value().unwrap().parse::<i32>().unwrap(),
        96
    );
    slider.mock_single_click(PointerEventButton::Left);
    slint::platform::update_timers_and_animations();
    let from_slider = properties.get_layer_properties_opacity();
    assert!((1..255).contains(&from_slider));
    assert_ne!(from_slider, 96);
    assert_eq!(
        spinbox.accessible_value().unwrap().parse::<i32>().unwrap(),
        from_slider
    );
    spinbox.mock_single_click(PointerEventButton::Left);
    key(&app.ui, Key::UpArrow);
    slint::platform::update_timers_and_animations();
    let from_spinbox = properties.get_layer_properties_opacity();
    assert_eq!(from_spinbox, from_slider + 1);
    assert_eq!(
        slider.accessible_value().unwrap().parse::<f32>().unwrap(),
        from_spinbox as f32
    );
    let checkbox = ElementHandle::find_by_accessible_label(&app.ui, &labels.get_layer_visible())
        .find(|e| e.accessible_role() == Some(AccessibleRole::Checkbox))
        .unwrap();
    checkbox.mock_single_click(PointerEventButton::Left);
    assert!(!properties.get_layer_properties_visible());
    assert!(app.controller.borrow().document().layers()[0].visible());
    assert_eq!(
        app.controller.borrow().document().layers()[0].opacity(),
        255
    );
    // Return from the SpinBox commits its text before the modal applies.
    spinbox.mock_single_click(PointerEventButton::Left);
    key(&app.ui, Key::Return);
    assert!(!properties.get_layer_properties_open());
    assert_eq!(
        app.controller.borrow().document().layers()[0].opacity(),
        from_spinbox as u8
    );
    assert!(!app.controller.borrow().document().layers()[0].visible());
}
