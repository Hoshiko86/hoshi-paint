use hoshi_desktop::{AppPanels, AppWindow, DesktopTheme, FloatRect, PanelPlacement, Translations};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

fn app(in_window: bool) -> AppPanels {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let app = hoshi_desktop::create_app_with_all_panels().unwrap();
    app.ui.set_in_window_panels(in_window);
    app.ui.window().set_size(LogicalSize::new(1280., 1000.));
    app.ui.show().unwrap();
    flush(&app.ui);
    app
}

fn flush(ui: &AppWindow) {
    ui.window().take_snapshot().unwrap();
}

fn drag(ui: &AppWindow, x: f32, y: f32, dx: f32, dy: f32) {
    let workspace_x = ui.get_canvas_left() - ui.get_canvas_layout_x();
    let workspace_y = ui.get_canvas_top() - ui.get_canvas_layout_y();
    let position = LogicalPosition::new(workspace_x + x, workspace_y + y);
    let button = PointerEventButton::Left;
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    for step in [0.5, 1.0] {
        let position = LogicalPosition::new(position.x + step * dx, position.y + step * dy);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
    }
    let position = LogicalPosition::new(position.x + dx, position.y + dy);
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    flush(ui);
}

fn assert_inside(ui: &AppWindow, rect: &FloatRect) {
    assert!(rect.x >= 0. && rect.y >= 0.);
    assert!(rect.width > 0. && rect.height > 0.);
    assert!(rect.x + rect.width <= ui.get_workspace_width());
    assert!(rect.y + rect.height <= ui.get_workspace_height());
}

fn button(ui: &AppWindow, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|item| item.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
}

#[test]
fn floating_colors_uses_no_canvas_space_and_remembers_its_rect_after_docking() {
    let app = app(true);
    let ui = &app.ui;
    ui.invoke_close_history();
    ui.invoke_close_layers();
    let canvas_width = ui.get_canvas_width();
    ui.invoke_show_colors();
    flush(ui);
    assert!(ui.get_colors_float_visible());
    assert!(!app.colors.window().is_visible());
    assert_eq!(ui.get_canvas_width(), canvas_width);
    let rect = ui.get_colors_float();
    assert_inside(ui, &rect);

    drag(ui, rect.x + 20., rect.y + 24., 40., -30.);
    let moved = ui.get_colors_float();
    assert_eq!((moved.x, moved.y), (rect.x + 40., rect.y - 30.));
    drag(
        ui,
        moved.x + 20.,
        moved.y + 24.,
        ui.get_workspace_width(),
        0.,
    );
    let at_right = ui.get_colors_float();
    assert_eq!(at_right.x + at_right.width, ui.get_workspace_width());

    ui.invoke_set_colors_placement(PanelPlacement::Right);
    flush(ui);
    assert!(ui.get_colors_docked());
    assert!(!ui.get_colors_float_visible());
    assert!(ui.get_colors_host_width() > 0.);
    assert!(ui.get_canvas_width() < canvas_width);
    ui.invoke_set_colors_placement(PanelPlacement::Floating);
    flush(ui);
    assert!(ui.get_colors_float_visible());
    assert_eq!(ui.get_colors_float(), at_right);
    assert_eq!(ui.get_canvas_width(), canvas_width);

    ui.window().set_size(LogicalSize::new(1000., 750.));
    flush(ui);
    let clamped = ui.get_colors_float();
    assert!(clamped.x < at_right.x);
    assert_inside(ui, &clamped);
}

#[test]
fn colors_resize_by_both_corners_and_stop_at_minimum() {
    let app = app(true);
    let ui = &app.ui;
    ui.invoke_show_colors();
    flush(ui);
    move_colors_to(ui, 100., 100.);
    let start = ui.get_colors_float();
    drag(
        ui,
        start.x + start.width - 2.,
        start.y + start.height - 2.,
        80.,
        60.,
    );
    let larger = ui.get_colors_float();
    assert_eq!((larger.x, larger.y), (start.x, start.y));
    assert_eq!(
        (larger.width, larger.height),
        (start.width + 80., start.height + 60.)
    );

    drag(ui, larger.x + 2., larger.y + 2., 150., 120.);
    let minimum = ui.get_colors_float();
    assert_eq!((minimum.width, minimum.height), (start.width, start.height));
    assert_eq!((minimum.x, minimum.y), (start.x + 80., start.y + 60.));
}

