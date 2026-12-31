use hoshi_controller::{
    AfterClick, FillPattern, LineStyle, PickerSampling, SampleSize, SelectSize, ShapeMode, Tool,
};
use hoshi_core::{
    CurveKind, FloodMode, FloodSampling, GradientKind, GradientMode, GradientRepeat, HistoryLabel,
    LineCap, Resampling, ShapeKind, Tolerance,
};
use hoshi_desktop::{
    AppWindow, ColorsText, DialogsText, PickerAfterClickChoice, PickerSamplingChoice,
    PickerSizeChoice, SelectModeChoice, ShapeKindChoice, SharedController, ToolOptionsState,
    ToolsText, Translations, create_app_with_colors, refresh_workspace,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};
use std::{cell::Cell, rc::Rc};

fn app() -> (
    AppWindow,
    SharedController,
    Rc<hoshi_desktop::ColorPickerWindow>,
) {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state, colors) = create_app_with_colors().unwrap();
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    (ui, state, colors)
}
fn field(ui: &AppWindow, label: &str) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|element| element.accessible_value().is_some())
}
fn key(ui: &AppWindow, text: slint::SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}
fn choose(ui: &AppWindow, label: &str, steps: usize) {
    field(ui, label)
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    for _ in 0..steps {
        key(ui, Key::DownArrow.into());
    }
    key(ui, Key::Return.into());
}
fn point(ui: &AppWindow, x: f32, y: f32) -> (f32, f32) {
    (
        ui.get_offset_x() + x * ui.get_zoom(),
        ui.get_offset_y() + y * ui.get_zoom(),
    )
}

#[test]
fn sections_follow_the_tool_without_moving_the_canvas() {
    let (ui, _, _) = app();
    let top = ui.get_canvas_top();
    let labels = ui.global::<ToolsText>();
    for (tool, expected) in [
        ("paintbrush", [false, true, false]),
        ("eraser", [false, true, false]),
        ("clone-stamp", [false, true, false]),
        ("shapes", [true, false, false]),
        ("color-picker", [false, false, true]),
    ] {
        ui.invoke_choose_tool(tool.into());
        ui.window().take_snapshot().unwrap();
        assert_eq!(
            [
                field(&ui, &labels.get_shape_kind()).is_some(),
                field(&ui, &labels.get_brush_width()).is_some(),
                field(&ui, &labels.get_picker_sample_size()).is_some(),
            ],
            expected,
            "{tool}"
        );
        assert!(field(&ui, &labels.get_select_mode()).is_none(), "{tool}");
        assert!(field(&ui, &labels.get_flood_mode()).is_none(), "{tool}");
        assert!(
            field(&ui, &labels.get_flood_tolerance()).is_none(),
            "{tool}"
        );
        assert_eq!(ui.get_canvas_top(), top, "{tool}");
    }
    ui.hide().unwrap();
}

#[test]
fn gradient_buttons_follow_the_selected_type_and_gate_repeat() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("gradient".into());
    ui.window().take_snapshot().unwrap();
    let labels = ui.global::<ToolsText>();
    let types = [
        (labels.get_gradient_linear(), GradientKind::Linear, true),
        (
            labels.get_gradient_linear_reflected(),
            GradientKind::LinearReflected,
            true,
        ),
        (labels.get_gradient_diamond(), GradientKind::Diamond, true),
        (labels.get_gradient_radial(), GradientKind::Radial, true),
        (labels.get_gradient_conical(), GradientKind::Conical, false),
        (
            labels.get_gradient_spiral_cw(),
            GradientKind::SpiralClockwise,
            false,
        ),
        (
            labels.get_gradient_spiral_ccw(),
            GradientKind::SpiralAnticlockwise,
            false,
        ),
    ];
    let buttons = ElementHandle::find_by_element_id(&ui, "ToolOptionsBar::gradient-options")
        .next()
        .unwrap()
        .query_descendants()
        .match_accessible_role(AccessibleRole::Button)
        .match_predicate(|element| element.accessible_checked().is_some())
        .find_all();
    assert_eq!(buttons.len(), types.len());
    for (button, (label, kind, enabled)) in buttons.iter().zip(&types) {
        assert_eq!(button.accessible_label().as_ref(), Some(label));
        button.mock_single_click(PointerEventButton::Left);
        assert_eq!(state.borrow().settings().gradient.kind, *kind);
        for (other, (_, expected, _)) in buttons.iter().zip(&types) {
            assert_eq!(other.accessible_checked(), Some(kind == expected));
        }
        assert_eq!(
            field(&ui, &labels.get_gradient_repeat())
                .unwrap()
                .accessible_enabled(),
            Some(*enabled)
        );
    }
    ui.hide().unwrap();
}

#[test]
fn gradient_choices_update_settings_and_disappear_with_the_group() {
    let (ui, state, _) = app();
    let labels = ui.global::<ToolsText>();
    let mode = labels.get_gradient_mode();
    let repeat = labels.get_gradient_repeat();
    ui.invoke_choose_tool("gradient".into());
    ui.window().take_snapshot().unwrap();
    choose(&ui, &mode, 1);
    choose(&ui, &repeat, 1);
    assert_eq!(
        state.borrow().settings().gradient.repeat,
        GradientRepeat::Wrapped
    );
    choose(&ui, &repeat, 1);
    let gradient = state.borrow().settings().gradient;
    assert_eq!(gradient.mode, GradientMode::Transparency);
    assert_eq!(gradient.repeat, GradientRepeat::Reflected);
    assert_eq!(
        field(&ui, &mode).unwrap().accessible_value(),
        Some(labels.get_gradient_mode_transparency())
    );
    assert_eq!(
        field(&ui, &repeat).unwrap().accessible_value(),
        Some(labels.get_gradient_repeat_reflected())
    );
    for tool in ["pencil", "paint-bucket", "shapes"] {
        ui.invoke_choose_tool(tool.into());
        ui.window().take_snapshot().unwrap();
        assert!(field(&ui, &mode).is_none());
        assert!(field(&ui, &repeat).is_none());
        assert!(
            ElementHandle::find_by_accessible_label(&ui, &labels.get_gradient_radial())
                .next()
                .is_none()
        );
    }
    ui.hide().unwrap();
}

