use hoshi_controller::{Color, Tool};
use hoshi_desktop::{AppPanels, PanelPlacement, Translations, refresh_workspace};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, SharedString};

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
        .unwrap_or_else(|| panic!("missing button {label}"))
}

fn labels(translations: &Translations<'_>) -> [SharedString; 4] {
    [
        translations.get_shapes(),
        translations.get_brush(),
        translations.get_eraser(),
        translations.get_eyedropper(),
    ]
}

#[test]
fn tools_start_left_and_each_button_selects_its_tool() {
    let app = app();
    let text = app.ui.global::<Translations>();
    assert!(app.ui.get_tools_visible());
    assert_eq!(app.ui.get_tools_placement(), PanelPlacement::Left);
    assert_eq!(
        button(&app.ui, &text.get_tools()).accessible_checked(),
        Some(true)
    );
    assert!(!app.tools.window().is_visible());
    for (label, tool) in
        labels(&text)
            .iter()
            .zip([Tool::Rectangle, Tool::Brush, Tool::Eraser, Tool::Eyedropper])
    {
        button(&app.ui, label).mock_single_click(PointerEventButton::Left);
        assert_eq!(app.controller.borrow().tool(), tool);
    }
}

#[test]
fn workspace_has_no_swatches_and_keeps_color_shortcuts() {
    let app = app();
    let text = app.ui.global::<Translations>();
    assert!(!app.ui.get_colors_visible());
    for label in [
        text.get_primary_color(),
        text.get_swap_colors(),
        text.get_reset_colors(),
    ] {
        assert_eq!(
            ElementHandle::find_by_accessible_label(&app.ui, &label).count(),
            0
        );
    }
    let primary = Color::rgba(200, 10, 50, 255);
    let secondary = Color::rgba(10, 40, 150, 255);
    {
        let mut state = app.controller.borrow_mut();
        state.set_primary_color(primary).unwrap();
        state.set_secondary_color(secondary).unwrap();
    }
    refresh_workspace(&app.ui, &app.controller);
    let position = LogicalPosition::new(
        app.ui.get_canvas_left() + 300.,
        app.ui.get_canvas_top() + 300.,
    );
    app.ui.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    app.ui
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    let key = |key: &str| {
        app.ui
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        app.ui
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    };
    key("x");
    assert_eq!(app.controller.borrow().primary_color(), secondary);
    assert_eq!(app.controller.borrow().secondary_color(), primary);
    key("d");
    assert_eq!(
        app.controller.borrow().primary_color(),
        Color::rgba(0, 0, 0, 255)
    );
    assert_eq!(
        app.controller.borrow().secondary_color(),
        Color::rgba(255, 255, 255, 255)
    );
}

#[test]
fn tools_toggle_releases_and_restores_canvas_space() {
    let app = app();
    let label = app.ui.global::<Translations>().get_tools();
    let original = (app.ui.get_canvas_left(), app.ui.get_canvas_width());
    button(&app.ui, &label).mock_single_click(PointerEventButton::Left);
    app.ui.window().take_snapshot().unwrap();
    assert!(!app.ui.get_tools_visible());
    assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
    assert!(app.ui.get_canvas_left() < original.0);
    assert!(app.ui.get_canvas_width() > original.1);
    button(&app.ui, &label).mock_single_click(PointerEventButton::Left);
    app.ui.window().take_snapshot().unwrap();
    assert!(app.ui.get_tools_visible());
    assert_eq!(button(&app.ui, &label).accessible_checked(), Some(true));
    assert_eq!(
        (app.ui.get_canvas_left(), app.ui.get_canvas_width()),
        original
    );
}

fn positions(ui: &impl ComponentHandle, text: &Translations<'_>) -> [LogicalPosition; 4] {
    labels(text).map(|label| button(ui, &label).absolute_position())
}

fn assert_column(positions: [LogicalPosition; 4]) {
    for pair in positions.windows(2) {
        assert!((pair[1].x - pair[0].x).abs() < 1.);
        assert!(pair[1].y > pair[0].y);
    }
}

fn assert_header_button_fits(button: &ElementHandle, left: f32, right: f32) {
    let x = button.absolute_position().x;
    let width = button.size().width;
    assert!(width > 0. && x >= left && x + width <= right);
}

