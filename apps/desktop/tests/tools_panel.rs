use hoshi_controller::{Color, Tool};
use hoshi_desktop::{AppPanels, ToolsText, Translations, refresh_workspace};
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

fn labels(translations: &ToolsText<'_>) -> [SharedString; 15] {
    [
        translations.get_move_pixels(),
        translations.get_move_selection(),
        translations.get_rectangle_select(),
        translations.get_lasso_select(),
        translations.get_ellipse_select(),
        translations.get_magic_wand(),
        translations.get_line_curve(),
        translations.get_shapes(),
        translations.get_paint_bucket(),
        translations.get_gradient(),
        translations.get_brush(),
        translations.get_eraser(),
        translations.get_pencil(),
        translations.get_eyedropper(),
        translations.get_clone_stamp(),
    ]
}

#[test]
fn tools_start_floating_and_each_button_selects_its_tool() {
    let app = app();
    // Leave room for all eight rows above the floating Colors panel.
    app.ui.window().set_size(LogicalSize::new(1120., 1000.));
    app.ui.set_in_window_panels(true);
    app.ui.window().take_snapshot().unwrap();
    let text = app.ui.global::<ToolsText>();
    assert!(app.ui.get_tools_visible());
    assert_two_column_grid(&app.ui, &text);
    assert_eq!(app.ui.global::<Translations>().get_hint_gradient(), "G");
    assert_eq!(
        button(&app.ui, &app.ui.global::<Translations>().get_tools()).accessible_checked(),
        Some(true)
    );
    assert!(!app.tools.window().is_visible());
    assert_tool_buttons_select(&app.ui, &text, &app.controller);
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
fn floating_tools_toggle_and_close_preserve_canvas_space() {
    let app = app();
    let ui = &app.ui;
    ui.set_in_window_panels(true);
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<Translations>();
    let label = text.get_tools();
    let original = (ui.get_canvas_left(), ui.get_canvas_width());

    button(ui, &label).mock_single_click(PointerEventButton::Left);
    assert!(!ui.get_tools_float_visible());
    assert_eq!(button(ui, &label).accessible_checked(), Some(false));
    assert_eq!((ui.get_canvas_left(), ui.get_canvas_width()), original);

    button(ui, &label).mock_single_click(PointerEventButton::Left);
    assert!(ui.get_tools_float_visible());
    assert_eq!(button(ui, &label).accessible_checked(), Some(true));
    assert_eq!((ui.get_canvas_left(), ui.get_canvas_width()), original);

    ui.window().take_snapshot().unwrap();
    let close = text.get_close_panel();
    let panel = ElementHandle::find_by_element_type_name(ui, "ToolsPanel")
        .next()
        .unwrap();
    panel
        .query_descendants()
        .match_accessible_role(AccessibleRole::Button)
        .match_predicate(move |element| element.accessible_label().as_ref() == Some(&close))
        .find_first()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert!(!ui.get_tools_float_visible());
    button(ui, &label).mock_single_click(PointerEventButton::Left);
    assert!(ui.get_tools_float_visible());

    ui.invoke_show_about();
    slint::platform::update_timers_and_animations();
    assert!(ui.get_modal_visible());
    assert!(!ui.get_tools_visible());
    ui.invoke_show_tools();
    assert!(!ui.get_tools_visible());
    assert!(!app.tools.window().is_visible());
}

fn assert_two_column_grid(ui: &impl ComponentHandle, text: &ToolsText<'_>) {
    let [
        pixels,
        selection,
        select,
        lasso,
        ellipse,
        wand,
        line,
        shapes,
        bucket,
        gradient,
        brush,
        eraser,
        pencil,
        picker,
        stamp,
    ] = labels(text).map(|label| button(ui, &label).absolute_position());
    for (left, right) in [
        (pixels, selection),
        (select, lasso),
        (ellipse, wand),
        (line, shapes),
        (bucket, gradient),
        (brush, eraser),
        (pencil, picker),
    ] {
        assert!((left.y - right.y).abs() < 1. && right.x > left.x);
        assert!((left.x - pixels.x).abs() < 1.);
        assert!((right.x - selection.x).abs() < 1.);
    }
    assert!(pixels.y < select.y && select.y < ellipse.y && ellipse.y < line.y);
    assert!(line.y < bucket.y && bucket.y < brush.y && brush.y < pencil.y);
    assert!(pencil.y < stamp.y && (stamp.x - pixels.x).abs() < 1.);
}

fn assert_tool_buttons_select(
    ui: &impl ComponentHandle,
    text: &ToolsText<'_>,
    controller: &hoshi_desktop::SharedController,
) {
    for (label, tool) in labels(text).iter().zip([
        Tool::MovePixels,
        Tool::MoveSelection,
        Tool::RectangleSelect,
        Tool::LassoSelect,
        Tool::EllipseSelect,
        Tool::MagicWand,
        Tool::LineCurve,
        Tool::Rectangle,
        Tool::PaintBucket,
        Tool::Gradient,
        Tool::Brush,
        Tool::Eraser,
        Tool::Pencil,
        Tool::Eyedropper,
        Tool::CloneStamp,
    ]) {
        button(ui, label).mock_single_click(PointerEventButton::Left);
        assert_eq!(controller.borrow().tool(), tool);
    }
}

fn assert_header_button_fits(button: &ElementHandle, left: f32, right: f32) {
    let x = button.absolute_position().x;
    let width = button.size().width;
    assert!(width > 0. && x >= left && x + width <= right);
}

#[test]
fn owned_floating_tools_use_two_columns_and_sync_the_checked_tool() {
    let app = app();
    app.ui.set_in_window_panels(false);
    app.ui.invoke_choose_tool("paintbrush".into());
    app.ui.invoke_show_tools();
    app.tools.window().take_snapshot().unwrap();
    let floating_text = app.tools.global::<ToolsText>();
    let close = button(
        app.tools.as_ref(),
        &app.tools.global::<Translations>().get_close_panel(),
    );
    let width = app.tools.window().size().width as f32 / app.tools.window().scale_factor();
    assert_header_button_fits(&close, 0., width);
    assert_two_column_grid(app.tools.as_ref(), &floating_text);
    assert_eq!(
        button(app.tools.as_ref(), &floating_text.get_brush()).accessible_checked(),
        Some(true)
    );
    assert_tool_buttons_select(app.tools.as_ref(), &floating_text, &app.controller);
    button(app.tools.as_ref(), &floating_text.get_eraser())
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(app.controller.borrow().tool(), Tool::Eraser);
    app.ui.invoke_close_tools();
    assert!(!app.tools.window().is_visible());
    app.ui.invoke_show_tools();
    assert_eq!(
        button(app.tools.as_ref(), &floating_text.get_eraser()).accessible_checked(),
        Some(true)
    );
}

#[test]
fn closing_the_main_window_hides_floating_tools() {
    let app = app();
    app.ui.set_in_window_panels(false);
    app.ui.invoke_show_tools();
    assert!(app.tools.window().is_visible());
    app.ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(!app.ui.window().is_visible());
    assert!(!app.tools.window().is_visible());
    assert!(!app.ui.get_tools_visible());
}

#[test]
fn floating_headers_have_titles_and_close_without_placement_controls() {
    let app = app();
    app.ui.invoke_show_tools();
    app.ui.invoke_show_history();
    app.ui.invoke_show_layers();
    app.ui.invoke_show_colors();
    app.colors.invoke_set_expanded(true);

    fn title_top(panel: &impl ComponentHandle, title: &str) -> f32 {
        panel.window().take_snapshot().unwrap();
        let frame = ElementHandle::find_by_element_type_name(panel, "ToolPanelFrame")
            .next()
            .unwrap();
        assert!(
            frame
                .query_descendants()
                .match_accessible_role(AccessibleRole::Combobox)
                .match_predicate(|element| {
                    element
                        .accessible_label()
                        .is_some_and(|label| label.ends_with("dock location"))
                })
                .find_first()
                .is_none()
        );
        for label in [format!("Dock {title}"), format!("Float {title}")] {
            assert!(
                ElementHandle::find_by_accessible_label(panel, &label)
                    .all(|element| element.accessible_role() != Some(AccessibleRole::Button))
            );
        }
        assert!(
            frame
                .query_descendants()
                .match_accessible_role(AccessibleRole::Button)
                .find_all()
                .iter()
                .any(|element| element.accessible_label().as_deref()
                    == Some("Close adjustment panel"))
        );
        ElementHandle::find_by_accessible_label(panel, title)
            .find(|element| element.accessible_role() == Some(AccessibleRole::Text))
            .unwrap()
            .absolute_position()
            .y
    }

    let text = app.ui.global::<Translations>();
    title_top(app.tools.as_ref(), &text.get_tools());
    title_top(app.colors.as_ref(), &text.get_colors());
    let layers = title_top(app.layers.as_ref(), &text.get_layers());
    let history = title_top(app.history.as_ref(), &text.get_history());
    assert!(
        (layers - history).abs() <= 1.,
        "Layers: {layers}, History: {history}"
    );
}