#[test]
fn move_pixels_resampling_matches_resize_image_order() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("move-pixels".into());
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<DialogsText>();
    let label = ui.global::<Translations>().get_resampling_label();
    assert_eq!(
        state.borrow().settings().pixel_resampling,
        Resampling::Bicubic
    );
    let choices = [
        (
            Resampling::BicubicSmooth,
            text.get_resample_bicubic_smooth(),
        ),
        (Resampling::Bilinear, text.get_resample_bilinear()),
        (
            Resampling::BilinearLowQuality,
            text.get_resample_bilinear_low(),
        ),
        (Resampling::AdaptiveSharp, text.get_resample_adaptive()),
        (Resampling::Lanczos, text.get_resample_lanczos()),
        (Resampling::Fant, text.get_resample_fant()),
        (Resampling::Nearest, text.get_resample_nearest()),
    ];
    for (method, name) in choices {
        choose(&ui, &label, 1);
        assert_eq!(state.borrow().settings().pixel_resampling, method);
        assert_eq!(state.borrow().document().pixel_resampling(), method);
        assert_eq!(field(&ui, &label).unwrap().accessible_value(), Some(name));
    }
    field(&ui, &label)
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    for _ in 0..7 {
        key(&ui, Key::UpArrow.into());
    }
    key(&ui, Key::Return.into());
    assert_eq!(
        state.borrow().settings().pixel_resampling,
        Resampling::Bicubic
    );
    assert_eq!(
        field(&ui, &label).unwrap().accessible_value(),
        Some(text.get_resample_bicubic())
    );
    ui.hide().unwrap();
}

#[test]
fn resampling_only_appears_for_move_pixels_and_follows_tools_and_tabs() {
    let (ui, state, _) = app();
    let first = state.borrow().active_id().unwrap();
    let text = ui.global::<DialogsText>();
    let label = ui.global::<Translations>().get_resampling_label();
    let switch = |tool: &str| {
        ui.invoke_choose_tool(tool.into());
        ui.window().take_snapshot().unwrap();
    };
    switch("move-pixels");
    choose(&ui, &label, 5);
    for tool in [
        "rectangle-select",
        "lasso-select",
        "ellipse-select",
        "magic-wand",
        "pan",
        "paint-bucket",
        "paintbrush",
        "eraser",
        "pencil",
        "clone-stamp",
        "color-picker",
        "line-curve",
        "shapes",
    ] {
        switch(tool);
        assert!(field(&ui, &label).is_none(), "{tool}");
    }
    switch("move-pixels");
    assert_eq!(
        field(&ui, &label).unwrap().accessible_value(),
        Some(text.get_resample_lanczos())
    );
    state
        .borrow_mut()
        .new_image(32, 32, 96., hoshi_core::Color::TRANSPARENT)
        .unwrap();
    refresh_workspace(&ui, &state);
    assert_eq!(
        state.borrow().document().pixel_resampling(),
        Resampling::Lanczos
    );
    switch("move-pixels");
    choose(&ui, &label, 1);
    ui.invoke_activate_document(first as i32);
    assert_eq!(
        state.borrow().document().pixel_resampling(),
        Resampling::Fant
    );
    assert_eq!(
        field(&ui, &label).unwrap().accessible_value(),
        Some(text.get_resample_fant())
    );
    ui.hide().unwrap();
}

#[test]
fn brush_and_eraser_share_validated_size_and_antialiasing() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("paintbrush".into());
    ui.window().take_snapshot().unwrap();
    field(&ui, &ui.global::<ToolsText>().get_brush_width())
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    key(&ui, "a".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    key(&ui, Key::Backspace.into());
    for c in "4.5".chars() {
        key(&ui, c.to_string().into());
    }
    key(&ui, Key::Return.into());
    assert_eq!(state.borrow().brush_width(), 4.5);
    for bad in [0., 2001.] {
        ui.global::<ToolOptionsState>().invoke_edit_brush_width(bad);
        assert_eq!(state.borrow().brush_width(), 4.5);
    }
    let antialias = ElementHandle::find_by_accessible_label(
        &ui,
        &ui.global::<Translations>().get_antialiasing(),
    )
    .find(|e| e.accessible_checked().is_some())
    .unwrap();
    antialias.mock_single_click(PointerEventButton::Left);
    assert!(!state.borrow().antialiasing());
    ui.invoke_choose_tool("eraser".into());
    ui.window().take_snapshot().unwrap();
    assert_eq!(
        field(&ui, &ui.global::<ToolsText>().get_brush_width())
            .unwrap()
            .accessible_value()
            .as_deref(),
        Some("4.5")
    );
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.hide().unwrap();
}

#[test]
fn shape_options_draw_and_finish_an_ellipse_with_one_history_entry() {
    let (ui, state, _) = app();
    ui.window().set_size(LogicalSize::new(1600., 850.));
    ui.window().take_snapshot().unwrap();
    choose(&ui, &ui.global::<ToolsText>().get_shape_kind(), 2);
    assert_eq!(state.borrow().shape_kind(), ShapeKind::Ellipse);
    let text = ui.global::<Translations>();
    choose(&ui, &text.get_draw_mode(), 2);
    replace_bound(&ui, &text.get_outline_width(), "6.5");
    key(&ui, Key::Return.into());
    choose(&ui, &ui.global::<ToolsText>().get_line_style(), 3);
    choose(&ui, &text.get_fill_pattern(), 7);
    ElementHandle::find_by_accessible_label(&ui, &text.get_antialiasing())
        .find(|element| element.accessible_checked().is_some())
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().shape_mode(), ShapeMode::Both);
    assert_eq!(state.borrow().stroke_width_pixels(), 6.5);
    assert_eq!(state.borrow().line_style(), LineStyle::DashDot);
    assert_eq!(state.borrow().fill_pattern(), FillPattern::Checkerboard);
    assert!(!state.borrow().antialiasing());
    let start = point(&ui, 40., 40.);
    let end = point(&ui, 140., 120.);
    ui.invoke_pointer_down(start.0, start.1);
    ui.invoke_pointer_move(end.0, end.1);
    ui.invoke_pointer_up(end.0, end.1);
    assert_eq!(
        state.borrow().document().active_shape().unwrap().kind,
        ShapeKind::Ellipse
    );
    assert_eq!(state.borrow().document().undo_len(), 0);
    assert!(ui.get_has_shape());
    let finish = ElementHandle::find_by_accessible_label(
        &ui,
        &ui.global::<Translations>().get_finish_shape(),
    )
    .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
    .unwrap();
    finish.mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert!(!ui.get_has_shape());
    assert_eq!(
        state
            .borrow()
            .document()
            .history_steps()
            .last()
            .unwrap()
            .label,
        HistoryLabel::Ellipse
    );
    ui.global::<ToolOptionsState>()
        .invoke_select_shape_kind(ShapeKindChoice::Rectangle);
    assert_eq!(state.borrow().shape_kind(), ShapeKind::Rectangle);
    ui.hide().unwrap();
}