#[test]
fn colors_more_and_less_change_size_with_the_same_origin() {
    let app = app(true);
    let ui = &app.ui;
    let text = ui.global::<Translations>();
    ui.invoke_show_colors();
    flush(ui);
    ui.invoke_close_history();
    ui.invoke_close_layers();
    move_colors_to(ui, 100., 80.);
    let initial = ui.get_colors_float();
    drag(
        ui,
        initial.x + 20.,
        initial.y + 24.,
        ui.get_workspace_width(),
        0.,
    );
    let compact = ui.get_colors_float();
    assert_eq!(compact.x + compact.width, ui.get_workspace_width());

    button(ui, &text.get_colors_more()).mock_single_click(PointerEventButton::Left);
    flush(ui);
    let expanded = ui.get_colors_float();
    assert!(ui.get_colors_expanded());
    assert!(expanded.width > compact.width && expanded.height > compact.height);
    assert_eq!((expanded.x, expanded.y), (compact.x, compact.y));

    button(ui, &text.get_colors_less()).mock_single_click(PointerEventButton::Left);
    flush(ui);
    assert_eq!(ui.get_colors_float(), compact);
}

#[test]
fn floating_tools_has_two_buttons_per_row() {
    let app = app(true);
    let ui = &app.ui;
    let text = ui.global::<Translations>();
    assert!(ui.get_tools_float_visible());
    assert!(!app.tools.window().is_visible());
    let [shapes, brush, eraser, picker] = [
        text.get_shapes(),
        text.get_brush(),
        text.get_eraser(),
        text.get_eyedropper(),
    ]
    .map(|label| button(ui, &label).absolute_position());
    assert_eq!(shapes.y, brush.y);
    assert_eq!(eraser.y, picker.y);
    assert!(brush.x > shapes.x && picker.x > eraser.x && eraser.y > shapes.y);
    button(ui, &text.get_eraser()).mock_single_click(PointerEventButton::Left);
    assert_eq!(
        app.controller.borrow().tool(),
        hoshi_controller::Tool::Eraser
    );
}

#[test]
fn disabling_in_window_mode_preserves_native_colors_window() {
    let app = app(false);
    app.ui.invoke_show_colors();
    assert!(app.colors.window().is_visible());
    assert!(!app.ui.get_colors_float_visible());
}

fn settle_opacity(ui: &AppWindow) {
    flush(ui);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(160));
    flush(ui);
}

fn hover(ui: &AppWindow, element: &ElementHandle) {
    let position = element.absolute_position();
    let size = element.size();
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(position.x + size.width / 2., position.y + size.height / 2.),
    });
    settle_opacity(ui);
}

