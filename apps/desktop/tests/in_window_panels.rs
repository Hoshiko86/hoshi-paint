use hoshi_desktop::{
    AppPanels, AppWindow, ColorsText, DesktopTheme, FileAction, FloatRect, MenusText, ToolsText,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

fn app(in_window: bool) -> AppPanels {
    init_backend();
    show_app(in_window, None, (1280., 1000.))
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

fn show_app(in_window: bool, root: Option<&std::path::Path>, (w, h): (f32, f32)) -> AppPanels {
    let app = hoshi_desktop::create_app_with_all_panels().unwrap();
    app.ui.set_in_window_panels(in_window);
    app.ui.window().set_size(LogicalSize::new(w, h));
    hoshi_desktop::enable_layout_persistence(&app.ui, root.map(std::path::Path::to_path_buf));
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
fn floating_colors_uses_no_canvas_space_and_remembers_its_rect_after_reopening() {
    let app = app(true);
    let ui = &app.ui;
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

    ui.invoke_close_colors();
    flush(ui);
    assert!(!ui.get_colors_float_visible());
    assert_eq!(ui.get_canvas_width(), canvas_width);
    ui.invoke_show_colors();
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
    // Keep the resized bottom edge outside snapping range of the taller Tools panel.
    move_colors_to(ui, 80., 120.);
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
    let text = ui.global::<ColorsText>();
    ui.invoke_show_colors();
    flush(ui);
    move_colors_to(ui, 80., 160.);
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
    let text = ui.global::<ToolsText>();
    assert!(ui.get_tools_float_visible());
    assert!(!app.tools.window().is_visible());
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
    ] = [
        text.get_move_pixels(),
        text.get_move_selection(),
        text.get_rectangle_select(),
        text.get_lasso_select(),
        text.get_ellipse_select(),
        text.get_magic_wand(),
        text.get_line_curve(),
        text.get_shapes(),
        text.get_paint_bucket(),
        text.get_gradient(),
        text.get_brush(),
        text.get_eraser(),
        text.get_pencil(),
        text.get_eyedropper(),
        text.get_clone_stamp(),
    ]
    .map(|label| button(ui, &label).absolute_position());
    for (left, right) in [
        (pixels, selection),
        (select, lasso),
        (ellipse, wand),
        (line, shapes),
        (bucket, gradient),
        (brush, eraser),
        (pencil, picker),
    ] {
        assert_eq!(left.y, right.y);
        assert!(right.x > left.x);
        assert_eq!(left.x, pixels.x);
        assert_eq!(right.x, selection.x);
    }
    assert!(pixels.y < select.y && select.y < ellipse.y && ellipse.y < line.y);
    assert!(line.y < bucket.y && bucket.y < brush.y && brush.y < pencil.y);
    assert!(pencil.y < stamp.y && (stamp.x - pixels.x).abs() < 1.);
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

#[test]
fn deferred_native_layout_preserves_expanded_colors_and_size() {
    let app = app(false);
    let ui = &app.ui;
    ui.invoke_set_colors_expanded(true);
    ui.invoke_show_colors();
    let picker = app.colors.window();
    picker.set_size(LogicalSize::new(680., 720.));
    let size = picker.size();

    ui.apply_deferred_panel_layout();

    assert!(ui.get_colors_expanded());
    assert!(app.colors.get_expanded());
    assert_eq!(picker.size(), size);
    assert!(!ui.get_history_visible());
}

#[test]
fn untouched_native_startup_opens_the_default_panels() {
    let app = app(false);
    let ui = &app.ui;
    assert!(!ui.get_history_visible());
    ui.apply_deferred_panel_layout();
    assert!(ui.get_history_visible());
    assert!(ui.get_layers_visible());
    assert!(ui.get_colors_visible());
    assert!(!app.colors.get_expanded());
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
    ui.invoke_close_tools();
    let text = ui.global::<ColorsText>();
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
fn reduced_motion_reaches_panel_opacity_without_advancing_time() {
    let app = app(true);
    let ui = &app.ui;
    ui.set_reduce_motion(false);
    let panel = show_colors_on_pasteboard(ui);
    ui.invoke_pan_by(
        panel.x - ui.get_canvas_layout_x() - ui.get_offset_x(),
        panel.y - ui.get_canvas_layout_y() - ui.get_offset_y(),
    );
    settle_opacity(ui);
    assert_faded(ui);

    let distance = panel.width + 20.;
    ui.invoke_pan_by(distance, 0.);
    flush(ui);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(75));
    flush(ui);
    let opacity = ui.get_colors_float_opacity();
    assert!(opacity > ui.global::<DesktopTheme>().get_floating_panel_opacity() && opacity < 1.);
    settle_opacity(ui);
    assert_eq!(ui.get_colors_float_opacity(), 1.);

    ui.set_reduce_motion(true);
    ui.invoke_pan_by(-distance, 0.);
    flush(ui);
    assert_faded(ui);
    ui.invoke_pan_by(distance, 0.);
    flush(ui);
    assert_eq!(ui.get_colors_float_opacity(), 1.);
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
fn about_closes_in_window_history_and_colors_and_blocks_reopening() {
    let app = app(true);
    let ui = &app.ui;
    assert!(ui.get_history_float_visible());
    assert!(!app.history.window().is_visible());
    ui.invoke_show_colors();
    assert!(ui.get_colors_float_visible());
    ui.invoke_show_about();
    slint::platform::update_timers_and_animations();
    assert!(!ui.get_colors_float_visible());
    ui.invoke_show_colors();
    assert!(!ui.get_colors_visible());
    assert!(ui.get_modal_visible());
    assert!(!ui.get_history_float_visible());
    ui.invoke_show_history();
    assert!(!ui.get_history_visible());
    assert!(!app.history.window().is_visible());
}

#[test]
fn colors_snaps_to_a_visible_floating_history_panel() {
    let app = app(true);
    let ui = &app.ui;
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

fn assert_default_corners(ui: &AppWindow) {
    for (visible, rect, preferred, right, bottom) in [
        (
            ui.get_tools_float_visible(),
            ui.get_tools_float(),
            ui.get_tools_float_preferred(),
            false,
            false,
        ),
        (
            ui.get_history_float_visible(),
            ui.get_history_float(),
            ui.get_history_float_preferred(),
            true,
            false,
        ),
        (
            ui.get_layers_float_visible(),
            ui.get_layers_float(),
            ui.get_layers_float_preferred(),
            true,
            true,
        ),
        (
            ui.get_colors_float_visible(),
            ui.get_colors_float(),
            ui.get_colors_float_preferred(),
            false,
            true,
        ),
    ] {
        assert!(visible);
        assert_eq!(
            (rect.width, rect.height),
            (preferred.width, preferred.height)
        );
        assert_eq!(
            rect.x,
            if right {
                ui.get_workspace_width() - rect.width
            } else {
                0.
            }
        );
        assert_eq!(
            rect.y,
            if bottom {
                ui.get_workspace_height() - rect.height
            } else {
                0.
            }
        );
    }
    assert!(!ui.get_colors_expanded());
}

#[test]
fn startup_corners_follow_workspace_growth_and_view_reset_restores_them() {
    let app = app(true);
    let ui = &app.ui;
    assert_default_corners(ui);

    ui.window().set_size(LogicalSize::new(1600., 1150.));
    flush(ui);
    assert_default_corners(ui);
    move_colors_to(ui, 150., 240.);
    ui.invoke_set_colors_expanded(true);
    ui.invoke_close_history();
    let mut layers = ui.get_layers_float();
    layers.x -= 100.;
    layers.width += 20.;
    ui.set_layers_float(layers);
    flush(ui);

    let text = ui.global::<MenusText>();
    ElementHandle::find_by_accessible_label(ui, &text.get_menu_view())
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    flush(ui);
    ElementHandle::find_by_accessible_label(ui, &text.get_menu_reset_layout())
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    flush(ui);
    assert_default_corners(ui);
}

fn panel_rects(ui: &AppWindow) -> [FloatRect; 4] {
    [
        ui.get_tools_float(),
        ui.get_history_float(),
        ui.get_layers_float(),
        ui.get_colors_float(),
    ]
}

fn exit(ui: &AppWindow) {
    ui.invoke_file_action(FileAction::Exit);
    assert!(!ui.window().is_visible());
}

#[test]
fn exit_saves_panel_state_and_relaunch_restores_it() {
    init_backend();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("layout.json");
    let app = show_app(true, Some(root.path()), (1280., 1000.));
    let ui = &app.ui;
    let history = ui.get_history_float();
    drag(ui, history.x + 20., history.y + 24., -170., 90.);
    let moved = ui.get_history_float();
    assert_ne!((moved.x, moved.y), (history.x, history.y));
    drag(
        ui,
        moved.x + moved.width - 2.,
        moved.y + moved.height - 2.,
        70.,
        50.,
    );
    assert!(ui.get_history_float().width > history.width);
    ui.invoke_close_layers();
    move_colors_to(ui, 120., 40.);
    ui.invoke_set_colors_expanded(true);
    flush(ui);
    let expected = panel_rects(ui);
    assert!(!path.exists());
    exit(ui);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();

    let app = show_app(true, Some(root.path()), (1280., 1000.));
    let ui = &app.ui;
    assert!(ui.get_tools_visible() && ui.get_history_visible() && ui.get_colors_visible());
    assert!(!ui.get_layers_visible());
    assert!(ui.get_colors_expanded());
    for (actual, expected) in panel_rects(ui).into_iter().zip(expected) {
        for difference in [
            actual.x - expected.x,
            actual.y - expected.y,
            actual.width - expected.width,
            actual.height - expected.height,
        ] {
            assert!(difference.abs() <= 1., "{actual:?} vs {expected:?}");
        }
    }
    exit(ui);
    let resaved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    for panel in ["tools", "history", "layers", "colors"] {
        assert_eq!(
            resaved["panels"][panel]["anchor"],
            saved["panels"][panel]["anchor"]
        );
    }
}

#[test]
fn smaller_workspace_restores_end_anchors_and_contains_every_panel() {
    init_backend();
    let root = tempfile::tempdir().unwrap();
    let app = show_app(true, Some(root.path()), (1500., 1100.));
    exit(&app.ui);

    let smaller = show_app(true, Some(root.path()), (950., 760.));
    let ui = &smaller.ui;
    let [tools, history, layers, colors] = panel_rects(ui);
    assert_eq!(history.x + history.width, ui.get_workspace_width());
    assert_eq!(layers.x + layers.width, ui.get_workspace_width());
    assert_eq!(layers.y + layers.height, ui.get_workspace_height());
    assert_eq!(colors.y + colors.height, ui.get_workspace_height());
    for rect in [tools, history, layers, colors] {
        assert_inside(ui, &rect);
    }
}

#[test]
fn unusable_layouts_fall_back_to_corners_and_are_only_replaced_on_exit() {
    init_backend();
    for contents in [None, Some("{"), Some(r#"{"version":1}"#)] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("layout.json");
        if let Some(contents) = contents {
            std::fs::write(&path, contents).unwrap();
        }
        let app = show_app(true, Some(root.path()), (1280., 1000.));
        assert_default_corners(&app.ui);
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), contents);
        exit(&app.ui);
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["version"], 2);
    }
}

#[test]
fn exiting_without_opt_in_writes_no_layout() {
    init_backend();
    let ui = hoshi_desktop::create_app().unwrap().0;
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1280., 1000.));
    ui.show().unwrap();
    flush(&ui);
    // An explicitly configured second window must not make the plain app persistent.
    let root = tempfile::tempdir().unwrap();
    let _persistent = show_app(true, Some(root.path()), (1280., 1000.));
    exit(&ui);
    assert!(!root.path().join("layout.json").exists());
}

#[test]
fn failed_layout_replacement_does_not_block_exit() {
    init_backend();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("layout.json");
    // A directory at the destination prevents atomic replacement, even as root.
    std::fs::create_dir(&path).unwrap();
    let original = path.join("original");
    std::fs::write(&original, "retained").unwrap();
    let app = show_app(true, Some(root.path()), (1280., 1000.));
    exit(&app.ui);
    assert_eq!(std::fs::read_to_string(original).unwrap(), "retained");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn canceling_exit_leaves_the_saved_layout_untouched() {
    init_backend();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("layout.json");
    let app = show_app(true, Some(root.path()), (1280., 1000.));
    app.controller
        .borrow_mut()
        .active_mut()
        .unwrap()
        .rename_layer("edited")
        .unwrap();
    app.ui.invoke_file_action(FileAction::Exit);
    assert!(app.ui.get_file_prompt_visible());
    assert!(!path.exists());
    app.ui.invoke_file_prompt_response(2);
    assert!(app.ui.window().is_visible());
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn read_only_settings_root_keeps_the_previous_layout() {
    use std::os::unix::fs::PermissionsExt;

    init_backend();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("layout.json");
    let app = show_app(true, Some(root.path()), (1280., 1000.));
    exit(&app.ui);
    let original = std::fs::read(&path).unwrap();
    let app = show_app(true, Some(root.path()), (1280., 1000.));
    app.ui.invoke_close_history();

    let permissions = std::fs::metadata(root.path()).unwrap().permissions();
    let readonly = std::fs::Permissions::from_mode(permissions.mode() & !0o222);
    std::fs::set_permissions(root.path(), readonly).unwrap();
    let can_write = tempfile::NamedTempFile::new_in(root.path()).is_ok();
    app.ui.invoke_file_action(FileAction::Exit);
    std::fs::set_permissions(root.path(), permissions).unwrap();
    assert!(!app.ui.window().is_visible());
    // Elevated test runners may bypass directory permissions.
    if !can_write {
        assert_eq!(std::fs::read(path).unwrap(), original);
    }
}

#[test]
fn exit_prompt_saves_prior_visibility_without_reopening_panels() {
    init_backend();
    let root = tempfile::tempdir().unwrap();
    let app = show_app(true, Some(root.path()), (1280., 1000.));
    let ui = &app.ui;
    ui.invoke_close_history();
    app.controller
        .borrow_mut()
        .active_mut()
        .unwrap()
        .rename_layer("edited")
        .unwrap();
    ui.invoke_file_action(FileAction::Exit);
    slint::platform::update_timers_and_animations();
    assert!(ui.get_file_prompt_visible());
    assert!(!ui.get_tools_visible() && !ui.get_colors_visible() && !ui.get_layers_visible());
    ui.invoke_file_prompt_response(1);
    slint::platform::update_timers_and_animations();
    assert!(!ui.window().is_visible());
    assert!(!ui.get_tools_visible() && !ui.get_colors_visible() && !ui.get_layers_visible());

    let restored = show_app(true, Some(root.path()), (1280., 1000.));
    let ui = &restored.ui;
    assert!(ui.get_tools_visible() && ui.get_colors_visible() && ui.get_layers_visible());
    assert!(!ui.get_history_visible());
}