#[test]
fn rounded_rectangle_corner_size_updates_the_preview_and_next_shape() {
    let (ui, state, _) = app();
    let text = ui.global::<Translations>();
    let corner = || field(&ui, &text.get_corner_size());
    assert!(corner().is_none());
    choose(&ui, &ui.global::<ToolsText>().get_shape_kind(), 1);
    ui.window().take_snapshot().unwrap();
    assert_eq!(state.borrow().shape_kind(), ShapeKind::RoundedRectangle);
    assert_eq!(
        ui.global::<ToolOptionsState>().get_shape_kind(),
        ShapeKindChoice::RoundedRectangle
    );
    assert_eq!(corner().unwrap().accessible_value().as_deref(), Some("20"));

    let draw = || {
        let start = point(&ui, 40., 40.);
        let end = point(&ui, 140., 120.);
        ui.invoke_pointer_down(start.0, start.1);
        ui.invoke_pointer_move(end.0, end.1);
        ui.invoke_pointer_up(end.0, end.1);
        state.borrow().document().active_shape().unwrap()
    };
    let first = draw();
    assert_eq!(first.kind, ShapeKind::RoundedRectangle);
    assert_eq!(first.corner_radius, 20.);
    replace_bound(&ui, &text.get_corner_size(), "12");
    key(&ui, Key::Return.into());
    assert_eq!(
        state
            .borrow()
            .document()
            .active_shape()
            .unwrap()
            .corner_radius,
        12.
    );
    key(&ui, Key::UpArrow.into());
    assert_eq!(state.borrow().corner_radius(), 13.);
    key(&ui, Key::DownArrow.into());
    assert_eq!(state.borrow().corner_radius(), 12.);
    assert_eq!(state.borrow().document().undo_len(), 0);
    button(&ui, &text.get_finish_shape()).mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(draw().corner_radius, 12.);
    ui.global::<ToolOptionsState>()
        .invoke_select_shape_kind(ShapeKindChoice::Ellipse);
    ui.window().take_snapshot().unwrap();
    assert!(corner().is_none());
    ui.hide().unwrap();
}

#[test]
fn invalid_corner_size_restores_the_field_and_reports_the_error() {
    let (ui, state, _) = app();
    ui.global::<ToolOptionsState>()
        .invoke_select_shape_kind(ShapeKindChoice::RoundedRectangle);
    ui.window().take_snapshot().unwrap();
    let label = ui.global::<Translations>().get_corner_size();
    for bad in ["-1", "1001", "abc"] {
        ui.set_status("".into());
        replace_bound(&ui, &label, bad);
        key(&ui, Key::Return.into());
        assert!(ui.get_status().contains("InvalidInput"), "{bad}");
        assert_eq!(state.borrow().corner_radius(), 20.);
        assert_eq!(
            field(&ui, &label).unwrap().accessible_value().as_deref(),
            Some("20")
        );
    }
    ui.hide().unwrap();
}

#[test]
fn corner_size_follows_the_shape_choice_between_tabs() {
    let (ui, state, _) = app();
    let first = state.borrow().active_id().unwrap();
    ui.global::<ToolOptionsState>()
        .invoke_select_shape_kind(ShapeKindChoice::RoundedRectangle);
    ui.global::<ToolOptionsState>()
        .invoke_edit_corner_radius("0".into());
    state
        .borrow_mut()
        .new_image(32, 32, 96., hoshi_core::Color::TRANSPARENT)
        .unwrap();
    assert_eq!(state.borrow().corner_radius(), 0.);
    ui.global::<ToolOptionsState>()
        .invoke_edit_corner_radius("1000".into());
    state.borrow_mut().activate(first).unwrap();
    refresh_workspace(&ui, &state);
    assert_eq!(
        ui.global::<ToolOptionsState>().get_shape_kind(),
        ShapeKindChoice::RoundedRectangle
    );
    assert_eq!(ui.global::<ToolOptionsState>().get_corner_radius(), 1000.);
    ui.hide().unwrap();
}

#[test]
fn screen_is_a_session_choice_with_image_canvas_sampling_and_one_entry_point() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("color-picker".into());
    ui.window().take_snapshot().unwrap();
    choose(&ui, &ui.global::<ToolsText>().get_picker_sampling(), 2);
    assert_eq!(
        state.borrow().settings().picker.sampling,
        PickerSampling::Image
    );
    assert!(ui.get_picker_screen_sampling());
    refresh_workspace(&ui, &state);
    assert_eq!(
        ui.global::<ToolOptionsState>().get_picker_sampling(),
        PickerSamplingChoice::Screen
    );
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    ui.global::<ToolOptionsState>()
        .on_pick_screen(move || observed.set(observed.get() + 1));
    ui.window().take_snapshot().unwrap();
    ElementHandle::find_by_accessible_label(
        &ui,
        &ui.global::<Translations>().get_pick_from_screen(),
    )
    .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
    .unwrap()
    .mock_single_click(PointerEventButton::Left);
    assert_eq!(calls.get(), 1);
    for (choice, expected) in [
        (PickerSamplingChoice::Layer, PickerSampling::Layer),
        (PickerSamplingChoice::Image, PickerSampling::Image),
    ] {
        ui.global::<ToolOptionsState>()
            .invoke_select_picker_sampling(choice);
        assert_eq!(state.borrow().settings().picker.sampling, expected);
        assert_eq!(
            ui.global::<ToolOptionsState>().get_picker_sampling(),
            choice
        );
        assert!(!ui.get_picker_screen_sampling());
    }
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.hide().unwrap();
}