#[test]
fn colors_fades_over_canvas_and_recovers_over_controls() {
    let app = app(true);
    let ui = &app.ui;
    let text = ui.global::<Translations>();
    ui.invoke_close_tools();
    ui.invoke_show_colors();
    settle_opacity(ui);
    let mut rect = ui.get_colors_float();
    rect.x = ui.get_canvas_layout_x() + 20.;
    ui.invoke_pan_by(-ui.get_offset_x(), -ui.get_offset_y());
    rect.y = ui.get_canvas_layout_y() + 20.;
    ui.set_colors_float(rect.clone());
    let elsewhere = LogicalPosition::new(0., 0.);
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: elsewhere,
    });
    settle_opacity(ui);
    assert!((ui.get_colors_float_opacity() - 0.6).abs() < 0.001);

    let more = button(ui, &text.get_colors_more());
    hover(ui, &more);
    assert_eq!(ui.get_colors_float_opacity(), 1.);
    more.mock_single_click(PointerEventButton::Left);
    flush(ui);
    let slider = ElementHandle::find_by_accessible_label(ui, "R")
        .find(|item| item.accessible_role() == Some(AccessibleRole::Slider))
        .unwrap();
    hover(ui, &slider);
    assert_eq!(ui.get_colors_float_opacity(), 1.);

    let expanded = ui.get_colors_float();
    let workspace_x = ui.get_canvas_left() - ui.get_canvas_layout_x();
    let workspace_y = ui.get_canvas_top() - ui.get_canvas_layout_y();
    let position = LogicalPosition::new(
        workspace_x + expanded.x + 20.,
        workspace_y + expanded.y + 24.,
    );
    let outside = LogicalPosition::new(workspace_x - 40., position.y);
    let button = PointerEventButton::Left;
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    settle_opacity(ui);
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: outside });
    settle_opacity(ui);
    let moved = ui.get_colors_float();
    assert_ne!(moved, expanded);
    assert!(outside.x < workspace_x + moved.x);
    assert!(moved.x + moved.width > ui.get_canvas_layout_x());
    assert_eq!(ui.get_colors_float_opacity(), 1.);
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: outside,
        button,
    });
    settle_opacity(ui);
    assert!((ui.get_colors_float_opacity() - 0.6).abs() < 0.001);

    let corner = LogicalPosition::new(
        workspace_x + moved.x + moved.width - 2.,
        workspace_y + moved.y + moved.height - 2.,
    );
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: corner });
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: corner,
        button,
    });
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(corner.x + 35., corner.y + 20.),
    });
    settle_opacity(ui);
    assert!(ui.get_colors_float().width > moved.width);
    assert_eq!(ui.get_colors_float_opacity(), 1.);

    ui.window().dispatch_event(WindowEvent::PointerExited);
    settle_opacity(ui);
    assert!((ui.get_colors_float_opacity() - 0.6).abs() < 0.001);

    rect.x = ui.get_canvas_layout_x() + ui.get_canvas_layout_width();
    ui.set_colors_float(rect);
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: elsewhere,
    });
    settle_opacity(ui);
    assert_eq!(ui.get_colors_float_opacity(), 1.);

    ui.invoke_set_colors_placement(PanelPlacement::Right);
    settle_opacity(ui);
    assert!(ui.get_colors_docked());
    assert_eq!(ui.get_colors_docked_opacity(), 1.);
}

fn show_colors_on_pasteboard(ui: &AppWindow) -> FloatRect {
    ui.invoke_show_colors();
    settle_opacity(ui);
    let mut panel = ui.get_colors_float();
    panel.x = ui.get_canvas_layout_x() + 20.;
    panel.y = ui.get_canvas_layout_y() + 20.;
    ui.set_colors_float(panel.clone());
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(0., 0.),
    });
    panel
}

fn assert_faded(ui: &AppWindow) {
    let expected = ui.global::<DesktopTheme>().get_floating_panel_opacity();
    assert!((ui.get_colors_float_opacity() - expected).abs() < 0.001);
}

#[test]
fn colors_fade_with_any_positive_image_overlap() {
    let app = app(true);
    let ui = &app.ui;
    let mut panel = show_colors_on_pasteboard(ui);
    ui.invoke_zoom_at(0., 0., -5.);
    let left = panel.x + panel.width + 20.;
    ui.invoke_pan_by(
        left - ui.get_canvas_layout_x() - ui.get_offset_x(),
        panel.y - ui.get_canvas_layout_y() - ui.get_offset_y(),
    );
    assert!(
        left + ui.get_image_width() as f32 * ui.get_zoom()
            <= ui.get_canvas_layout_x() + ui.get_canvas_layout_width()
    );
    settle_opacity(ui);
    assert_eq!(ui.get_colors_float_opacity(), 1.);

    panel.x = left - panel.width + 1.;
    ui.set_colors_float(panel.clone());
    settle_opacity(ui);
    assert_faded(ui);

    panel.x = left + 10.;
    ui.set_colors_float(panel);
    settle_opacity(ui);
    assert_faded(ui);
}

