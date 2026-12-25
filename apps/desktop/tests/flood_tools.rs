use hoshi_controller::{Color, Tool};
use hoshi_core::{Document, PixelStore};
use hoshi_desktop::{
    AppPanels, AppWindow, FloodModeChoice, FloodSamplingChoice, ToolOptionsState, ToolsText,
    Translations, refresh_workspace,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};
use std::time::Instant;

const WHITE: Color = Color::rgba(255, 255, 255, 255);
const BLACK: Color = Color::rgba(0, 0, 0, 255);

fn app() -> AppPanels {
    app_with_stripe(BLACK)
}

fn app_with_stripe(stripe: Color) -> AppPanels {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let now = Instant::now();
    let app = hoshi_desktop::create_app_with_shortcut_clock(move || now).unwrap();
    // The white regions on either side of the stripe are disconnected.
    let mut pixels = PixelStore::new(180, 120, WHITE);
    for y in 0..120 {
        pixels.set(80, y, stripe).unwrap();
    }
    let document = Document::from_pixels(180, 120, 96., pixels).unwrap();
    app.controller.borrow_mut().replace_document(document);
    let ui = &app.ui;
    refresh_workspace(ui, &app.controller);
    ui.set_in_window_panels(true);
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    app
}

fn click_canvas(ui: &AppWindow, button: PointerEventButton) {
    ui.invoke_close_tools();
    ui.window().take_snapshot().unwrap();
    let position = LogicalPosition::new(
        ui.get_canvas_left() + ui.get_offset_x() + 40. * ui.get_zoom(),
        ui.get_canvas_top() + ui.get_offset_y() + 60. * ui.get_zoom(),
    );
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn assert_history(app: &AppPanels, label: &str) {
    let row = app
        .ui
        .get_history_rows()
        .row_data(app.controller.borrow().history_position())
        .unwrap();
    assert_eq!(row.label, label);
}

#[test]
fn buttons_select_flood_tools_and_show_shortcut_hints() {
    let app = app();
    let text = app.ui.global::<Translations>();
    let tools = app.ui.global::<ToolsText>();
    assert_eq!(text.get_hint_magic_wand(), "S");
    assert_eq!(text.get_hint_paint_bucket(), "F");
    for (label, tool) in [
        (tools.get_magic_wand(), Tool::MagicWand),
        (tools.get_paint_bucket(), Tool::PaintBucket),
    ] {
        let button = ElementHandle::find_by_accessible_label(&app.ui, &label)
            .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
            .unwrap();
        button.mock_single_click(PointerEventButton::Left);
        assert_eq!(app.controller.borrow().tool(), tool);
        assert_eq!(button.accessible_checked(), Some(true));
    }
}

#[test]
fn four_quick_s_presses_select_the_wand_and_f_selects_the_bucket() {
    let app = app();
    for (key, tool) in [
        ("s", Tool::RectangleSelect),
        ("s", Tool::LassoSelect),
        ("s", Tool::EllipseSelect),
        ("s", Tool::MagicWand),
        ("f", Tool::PaintBucket),
    ] {
        assert!(
            app.ui
                .invoke_shortcut(key.into(), false, false, false, false)
        );
        assert_eq!(app.controller.borrow().tool(), tool);
    }
}

#[test]
fn magic_wand_selects_only_the_clicked_region() {
    let app = app();
    app.ui.invoke_choose_tool("magic-wand".into());
    click_canvas(&app.ui, PointerEventButton::Left);
    assert_eq!(
        app.controller.borrow().selection_bounds(),
        Some((0, 0, 80, 120))
    );
    assert_history(&app, "Magic Wand");
}

fn assert_pixels(app: &AppPanels, left: Color) {
    let state = app.controller.borrow();
    let pixels = state.document().layers()[0].pixels();
    for y in 0..120 {
        for x in 0..180 {
            let expected = match x {
                0..80 => left,
                80 => BLACK,
                _ => WHITE,
            };
            assert_eq!(pixels.get(x, y), expected, "pixel ({x}, {y})");
        }
    }
}

#[test]
fn bucket_fills_with_each_color_and_undo_restores_the_region() {
    let app = app();
    let primary = Color::rgba(200, 10, 50, 255);
    let secondary = Color::rgba(10, 40, 150, 255);
    {
        let mut state = app.controller.borrow_mut();
        state.set_primary_color(primary).unwrap();
        state.set_secondary_color(secondary).unwrap();
    }
    app.ui.invoke_choose_tool("paint-bucket".into());
    for (button, color) in [
        (PointerEventButton::Left, primary),
        (PointerEventButton::Right, secondary),
    ] {
        click_canvas(&app.ui, button);
        assert_pixels(&app, color);
        assert_history(&app, "Paint Bucket");
        app.ui.invoke_history_undo();
        assert_pixels(&app, WHITE);
    }
}

#[test]
fn horizontal_bucket_fill_paints_primary_then_secondary_rows() {
    let app = app_with_stripe(WHITE);
    let primary = Color::rgba(200, 10, 50, 255);
    let secondary = Color::rgba(10, 40, 150, 255);
    {
        let mut state = app.controller.borrow_mut();
        state.set_primary_color(primary).unwrap();
        state.set_secondary_color(secondary).unwrap();
    }
    app.ui.invoke_choose_tool("paint-bucket".into());
    app.ui
        .global::<ToolOptionsState>()
        .invoke_select_flood_fill(1);
    click_canvas(&app.ui, PointerEventButton::Left);
    let state = app.controller.borrow();
    let pixels = state.document().layers()[0].pixels();
    for x in 0..180 {
        assert_eq!(pixels.get(x, 0), primary);
        assert_eq!(pixels.get(x, 1), secondary);
    }
}

#[test]
fn zero_tolerance_stops_the_wand_at_a_one_channel_difference() {
    let app = app_with_stripe(Color::rgba(254, 255, 255, 255));
    app.ui.invoke_choose_tool("magic-wand".into());
    app.ui
        .global::<ToolOptionsState>()
        .invoke_edit_flood_tolerance(0);
    click_canvas(&app.ui, PointerEventButton::Left);
    assert_eq!(
        app.controller.borrow().selection_bounds(),
        Some((0, 0, 80, 120))
    );
}

#[test]
fn global_wand_selects_both_white_regions_and_skips_the_stripe() {
    let app = app();
    app.ui.invoke_choose_tool("magic-wand".into());
    app.ui
        .global::<ToolOptionsState>()
        .invoke_select_flood_mode(FloodModeChoice::Global);
    click_canvas(&app.ui, PointerEventButton::Left);
    let state = app.controller.borrow();
    assert_eq!(state.selection_bounds(), Some((0, 0, 180, 120)));
    assert_eq!(state.selection_contours().len(), 2);
}

#[test]
fn image_sampling_uses_the_lower_stripe_to_bound_a_fill_on_a_transparent_layer() {
    let app = app();
    app.layers.invoke_add_layer();
    let color = Color::rgba(200, 10, 50, 255);
    app.controller
        .borrow_mut()
        .set_primary_color(color)
        .unwrap();
    app.ui.invoke_choose_tool("paint-bucket".into());
    app.ui
        .global::<ToolOptionsState>()
        .invoke_select_flood_sampling(FloodSamplingChoice::Image);
    click_canvas(&app.ui, PointerEventButton::Left);
    assert_pixels(&app, WHITE);
    let state = app.controller.borrow();
    let top = state.document().layers()[1].pixels();
    for y in 0..120 {
        for x in 0..180 {
            let expected = if x < 80 { color } else { Color::TRANSPARENT };
            assert_eq!(top.get(x, y), expected, "pixel ({x}, {y})");
        }
    }
}