#[test]
fn every_picker_size_and_after_click_choice_preserves_other_settings_and_history() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("color-picker".into());
    for (choice, size) in [
        (PickerSizeChoice::Square3, SampleSize::Square3),
        (PickerSizeChoice::Square5, SampleSize::Square5),
        (PickerSizeChoice::Square11, SampleSize::Square11),
        (PickerSizeChoice::Square31, SampleSize::Square31),
        (PickerSizeChoice::Square51, SampleSize::Square51),
        (PickerSizeChoice::Single, SampleSize::Single),
    ] {
        let mut expected = state.borrow().settings();
        expected.picker.size = size;
        ui.global::<ToolOptionsState>()
            .invoke_select_picker_size(choice);
        assert_eq!(state.borrow().settings(), expected);
        assert_eq!(ui.global::<ToolOptionsState>().get_picker_size(), choice);
    }
    for (choice, after_click) in [
        (
            PickerAfterClickChoice::PreviousTool,
            AfterClick::PreviousTool,
        ),
        (
            PickerAfterClickChoice::SwitchToPencil,
            AfterClick::SwitchToPencil,
        ),
        (PickerAfterClickChoice::DoNotSwitch, AfterClick::DoNotSwitch),
    ] {
        let mut expected = state.borrow().settings();
        expected.picker.after_click = after_click;
        ui.global::<ToolOptionsState>()
            .invoke_select_picker_after_click(choice);
        assert_eq!(state.borrow().settings(), expected);
        assert_eq!(
            ui.global::<ToolOptionsState>().get_picker_after_click(),
            choice
        );
    }
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.hide().unwrap();
}

#[test]
fn previous_tool_restores_brush_after_a_real_canvas_pick() {
    let (ui, state, _) = app();
    ui.global::<ToolOptionsState>()
        .invoke_select_picker_after_click(PickerAfterClickChoice::PreviousTool);
    ui.invoke_choose_tool("paintbrush".into());
    ui.invoke_choose_tool("color-picker".into());
    let p = point(&ui, 30., 30.);
    let position = LogicalPosition::new(ui.get_canvas_left() + p.0, ui.get_canvas_top() + p.1);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    assert_eq!(state.borrow().tool(), Tool::Brush);
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.hide().unwrap();
}

#[test]
fn obsolete_controls_are_absent_and_the_colors_rail_button_still_opens_colors() {
    let (ui, _, _) = app();
    let text = ui.global::<Translations>();
    assert_eq!(
        ElementHandle::find_by_accessible_label(&ui, &text.get_tool()).count(),
        0
    );
    ui.set_in_window_panels(true);
    ui.invoke_choose_tool("paintbrush".into());
    ui.window().take_snapshot().unwrap();
    ui.invoke_hide_colors();
    let rails = ElementHandle::find_by_element_type_name(&ui, "DrawingTools").collect::<Vec<_>>();
    assert!(!rails.is_empty());
    for rail in rails {
        let label = ui.global::<ToolsText>().get_brush_width();
        assert!(
            rail.query_descendants()
                .match_predicate(move |e| e.accessible_label() == Some(label.clone()))
                .find_first()
                .is_none()
        );
    }
    let screen_picker = ui.global::<ColorsText>().get_screen_picker();
    assert_eq!(
        ElementHandle::find_by_accessible_label(&ui, &screen_picker).count(),
        0
    );
    ElementHandle::find_by_accessible_label(&ui, &text.get_colors())
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert!(ui.get_colors_visible());
    assert_eq!(
        ElementHandle::find_by_accessible_label(&ui, &screen_picker).count(),
        0
    );
    ui.hide().unwrap();
}

fn button(ui: &AppWindow, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
}

fn replace_bound(ui: &AppWindow, label: &str, value: &str) {
    field(ui, label)
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    key(ui, "a".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    for character in value.chars() {
        key(ui, character.to_string().into());
    }
}

#[test]
fn shape_bounds_overflow_is_reachable_and_disables_fields_without_a_shape() {
    let (ui, state, _) = app();
    let min_width_rule = include_str!("../ui/main-window.slint")
        .lines()
        .find_map(|line| line.trim().strip_prefix("min-width: max("))
        .unwrap();
    let (floor, layout_padding) = min_width_rule
        .strip_suffix("px);")
        .unwrap()
        .split_once("px, root.layout-min-width * 1px + ")
        .unwrap();
    let min_width = floor
        .parse::<f32>()
        .unwrap()
        .max(ui.get_layout_min_width() + layout_padding.parse::<f32>().unwrap());
    ui.window().set_size(LogicalSize::new(min_width, 850.));
    ui.invoke_choose_tool("shapes".into());
    ui.window().take_snapshot().unwrap();

    let labels = ui.global::<Translations>();
    let more = button(&ui, &labels.get_more_options());
    let finish = button(&ui, &labels.get_finish_shape());
    assert!(more.absolute_position().x + more.size().width <= finish.absolute_position().x);
    more.mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    for label in [
        labels.get_bounds_x(),
        labels.get_bounds_y(),
        labels.get_bounds_width(),
        labels.get_bounds_height(),
    ] {
        assert_eq!(
            field(&ui, &label).unwrap().accessible_enabled(),
            Some(false)
        );
    }
    key(&ui, Key::Escape.into());
    assert!(field(&ui, &labels.get_bounds_x()).is_none());
    assert_eq!(state.borrow().document().undo_len(), 0);
}

#[test]
fn shape_bounds_overflow_preserves_edits_after_reopening() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("shapes".into());
    let start = point(&ui, 20., 20.);
    let end = point(&ui, 100., 60.);
    ui.invoke_pointer_down(start.0, start.1);
    ui.invoke_pointer_move(end.0, end.1);
    ui.invoke_pointer_up(end.0, end.1);

    let labels = ui.global::<Translations>();
    let x = labels.get_bounds_x();
    let y = labels.get_bounds_y();
    let width = labels.get_bounds_width();
    let more = button(&ui, &labels.get_more_options());
    more.mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    replace_bound(&ui, &x, "40");
    key(&ui, Key::Return.into());
    assert_eq!(state.borrow().document().active_shape().unwrap().x, 40);

    ElementHandle::find_by_accessible_label(&ui, &labels.get_lock_ratio_label())
        .find(|element| element.accessible_checked().is_some())
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert!(ui.global::<ToolOptionsState>().get_shape_bounds_locked());
    replace_bound(&ui, &width, "160");
    field(&ui, &y)
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    let shape = state.borrow().document().active_shape().unwrap();
    assert_eq!((shape.width, shape.height), (160, 80));

    key(&ui, Key::Escape.into());
    assert!(field(&ui, &x).is_none());
    assert_eq!(state.borrow().document().active_shape(), Some(shape));
    assert_eq!(state.borrow().document().undo_len(), 0);

    more.mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    assert_eq!(
        field(&ui, &x).unwrap().accessible_value().as_deref(),
        Some("40")
    );
    assert!(ui.global::<ToolOptionsState>().get_shape_bounds_locked());
    assert_eq!(
        field(&ui, &width).unwrap().accessible_value().as_deref(),
        Some("160")
    );

    replace_bound(&ui, &x, "64");
    let position = LogicalPosition::new(0., 0.);
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    ui.window().take_snapshot().unwrap();
    assert!(field(&ui, &x).is_none());
    assert_eq!(state.borrow().document().active_shape().unwrap().x, 64);
    assert_eq!(state.borrow().document().undo_len(), 0);
}