#[test]
fn colors_stay_opaque_without_a_document() {
    let app = app(true);
    let ui = &app.ui;
    let panel = show_colors_on_pasteboard(ui);
    ui.invoke_pan_by(
        panel.x - ui.get_canvas_layout_x() - ui.get_offset_x(),
        panel.y - ui.get_canvas_layout_y() - ui.get_offset_y(),
    );
    settle_opacity(ui);
    assert_faded(ui);

    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    hoshi_desktop::refresh_workspace(ui, &app.controller);
    settle_opacity(ui);
    assert!(!ui.get_has_document());
    assert!(ui.get_colors_float_visible());
    assert_eq!(ui.get_colors_float_opacity(), 1.);
}

#[test]
fn colors_fade_updates_when_the_image_pans_under_a_stationary_panel() {
    let app = app(true);
    let ui = &app.ui;
    app.controller
        .borrow_mut()
        .new_image(1024, 1025, 96., hoshi_controller::Color::TRANSPARENT)
        .unwrap();
    hoshi_desktop::refresh_workspace(ui, &app.controller);
    assert!(ui.get_viewport_preview());
    let panel = show_colors_on_pasteboard(ui);
    ui.invoke_pan_by(-ui.get_offset_x(), -ui.get_offset_y());
    settle_opacity(ui);
    assert_faded(ui);

    // Pan the document completely outside the viewport.
    let dy = -(ui.get_image_height() as f32 * ui.get_zoom());
    ui.invoke_pan_by(0., dy);
    settle_opacity(ui);
    assert_eq!(ui.get_colors_float_opacity(), 1.);

    ui.invoke_pan_by(0., -dy);
    settle_opacity(ui);
    assert_eq!(ui.get_colors_float(), panel);
    assert_faded(ui);
}

fn move_colors_to(ui: &AppWindow, x: f32, y: f32) {
    let rect = ui.get_colors_float();
    drag(ui, rect.x + 20., rect.y + 24., x - rect.x, y - rect.y);
}

#[test]
fn colors_snaps_at_six_pixels_and_can_be_pulled_free() {
    let app = app(true);
    let ui = &app.ui;
    ui.invoke_close_tools();
    ui.invoke_show_colors();
    flush(ui);
    move_colors_to(ui, 6., 6.);
    let snapped = ui.get_colors_float();
    assert_eq!((snapped.x, snapped.y), (0., 0.));

    move_colors_to(ui, 15., 15.);
    let free = ui.get_colors_float();
    assert_eq!((free.x, free.y), (15., 15.));
}

#[test]
fn colors_snaps_to_a_visible_floating_history_panel() {
    let app = app(true);
    let ui = &app.ui;
    ui.invoke_set_history_placement(PanelPlacement::Floating);
    ui.invoke_show_history();
    ui.invoke_show_colors();
    flush(ui);
    assert!(ui.get_history_float_visible());
    let mut history = ui.get_history_float();
    history.x = ui.get_workspace_width() / 2.;
    history.y = 90.;
    ui.set_history_float(history.clone());
    move_colors_to(
        ui,
        history.x - ui.get_colors_float().width - 7.,
        history.y + 20.,
    );
    let colors = ui.get_colors_float();
    assert_eq!(colors.x + colors.width, history.x);
}

#[test]
fn east_resize_snaps_without_moving_the_west_edge() {
    let app = app(true);
    let ui = &app.ui;
    ui.invoke_show_colors();
    flush(ui);
    let start = ui.get_colors_float();
    drag(
        ui,
        start.x + start.width - 2.,
        start.y + start.height / 2.,
        ui.get_workspace_width() - start.x - start.width - 5.,
        0.,
    );
    let resized = ui.get_colors_float();
    assert_eq!(resized.x, start.x);
    assert_eq!(resized.x + resized.width, ui.get_workspace_width());
}

