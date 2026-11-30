use hoshi_desktop::{AppPanels, PanelPlacement, Translations};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::{ComponentHandle, LogicalSize, platform::PointerEventButton};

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
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .expect("labelled button")
}

fn click(ui: &impl ComponentHandle, label: &str) {
    ui.window().take_snapshot().unwrap();
    button(ui, label).mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
}

#[test]
fn colors_toggle_opens_and_closes_docked_and_floating_panels() {
    let app = app();
    let label = app.ui.global::<Translations>().get_colors();
    for placement in [PanelPlacement::Right, PanelPlacement::Floating] {
        app.ui.invoke_set_colors_placement(placement);
        app.ui.invoke_close_colors();
        assert!(!app.ui.get_colors_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
        click(&app.ui, &label);
        assert!(app.ui.get_colors_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(true));
        assert_eq!(
            app.colors.window().is_visible(),
            placement == PanelPlacement::Floating
        );
        click(&app.ui, &label);
        assert!(!app.ui.get_colors_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
        assert!(!app.colors.window().is_visible());
    }
}

#[test]
fn history_toggle_opens_and_closes_both_hosts_and_requires_a_document() {
    let app = app();
    let label = app.ui.global::<Translations>().get_history();
    for placement in [PanelPlacement::Right, PanelPlacement::Floating] {
        app.ui.invoke_set_history_placement(placement);
        app.ui.invoke_close_history();
        assert!(!app.ui.get_history_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
        click(&app.ui, &label);
        assert!(app.ui.get_history_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(true));
        assert_eq!(
            app.history.window().is_visible(),
            placement == PanelPlacement::Floating
        );
        click(&app.ui, &label);
        assert!(!app.ui.get_history_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
        assert!(!app.history.window().is_visible());
    }
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    hoshi_desktop::refresh_workspace(&app.ui, &app.controller);
    assert!(!app.ui.get_has_document());
    assert_eq!(button(&app.ui, &label).accessible_enabled(), Some(false));
    click(&app.ui, &label);
    assert!(!app.ui.get_history_visible());
    assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
    let colors = app.ui.global::<Translations>().get_colors();
    assert_eq!(button(&app.ui, &colors).accessible_enabled(), Some(true));
    click(&app.ui, &colors);
    assert!(app.ui.get_colors_visible());
}

#[test]
fn closing_colors_from_either_panel_host_unchecks_the_rail() {
    let app = app();
    let labels = app.ui.global::<Translations>();
    let label = labels.get_colors();
    for placement in [PanelPlacement::Right, PanelPlacement::Floating] {
        app.ui.invoke_set_colors_placement(placement);
        app.ui.invoke_close_colors();
        click(&app.ui, &label);
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(true));
        if placement == PanelPlacement::Floating {
            let close = app.colors.global::<Translations>().get_close_panel();
            click(app.colors.as_ref(), &close);
        } else {
            click(&app.ui, &labels.get_close_panel());
        }
        assert!(!app.ui.get_colors_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
        assert!(!app.colors.window().is_visible());
    }
}

#[test]
fn modal_prevents_panel_rail_from_opening_colors_or_history() {
    let app = app();
    app.ui.invoke_close_colors();
    app.ui.invoke_close_history();
    app.ui.set_file_prompt_visible(true);
    assert!(app.ui.get_modal_visible());
    let labels = app.ui.global::<Translations>();
    for label in [labels.get_colors(), labels.get_history()] {
        click(&app.ui, &label);
        assert!(!app.ui.get_colors_visible());
        assert!(!app.ui.get_history_visible());
        assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
    }
    assert!(!app.colors.window().is_visible());
    assert!(!app.history.window().is_visible());
}

#[test]
fn colors_and_history_have_one_button_each_after_the_command_bar_zoom_group() {
    let app = app();
    let labels = app.ui.global::<Translations>();
    let zoom = button(&app.ui, &labels.get_zoom_in());
    let zoom_right = zoom.absolute_position().x + zoom.size().width;
    for label in [labels.get_colors(), labels.get_history()] {
        let buttons: Vec<_> = ElementHandle::find_by_accessible_label(&app.ui, &label)
            .filter(|element| element.accessible_role() == Some(AccessibleRole::Button))
            .collect();
        assert_eq!(buttons.len(), 1);
        let panel = &buttons[0];
        assert!(panel.absolute_position().x >= zoom_right);
        assert!((panel.absolute_position().y - zoom.absolute_position().y).abs() <= 0.5);
        assert!((panel.size().height - zoom.size().height).abs() <= 0.5);
    }
}

#[test]
fn panel_rail_orders_tools_history_layers_and_colors_left_to_right() {
    let app = app();
    let labels = app.ui.global::<Translations>();
    let positions = [
        labels.get_tools(),
        labels.get_history(),
        labels.get_layers(),
        labels.get_colors(),
    ]
    .map(|label| button(&app.ui, &label).absolute_position().x);
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "{positions:?}"
    );
}