#[test]
fn numeric_fields_apply_on_enter_preserve_edit_mode_and_track_mouse_edits() {
    let (ui, state, _) = app();
    let start = point(&ui, 30., 40.);
    let end = point(&ui, 110., 80.);
    ui.invoke_pointer_down(start.0, start.1);
    ui.invoke_pointer_move(end.0, end.1);
    ui.invoke_pointer_up(end.0, end.1);
    button(&ui, &ui.global::<Translations>().get_more_options())
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    let type_value = |label, value| {
        replace_bound(&ui, label, value);
        key(&ui, Key::Return.into());
    };
    assert_eq!(ui.global::<ToolOptionsState>().get_shape_width_text(), "80");
    type_value("Shape X position", "-42");
    assert_eq!(state.borrow().document().active_shape().unwrap().x, -42);
    assert_eq!(
        state.borrow().document().undo_len(),
        0,
        "Enter in a field must not commit the shape"
    );
    type_value("Shape Y position", "55");
    assert_eq!(state.borrow().document().active_shape().unwrap().y, 55);
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(
        &ui,
        "Lock shape aspect ratio",
    )
    .next()
    .unwrap()
    .mock_single_click(PointerEventButton::Left);
    type_value("Shape width", "83");
    let rounded = state.borrow().document().active_shape();
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, "Shape height")
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    key(&ui, Key::Tab.into());
    assert_eq!(
        state.borrow().document().active_shape(),
        rounded,
        "tabbing through an untouched field must not round its partner again"
    );
    type_value("Shape width", "200");
    let shape = state.borrow().document().active_shape().unwrap();
    assert_eq!((shape.width, shape.height), (200, 100));
    type_value("Shape height", "0");
    assert_eq!(state.borrow().document().active_shape(), Some(shape));
    type_value("Shape height", "60");
    assert_eq!(state.borrow().document().active_shape().unwrap().width, 120);
    ui.global::<ToolOptionsState>()
        .invoke_edit_shape_bound(0, "16777217".into(), false);
    assert_eq!(
        state.borrow().document().active_shape().unwrap().x,
        16777217,
        "coordinates must not lose precision through f32"
    );
    ui.global::<ToolOptionsState>()
        .invoke_edit_shape_bound(0, "20".into(), false);
    ui.invoke_action(3);
    assert_eq!(ui.global::<ToolOptionsState>().get_shape_width_text(), "");
    ui.global::<ToolOptionsState>()
        .invoke_edit_shape_bound(2, "500".into(), false);
    assert!(state.borrow().document().active_shape().is_none());
    ui.hide().unwrap();
}

fn control(ui: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|element| element.accessible_role() == Some(role))
        .unwrap()
}

fn enter_percent(ui: &AppWindow, field: &ElementHandle, value: &str) {
    field.mock_single_click(PointerEventButton::Left);
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    key(ui, "a".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    key(ui, Key::Backspace.into());
    for c in value.chars() {
        key(ui, c.to_string().into());
    }
    key(ui, Key::Return.into());
}

#[test]
fn brush_hardness_control_tracks_tool_options_state() {
    let (ui, _, _) = app();
    ui.window().set_size(LogicalSize::new(1600., 850.));
    ui.invoke_choose_tool("paintbrush".into());
    ui.window().take_snapshot().unwrap();
    let label = ui.global::<ToolsText>().get_brush_hardness();
    let hardness = control(&ui, &label, AccessibleRole::TextInput);

    ui.global::<ToolOptionsState>().set_brush_hardness(63);
    ui.window().take_snapshot().unwrap();
    assert_eq!(hardness.accessible_value().as_deref(), Some("63 %"));
    ui.hide().unwrap();
}

#[test]
fn bucket_tolerance_control_updates_controller_settings() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("paint-bucket".into());
    ui.window().take_snapshot().unwrap();
    let label = ui.global::<ToolsText>().get_flood_tolerance();
    let tolerance = control(&ui, &label, AccessibleRole::TextInput);

    enter_percent(&ui, &tolerance, "42");
    assert_eq!(
        state.borrow().settings().flood.tolerance,
        Tolerance::new(42).unwrap()
    );
    ui.hide().unwrap();
}