#[test]
fn workspace_resize_follows_anchors_and_clamps_unanchored_panels() {
    let app = app(true);
    let ui = &app.ui;
    ui.invoke_close_history();
    ui.invoke_close_layers();
    ui.invoke_show_colors();
    flush(ui);
    let colors = ui.get_colors_float();
    move_colors_to(
        ui,
        ui.get_workspace_width() - colors.width - 6.,
        ui.get_workspace_height() - colors.height - 6.,
    );
    let corner = ui.get_colors_float();
    assert_eq!(corner.x + corner.width, ui.get_workspace_width());
    assert_eq!(corner.y + corner.height, ui.get_workspace_height());

    ui.window().set_size(LogicalSize::new(1600., 1100.));
    flush(ui);
    let grown = ui.get_colors_float();
    assert_eq!(grown.x + grown.width, ui.get_workspace_width());
    assert_eq!(grown.y + grown.height, ui.get_workspace_height());
    assert_eq!((grown.width, grown.height), (corner.width, corner.height));

    move_colors_to(ui, grown.x - 30., grown.y - 30.);
    let free = ui.get_colors_float();
    ui.window().set_size(LogicalSize::new(1680., 1150.));
    flush(ui);
    assert_eq!(ui.get_colors_float(), free);
    ui.window().set_size(LogicalSize::new(1280., 1000.));
    flush(ui);
    let clamped = ui.get_colors_float();
    assert!(clamped.x < free.x && clamped.y < free.y);
    assert_inside(ui, &clamped);
}

fn assert_corner_layout(ui: &AppWindow) {
    assert!(ui.get_tools_float_visible());
    assert!(ui.get_history_float_visible());
    assert!(ui.get_layers_float_visible());
    assert!(ui.get_colors_float_visible());
    assert!(!ui.get_colors_expanded());
    let width = ui.get_workspace_width();
    let height = ui.get_workspace_height();
    for (rect, preferred, right, bottom) in [
        (
            ui.get_tools_float(),
            ui.get_tools_float_preferred(),
            false,
            false,
        ),
        (
            ui.get_history_float(),
            ui.get_history_float_preferred(),
            true,
            false,
        ),
        (
            ui.get_layers_float(),
            ui.get_layers_float_preferred(),
            true,
            true,
        ),
        (
            ui.get_colors_float(),
            ui.get_colors_float_preferred(),
            false,
            true,
        ),
    ] {
        assert_eq!(
            (rect.width, rect.height),
            (preferred.width, preferred.height)
        );
        assert_eq!(rect.x, if right { width - rect.width } else { 0. });
        assert_eq!(rect.y, if bottom { height - rect.height } else { 0. });
    }
}

#[test]
fn startup_and_view_reset_place_all_panels_in_anchored_corners() {
    let app = app(true);
    let ui = &app.ui;
    assert_corner_layout(ui);
    ui.window().set_size(LogicalSize::new(1480., 1100.));
    flush(ui);
    assert_corner_layout(ui);

    move_colors_to(ui, 100., 100.);
    assert_ne!(ui.get_colors_float().x, 0.);
    ui.invoke_set_colors_expanded(true);
    ui.invoke_close_history();
    ui.invoke_close_layers();
    // The testing backend exposes Slint's popup menu on Linux.
    #[cfg(target_os = "linux")]
    {
        let text = ui.global::<Translations>();
        ElementHandle::find_by_accessible_label(ui, &text.get_menu_view())
            .next()
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
        flush(ui);
        ElementHandle::find_by_accessible_label(ui, &text.get_menu_reset_layout())
            .next()
            .unwrap()
            .mock_single_click(PointerEventButton::Left);
    }
    #[cfg(not(target_os = "linux"))]
    ui.invoke_reset_layout();
    flush(ui);
    assert_corner_layout(ui);
}