#[test]
fn placement_switches_column_to_grid_and_preserves_the_checked_tool() {
    let app = app();
    let text = app.ui.global::<Translations>();
    for placement in [PanelPlacement::Left, PanelPlacement::Right] {
        app.ui.invoke_set_tools_placement(placement);
        app.ui.window().take_snapshot().unwrap();
        let column = positions(&app.ui, &text);
        let left =
            app.ui.get_canvas_left() - app.ui.get_canvas_layout_x() + app.ui.get_tools_layout_x();
        let right = left + app.ui.get_tools_layout_width();
        for label in [
            format!("{} {}", text.get_float_panel(), text.get_tools()),
            format!("{} {}", text.get_close_panel(), text.get_tools()),
        ] {
            assert_header_button_fits(&button(&app.ui, &label), left, right);
        }
        assert_column(column);
    }
    button(&app.ui, &text.get_brush()).mock_single_click(PointerEventButton::Left);
    for placement in [PanelPlacement::Top, PanelPlacement::Bottom] {
        app.ui.invoke_set_tools_placement(placement);
        app.ui.window().take_snapshot().unwrap();
        let grid = positions(&app.ui, &text);
        assert!((grid[1].y - grid[0].y).abs() < 1. && grid[1].x > grid[0].x);
    }
    app.ui.invoke_set_tools_placement(PanelPlacement::Left);
    app.ui.window().take_snapshot().unwrap();
    let float_label = format!("{} {}", text.get_float_panel(), text.get_tools());
    button(&app.ui, &float_label).mock_single_click(PointerEventButton::Left);
    assert_eq!(app.ui.get_tools_placement(), PanelPlacement::Floating);
    app.tools.window().take_snapshot().unwrap();
    let floating_text = app.tools.global::<Translations>();
    let dock_label = format!(
        "{} {}",
        floating_text.get_dock_panel(),
        floating_text.get_tools()
    );
    let close_label = format!(
        "{} {}",
        floating_text.get_close_panel(),
        floating_text.get_tools()
    );
    let dock = button(app.tools.as_ref(), &dock_label);
    let close = button(app.tools.as_ref(), &close_label);
    let width = app.tools.window().size().width as f32 / app.tools.window().scale_factor();
    assert_header_button_fits(&dock, 0., width);
    assert_header_button_fits(&close, 0., width);
    let (dock_position, close_position) = (dock.absolute_position(), close.absolute_position());
    assert!((dock_position.y - close_position.y).abs() < 1.);
    assert!(close_position.x >= dock_position.x + dock.size().width);
    let placement_label = format!(
        "{} {}",
        floating_text.get_tools(),
        floating_text.get_dock_location()
    );
    assert!(
        ElementHandle::find_by_accessible_label(app.tools.as_ref(), &placement_label)
            .next()
            .is_none()
    );
    let [shapes, brush, eraser, picker] = positions(app.tools.as_ref(), &floating_text);
    assert!((shapes.y - brush.y).abs() < 1. && brush.x > shapes.x);
    assert!((eraser.y - picker.y).abs() < 1. && eraser.y > shapes.y);
    assert!((shapes.x - eraser.x).abs() < 1. && (brush.x - picker.x).abs() < 1.);
    assert_eq!(
        button(app.tools.as_ref(), &floating_text.get_brush()).accessible_checked(),
        Some(true)
    );
    button(app.tools.as_ref(), &floating_text.get_eraser())
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(app.controller.borrow().tool(), Tool::Eraser);
    dock.mock_single_click(PointerEventButton::Left);
    assert_eq!(app.ui.get_tools_placement(), PanelPlacement::Left);
    app.ui.window().take_snapshot().unwrap();
    assert!(!app.tools.window().is_visible());
    assert_eq!(
        button(&app.ui, &text.get_eraser()).accessible_checked(),
        Some(true)
    );
}

#[test]
fn closing_the_main_window_hides_floating_tools() {
    let app = app();
    app.ui.invoke_set_tools_placement(PanelPlacement::Floating);
    assert!(app.tools.window().is_visible());
    app.ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(!app.ui.window().is_visible());
    assert!(!app.tools.window().is_visible());
    assert!(!app.ui.get_tools_visible());
}