#[test]
fn brush_options_show_defaults_and_share_commits_with_eraser() {
    let (ui, state, _) = app();
    ui.window().set_size(LogicalSize::new(1600., 850.));
    ui.invoke_choose_tool("paintbrush".into());
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<Translations>();
    let tools = ui.global::<ToolsText>();
    let hardness = control(&ui, &tools.get_brush_hardness(), AccessibleRole::TextInput);
    let spacing = control(&ui, &tools.get_brush_spacing(), AccessibleRole::TextInput);
    let fill = field(&ui, &tools.get_brush_fill()).unwrap();
    let smoothing = control(&ui, &text.get_path_smoothing(), AccessibleRole::Checkbox);
    let antialias = control(&ui, &text.get_antialiasing(), AccessibleRole::Checkbox);
    let positions = [&hardness, &spacing, &fill, &smoothing, &antialias]
        .map(|element| element.absolute_position().x);
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(hardness.accessible_value().as_deref(), Some("75 %"));
    assert_eq!(spacing.accessible_value().as_deref(), Some("15 %"));
    assert_eq!(
        fill.accessible_value().as_deref(),
        Some(tools.get_pattern_solid().as_str())
    );
    assert_eq!(smoothing.accessible_checked(), Some(false));
    assert_eq!(antialias.accessible_checked(), Some(true));

    let undo_len = state.borrow().document().undo_len();
    enter_percent(&ui, &hardness, "40");
    assert_eq!(state.borrow().brush_settings().hardness.get(), 40);
    for bad in ["0", "1001"] {
        enter_percent(&ui, &spacing, bad);
        assert_eq!(state.borrow().brush_settings().spacing.get(), 15);
        assert_eq!(spacing.accessible_value().as_deref(), Some("15"));
    }

    let shape_fill = state.borrow().fill_pattern();
    choose(&ui, &tools.get_brush_fill(), 1);
    assert_eq!(
        state.borrow().brush_settings().fill,
        FillPattern::Horizontal
    );
    assert_eq!(state.borrow().fill_pattern(), shape_fill);
    smoothing.mock_single_click(PointerEventButton::Left);
    assert!(state.borrow().brush_settings().smoothing);
    assert_eq!(state.borrow().document().undo_len(), undo_len);

    ui.invoke_choose_tool("eraser".into());
    ui.window().take_snapshot().unwrap();
    assert_eq!(
        control(&ui, &tools.get_brush_hardness(), AccessibleRole::TextInput)
            .accessible_value()
            .as_deref(),
        Some("40 %")
    );
    assert_eq!(ui.global::<ToolOptionsState>().get_brush_fill(), 1);
    assert!(ui.global::<ToolOptionsState>().get_brush_smoothing());
    ui.hide().unwrap();
}

#[test]
fn brush_slider_commits_on_release() {
    let (ui, state, _) = app();
    ui.window().set_size(LogicalSize::new(1600., 850.));
    ui.invoke_choose_tool("paintbrush".into());
    ui.window().take_snapshot().unwrap();
    let label = ui.global::<ToolsText>().get_brush_hardness();
    let slider = control(&ui, &label, AccessibleRole::Slider);
    let origin = slider.absolute_position();
    let size = slider.size();
    let point = |fraction: f32| {
        LogicalPosition::new(
            origin.x + size.width * fraction,
            origin.y + size.height / 2.,
        )
    };
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: point(0.75),
        button,
    });
    for fraction in [0.55, 0.35, 0.25] {
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: point(fraction),
        });
        assert_eq!(state.borrow().brush_settings().hardness.get(), 75);
    }
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: point(0.25),
        button,
    });
    assert!(state.borrow().brush_settings().hardness.get() < 75);
    ui.hide().unwrap();
}

#[test]
fn narrow_brush_bar_moves_extra_controls_into_the_overflow() {
    let (ui, _, _) = app();
    ui.window().set_size(LogicalSize::new(650., 850.));
    ui.invoke_choose_tool("paintbrush".into());
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<Translations>();
    let tools = ui.global::<ToolsText>();
    control(&ui, &text.get_more_options(), AccessibleRole::Button)
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    let positions = [
        (tools.get_brush_hardness(), AccessibleRole::TextInput),
        (tools.get_brush_spacing(), AccessibleRole::TextInput),
        (tools.get_brush_fill(), AccessibleRole::Combobox),
        (text.get_path_smoothing(), AccessibleRole::Checkbox),
    ]
    .map(|(label, role)| control(&ui, &label, role).absolute_position().y);
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    ui.hide().unwrap();
}

#[test]
fn line_options_restyle_live_curve_before_one_commit() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("line-curve".into());
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<Translations>();
    assert!(field(&ui, &text.get_draw_mode()).is_none());
    assert!(
        ElementHandle::find_by_accessible_label(&ui, &text.get_more_options())
            .all(|e| e.accessible_role() != Some(AccessibleRole::Button))
    );
    choose(&ui, &text.get_curve_type(), 1);
    choose(&ui, &text.get_start_cap(), 2);
    choose(&ui, &text.get_end_cap(), 3);
    let settings = state.borrow().settings().line;
    assert_eq!(settings.kind, CurveKind::Spline);
    assert_eq!(settings.start_cap, LineCap::Arrow);
    assert_eq!(settings.end_cap, LineCap::FilledArrow);

    let start = point(&ui, 40., 40.);
    let end = point(&ui, 140., 120.);
    ui.invoke_pointer_down(start.0, start.1);
    ui.invoke_pointer_move(end.0, end.1);
    ui.invoke_pointer_up(end.0, end.1);
    {
        let workspace = state.borrow();
        let line = workspace.document().active_line().unwrap();
        assert_eq!(line.kind, settings.kind);
        assert_eq!(line.start_cap, settings.start_cap);
        assert_eq!(line.end_cap, settings.end_cap);
    }
    assert_eq!(state.borrow().document().undo_len(), 0);
    choose(&ui, &text.get_curve_type(), 1);
    assert_eq!(
        state.borrow().document().active_line().unwrap().kind,
        CurveKind::Bezier
    );
    assert_eq!(state.borrow().document().undo_len(), 0);
    button(&ui, &text.get_finish_shape()).mock_single_click(PointerEventButton::Left);
    assert_eq!(state.borrow().document().undo_len(), 1);
    ui.hide().unwrap();
}

#[test]
fn shapes_show_shared_line_options() {
    let (ui, _, _) = app();
    ui.window().set_size(LogicalSize::new(2000., 850.));
    ui.invoke_choose_tool("line-curve".into());
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<Translations>();
    let tools = ui.global::<ToolsText>();
    let antialias = || {
        ElementHandle::find_by_accessible_label(&ui, &text.get_antialiasing())
            .find(|e| e.accessible_checked().is_some())
            .unwrap()
    };
    replace_bound(&ui, &text.get_outline_width(), "6.5");
    key(&ui, Key::Return.into());
    choose(&ui, &tools.get_line_style(), 1);
    choose(&ui, &text.get_fill_pattern(), 1);
    antialias().mock_single_click(PointerEventButton::Left);
    ui.invoke_choose_tool("shapes".into());
    ui.window().take_snapshot().unwrap();
    for (label, expected) in [
        (text.get_outline_width(), slint::SharedString::from("6.5")),
        (tools.get_line_style(), tools.get_line_dash()),
        (text.get_fill_pattern(), tools.get_pattern_horizontal()),
    ] {
        assert_eq!(
            field(&ui, &label).unwrap().accessible_value().as_deref(),
            Some(expected.as_str())
        );
    }
    assert_eq!(antialias().accessible_checked(), Some(false));
    ui.hide().unwrap();
}

#[test]
fn bucket_fill_choices_survive_switching_to_the_wand() {
    let (ui, state, _) = app();
    let text = ui.global::<ToolsText>();
    let label = text.get_brush_fill();
    ui.invoke_choose_tool("paint-bucket".into());
    ui.window().take_snapshot().unwrap();
    assert_eq!(
        field(&ui, &label).unwrap().accessible_value(),
        Some(text.get_pattern_solid())
    );
    for pattern in [
        FillPattern::Horizontal,
        FillPattern::Vertical,
        FillPattern::ForwardDiagonal,
        FillPattern::BackwardDiagonal,
        FillPattern::Cross,
        FillPattern::DiagonalCross,
        FillPattern::Checkerboard,
    ] {
        choose(&ui, &label, 1);
        assert_eq!(state.borrow().settings().flood.fill, pattern);
    }
    assert_eq!(state.borrow().brush_settings().fill, FillPattern::Solid);
    ui.invoke_choose_tool("magic-wand".into());
    ui.window().take_snapshot().unwrap();
    assert!(field(&ui, &label).is_none());
    ui.invoke_choose_tool("paint-bucket".into());
    ui.window().take_snapshot().unwrap();
    assert_eq!(
        state.borrow().settings().flood.fill,
        FillPattern::Checkerboard
    );
    assert_eq!(
        field(&ui, &label).unwrap().accessible_value(),
        Some(text.get_pattern_checkerboard())
    );
    ui.global::<ToolOptionsState>().invoke_select_flood_fill(0);
    assert_eq!(state.borrow().settings().flood.fill, FillPattern::Solid);
    ui.hide().unwrap();
}

#[test]
fn wand_and_bucket_share_flood_options_and_reject_invalid_tolerance() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("magic-wand".into());
    ui.window().take_snapshot().unwrap();
    let text = ui.global::<ToolsText>();
    let tolerance = || control(&ui, &text.get_flood_tolerance(), AccessibleRole::TextInput);
    let assert_options = |mode, sampling, percent: &str| {
        assert_eq!(
            field(&ui, &text.get_flood_mode())
                .unwrap()
                .accessible_value(),
            Some(mode)
        );
        assert_eq!(
            field(&ui, &text.get_picker_sampling())
                .unwrap()
                .accessible_value(),
            Some(sampling)
        );
        assert_eq!(tolerance().accessible_value().as_deref(), Some(percent));
    };
    assert_options(
        text.get_flood_contiguous(),
        text.get_picker_sampling_layer(),
        "50 %",
    );
    enter_percent(&ui, &tolerance(), "35");
    for bad in ["-1", "101"] {
        enter_percent(&ui, &tolerance(), bad);
        assert_eq!(
            state.borrow().settings().flood.tolerance,
            Tolerance::new(35).unwrap()
        );
        assert_eq!(tolerance().accessible_value().as_deref(), Some("35"));
    }
    choose(&ui, &text.get_flood_mode(), 1);
    choose(&ui, &text.get_picker_sampling(), 1);
    let flood = state.borrow().settings().flood;
    assert_eq!(flood.mode, FloodMode::Global);
    assert_eq!(flood.sampling, FloodSampling::Image);
    assert_eq!(flood.tolerance, Tolerance::new(35).unwrap());
    ui.invoke_choose_tool("paint-bucket".into());
    ui.window().take_snapshot().unwrap();
    assert_options(
        text.get_flood_global(),
        text.get_picker_sampling_image(),
        "35 %",
    );
    assert_eq!(state.borrow().document().undo_len(), 0);
    ui.hide().unwrap();
}

#[test]
fn selection_modes_remember_separate_dimensions_across_tools() {
    let (ui, state, _) = app();
    let text = ui.global::<ToolsText>();
    let mode = text.get_select_mode();
    let width = text.get_select_width();
    let height = text.get_select_height();
    let switch = |tool: &str| {
        ui.invoke_choose_tool(tool.into());
        ui.window().take_snapshot().unwrap();
    };
    let value = |label: &str| field(&ui, label).and_then(|field| field.accessible_value());
    let enter = |label: &str, number: &str| {
        replace_bound(&ui, label, number);
        key(&ui, Key::Return.into());
    };
    let size = || state.borrow().settings().select.size();
    let ratio = |height| SelectSize::FixedRatio { width: 2., height };
    let fixed = SelectSize::FixedSize {
        width: 10,
        height: 5,
    };
    switch("rectangle-select");
    assert_eq!(value(&mode), Some(text.get_select_mode_normal()));
    assert!(value(&width).is_none() && value(&height).is_none());
    choose(&ui, &mode, 1);
    ui.window().take_snapshot().unwrap();
    assert_eq!(value(&width).as_deref(), Some("1"));
    assert_eq!(value(&height).as_deref(), Some("1"));
    enter(&width, "2");
    assert_eq!(size(), ratio(1.));
    enter(&height, "1.5");
    choose(&ui, &mode, 1);
    ui.window().take_snapshot().unwrap();
    assert_eq!(value(&width).as_deref(), Some("100"));
    assert_eq!(value(&height).as_deref(), Some("100"));
    enter(&width, "10");
    enter(&height, "5");
    for tool in ["lasso-select", "magic-wand", "pencil"] {
        switch(tool);
        assert!(value(&mode).is_none(), "{tool}");
    }
    switch("ellipse-select");
    assert_eq!(value(&mode), Some(text.get_select_mode_size()));
    assert_eq!(value(&width).as_deref(), Some("10"));
    assert_eq!(value(&height).as_deref(), Some("5"));
    assert_eq!(size(), fixed);
    field(&ui, &mode)
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    key(&ui, Key::UpArrow.into());
    key(&ui, Key::UpArrow.into());
    key(&ui, Key::Return.into());
    assert_eq!(size(), SelectSize::Normal);
    choose(&ui, &mode, 1);
    assert_eq!(size(), ratio(1.5));
    choose(&ui, &mode, 1);
    assert_eq!(size(), fixed);
    ui.hide().unwrap();
}

#[test]
fn invalid_selection_dimensions_restore_the_last_valid_value() {
    let (ui, state, _) = app();
    ui.invoke_choose_tool("ellipse-select".into());
    let width = ui.global::<ToolsText>().get_select_width();
    let over_limit = (hoshi_core::MAX_DIMENSION + 1).to_string();
    for (mode, bad_values) in [
        (SelectModeChoice::FixedRatio, ["0", "-1", "NaN", "inf"]),
        (
            SelectModeChoice::FixedSize,
            ["0", "", "1.5", over_limit.as_str()],
        ),
    ] {
        ui.global::<ToolOptionsState>()
            .invoke_edit_select(mode, "12".into(), "3".into());
        ui.window().take_snapshot().unwrap();
        let previous = state.borrow().settings().select;
        for bad in bad_values {
            ui.set_status("".into());
            replace_bound(&ui, &width, bad);
            if bad.is_empty() {
                key(&ui, Key::Backspace.into());
            }
            key(&ui, Key::Return.into());
            assert!(ui.get_status().contains("InvalidInput"), "{bad}");
            assert_eq!(state.borrow().settings().select, previous);
            assert_eq!(
                field(&ui, &width).unwrap().accessible_value().as_deref(),
                Some("12")
            );
        }
    }
    ui.hide().unwrap();
}

#[test]
fn shape_dropdown_selects_all_presets_in_order() {
    let (ui, state, _) = app();
    let label = ui.global::<ToolsText>().get_shape_kind();
    let text = ui.global::<Translations>();
    for (index, (kind, name)) in [
        (ShapeKind::Rectangle, text.get_rectangle()),
        (ShapeKind::RoundedRectangle, text.get_rounded_rectangle()),
        (ShapeKind::Ellipse, text.get_ellipse()),
        (ShapeKind::Diamond, text.get_diamond()),
        (ShapeKind::Trapezoid, text.get_trapezoid()),
        (ShapeKind::Parallelogram, text.get_parallelogram()),
        (ShapeKind::Triangle, text.get_triangle()),
        (ShapeKind::RightTriangle, text.get_right_triangle()),
        (ShapeKind::Pentagon, text.get_pentagon()),
        (ShapeKind::Hexagon, text.get_hexagon()),
        (ShapeKind::Heptagon, text.get_heptagon()),
        (ShapeKind::Octagon, text.get_octagon()),
        (ShapeKind::ThreePointStar, text.get_three_point_star()),
        (ShapeKind::FourPointStar, text.get_four_point_star()),
        (ShapeKind::FivePointStar, text.get_five_point_star()),
        (ShapeKind::SixPointStar, text.get_six_point_star()),
        (ShapeKind::Arrow, text.get_arrow()),
        (ShapeKind::NotchedArrow, text.get_notched_arrow()),
        (ShapeKind::PentagonArrow, text.get_pentagon_arrow()),
        (ShapeKind::ChevronArrow, text.get_chevron_arrow()),
    ]
    .into_iter()
    .enumerate()
    {
        choose(&ui, &label, usize::from(index > 0));
        assert_eq!(state.borrow().shape_kind(), kind);
        assert_eq!(
            field(&ui, &label).unwrap().accessible_value().as_deref(),
            Some(name.as_str())
        );
    }
    ui.hide().unwrap();
}

#[test]
fn shape_picker_tooltip_shows_both_shortcuts_and_corner_help_when_rounded() {
    use i_slint_backend_testing::mock_elapsed_time;
    use std::time::Duration;

    let (ui, state, _) = app();
    let label = ui.global::<ToolsText>().get_shape_kind();
    let text = ui.global::<Translations>();
    let hints = format!(
        "{} · A / {}",
        text.get_shape_label(),
        text.get_hint_cycle_shape_back()
    );
    let rounded = format!("{}\n{hints}", text.get_rounded_rectangle_tooltip());
    for (kind, expected) in [
        (ShapeKind::Rectangle, hints),
        (ShapeKind::RoundedRectangle, rounded),
    ] {
        if kind == ShapeKind::RoundedRectangle {
            key(&ui, "a".into());
            ui.window().take_snapshot().unwrap();
        }
        assert_eq!(state.borrow().shape_kind(), kind);
        let picker = field(&ui, &label).unwrap();
        let origin = picker.absolute_position();
        let size = picker.size();
        ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(origin.x + size.width / 2., origin.y + size.height / 2.),
        });
        mock_elapsed_time(Duration::ZERO);
        mock_elapsed_time(Duration::from_millis(1000));
        ui.window().take_snapshot().unwrap();
        assert!(
            ElementHandle::find_by_accessible_label(&ui, &expected)
                .next()
                .is_some(),
            "missing tooltip {expected}"
        );
        ui.window().dispatch_event(WindowEvent::PointerExited);
    }
    ui.hide().unwrap();
}

#[test]
fn shape_shortcut_refreshes_the_dropdown_and_corner_field() {
    let (ui, state, _) = app();
    let label = ui.global::<ToolsText>().get_shape_kind();
    let text = ui.global::<Translations>();
    assert_eq!(text.get_hint_cycle_shape(), "A");
    let back = if cfg!(target_os = "macos") {
        "⇧A"
    } else {
        "Shift+A"
    };
    assert_eq!(text.get_hint_cycle_shape_back(), back);
    for (kind, name) in [
        (ShapeKind::RoundedRectangle, text.get_rounded_rectangle()),
        (ShapeKind::Ellipse, text.get_ellipse()),
    ] {
        key(&ui, "a".into());
        ui.window().take_snapshot().unwrap();
        assert_eq!(state.borrow().shape_kind(), kind);
        assert_eq!(
            field(&ui, &label).unwrap().accessible_value().as_deref(),
            Some(name.as_str())
        );
        assert_eq!(
            field(&ui, &text.get_corner_size()).is_some(),
            kind == ShapeKind::RoundedRectangle
        );
    }
    ui.hide().unwrap();
}
