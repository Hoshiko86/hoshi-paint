use hoshi_core::{Color, Document, ShapeKind};
use hoshi_desktop::key_position::simulate_press;
use hoshi_desktop::{
    AppPanels, AppWindow, ClipboardCommand, EffectDialogState, ImageDialog, LayersText, ToolsText,
    Translations, refresh_workspace,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions, get_mocked_time,
    mock_elapsed_time,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
    winit_030::winit::keyboard::KeyCode,
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

fn app() -> AppPanels {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    // Only Slint's mock clock advances from this fixed origin.
    let origin = Instant::now();
    let app = hoshi_desktop::create_app_with_shortcut_clock(move || {
        origin + Duration::from_millis(get_mocked_time())
    })
    .unwrap();
    app.ui.window().set_size(LogicalSize::new(1120., 850.));
    app.ui.show().unwrap();
    app.ui.window().take_snapshot().unwrap();
    app
}

fn key(ui: &impl ComponentHandle, text: impl Into<SharedString>, pressed: bool) {
    let text = text.into();
    ui.window().dispatch_event(if pressed {
        WindowEvent::KeyPressed { text }
    } else {
        WindowEvent::KeyReleased { text }
    });
}

fn tap(ui: &impl ComponentHandle, text: impl Into<SharedString>) {
    let text = text.into();
    key(ui, text.clone(), true);
    key(ui, text, false);
}

fn canvas_point(ui: &AppWindow, x: f32, y: f32) -> LogicalPosition {
    LogicalPosition::new(ui.get_canvas_left() + x, ui.get_canvas_top() + y)
}

fn press(ui: &AppWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
}

fn release(ui: &AppWindow, position: LogicalPosition) {
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

fn draw_rectangle(app: &AppPanels) {
    let ui = &app.ui;
    let end = canvas_point(ui, 120., 90.);
    press(ui, canvas_point(ui, 40., 50.));
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: end });
    release(ui, end);
    assert!(app.controller.borrow().document().active_shape().is_some());
}

#[test]
fn tool_letters_select_from_canvas_and_floating_windows_but_respect_about() {
    let app = app();
    let ui = &app.ui;
    let position = canvas_point(ui, 40., 50.);
    press(ui, position);
    release(ui, position);

    // Keep mock time fixed through the forward and reverse repeats.
    for (letter, tool) in [
        ("m", "move-pixels"),
        ("m", "move-selection"),
        ("s", "rectangle-select"),
        ("s", "lasso-select"),
        ("s", "ellipse-select"),
        ("s", "magic-wand"),
        ("f", "paint-bucket"),
        ("g", "gradient"),
        ("g", "gradient"),
        ("b", "paintbrush"),
        ("e", "eraser"),
        ("p", "pencil"),
        ("k", "color-picker"),
        ("l", "clone-stamp"),
        ("o", "line-curve"),
        ("o", "shapes"),
    ] {
        tap(ui, letter);
        assert_eq!(ui.get_selected_tool(), tool);
    }
    layer_chord(ui, "O", &[Key::Shift]);
    assert_eq!(ui.get_selected_tool(), "line-curve");

    mock_elapsed_time(Duration::from_millis(1_001));
    tap(ui, "o");
    assert_eq!(ui.get_selected_tool(), "line-curve");

    app.history.show().unwrap();
    tap(app.history.as_ref(), "h");
    assert_eq!(ui.get_selected_tool(), "pan");
    for text in ["z", "r", "t"] {
        assert!(!ui.invoke_shortcut(text.into(), false, false, false, false));
    }

    ui.invoke_show_about();
    assert!(ui.get_modal_visible());
    app.history.show().unwrap();
    tap(app.history.as_ref(), "b");
    tap(ui, "e");
    assert!(!ui.invoke_shortcut("b".into(), false, false, false, false));
    assert_eq!(ui.get_selected_tool(), "pan");
    app.history.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn shortcuts_reach_the_application_from_an_in_window_floating_panel_button() {
    let app = app();
    let ui = &app.ui;
    draw_rectangle(&app);
    ui.invoke_action(2);
    assert_eq!(app.controller.borrow().document().undo_len(), 1);

    ui.set_in_window_panels(true);
    ui.invoke_show_layers();
    ui.window().take_snapshot().unwrap();
    // Keep Add focusable without changing the shape history under test.
    let clicks = Rc::new(Cell::new(0));
    let observed = clicks.clone();
    ui.on_layer_add(move || observed.set(observed.get() + 1));
    let label = ui.global::<LayersText>().get_layer_add();
    ElementHandle::find_by_accessible_label(ui, &label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    tap(ui, Key::Space);
    assert_eq!(clicks.get(), 2);

    let primary = app.controller.borrow().primary_color();
    let secondary = app.controller.borrow().secondary_color();
    assert_ne!(primary, secondary);
    tap(ui, "x");
    assert_eq!(app.controller.borrow().primary_color(), secondary);
    assert_eq!(app.controller.borrow().secondary_color(), primary);
    key(ui, Key::Control, true);
    tap(ui, "z");
    key(ui, Key::Control, false);
    assert_eq!(app.controller.borrow().document().undo_len(), 0);
    assert_eq!(app.controller.borrow().document().redo_len(), 1);
    ui.hide().unwrap();
}

#[test]
fn shape_shortcuts_require_shapes_and_an_open_document() {
    let app = app();
    let ui = &app.ui;
    let cycle = |reverse| ui.invoke_shortcut("a".into(), false, reverse, false, false);
    assert!(cycle(false));
    assert_eq!(
        app.controller.borrow().shape_kind(),
        ShapeKind::RoundedRectangle
    );
    assert!(cycle(true));
    assert_eq!(app.controller.borrow().shape_kind(), ShapeKind::Rectangle);

    tap(ui, "b");
    assert_eq!(ui.get_selected_tool(), "paintbrush");
    assert!(!cycle(false));
    assert_eq!(app.controller.borrow().shape_kind(), ShapeKind::Rectangle);

    ui.invoke_choose_tool("shapes".into());
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(ui, &app.controller);
    assert!(!cycle(true));
    assert_eq!(app.controller.borrow().shape_kind(), ShapeKind::Rectangle);
    ui.hide().unwrap();
}

#[test]
fn layer_name_keeps_text_input_and_escape_does_not_commit() {
    let app = app();
    let ui = &app.ui;
    draw_rectangle(&app);
    let position = LogicalPosition::new(
        ui.get_layer_input_left() + 50.,
        ui.get_layer_input_top() + 12.,
    );
    press(ui, position);
    release(ui, position);
    assert!(!ui.invoke_shortcut("a".into(), false, false, false, false));
    assert_eq!(app.controller.borrow().shape_kind(), ShapeKind::Rectangle);
    tap(ui, Key::Escape);
    assert!(app.controller.borrow().document().active_shape().is_some());
    assert_eq!(app.controller.borrow().document().undo_len(), 0);

    let primary = app.controller.borrow().primary_color();
    let secondary = app.controller.borrow().secondary_color();
    assert!(!ui.get_layer_edit_text().contains('x'));
    tap(ui, "x");
    assert!(ui.get_layer_edit_text().contains('x'));
    assert_ne!(ui.get_selected_tool(), "paintbrush");
    simulate_press(KeyCode::KeyB);
    tap(ui, "и");
    assert!(ui.get_layer_edit_text().contains('и'));
    assert_ne!(ui.get_selected_tool(), "paintbrush");
    assert!(!ui.get_layer_edit_text().contains('b'));
    tap(ui, "b");
    assert!(ui.get_layer_edit_text().contains('b'));
    assert_ne!(ui.get_selected_tool(), "paintbrush");
    assert_eq!(app.controller.borrow().primary_color(), primary);
    assert_eq!(app.controller.borrow().secondary_color(), secondary);

    ui.on_clipboard_command(|_| panic!("image shortcut while editing text"));
    for (key, shift) in [
        ("x", false),
        ("c", false),
        ("C", true),
        ("v", false),
        ("V", true),
    ] {
        assert!(!ui.invoke_shortcut(key.into(), true, shift, false, false));
    }
    assert!(!ui.invoke_shortcut("v".into(), true, false, true, false));
    let had_shape = ui.get_has_shape();
    layer_chord(ui, "a", &[Key::Control]);
    assert_eq!(ui.get_has_shape(), had_shape);
    tap(ui, "q");
    assert_eq!(ui.get_layer_edit_text().as_str(), "q");
    assert!(!ui.get_has_selection());
    let slot = ui.get_color_slot();
    tap(ui, "c");
    assert_eq!(ui.get_layer_edit_text().as_str(), "qc");
    assert_eq!(ui.get_color_slot(), slot);

    let action = Rc::new(Cell::new(None));
    let observed = action.clone();
    ui.on_file_action(move |value| observed.set(Some(value)));
    key(ui, Key::Control, true);
    tap(ui, "s");
    key(ui, Key::Control, false);
    assert_eq!(action.get(), Some(hoshi_desktop::FileAction::Save));
    ui.hide().unwrap();
}

#[test]
fn about_blocks_the_dispatcher_without_changing_the_document() {
    let app = app();
    draw_rectangle(&app);
    app.ui.invoke_action(2);
    app.ui.invoke_show_about();
    assert!(app.ui.get_modal_visible());
    let pixels = app.controller.borrow().composite();
    assert!(
        !app.ui
            .invoke_shortcut("z".into(), true, false, false, false)
    );
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    assert_eq!(app.controller.borrow().composite(), pixels);
    app.ui.hide().unwrap();
}

#[test]
fn immediate_adjustments_change_pixels_once_and_repeat_follows_the_active_tab() {
    let app = app();
    let ui = &app.ui;
    let red = Color::rgba(255, 0, 0, 255);
    let repeat = || ui.invoke_shortcut("f".into(), true, false, false, false);
    for (key, alt, name) in [
        ("g", false, "Black and White"),
        ("i", true, "Invert Alpha"),
        ("i", false, "Invert Colors"),
    ] {
        app.controller
            .borrow_mut()
            .new_image(2, 2, 96., red)
            .unwrap();
        refresh_workspace(ui, &app.controller);
        assert!(!ui.get_can_repeat_effect());
        assert_eq!(ui.get_repeat_effect_title(), "Repeat");
        assert!(!repeat());
        assert_eq!(app.controller.borrow().document().undo_len(), 0);
        assert!(ui.invoke_shortcut(key.into(), true, !alt, alt, false));
        assert!(!ui.global::<EffectDialogState>().get_open_dialog());
        assert!(ui.get_can_repeat_effect());
        assert_eq!(
            ui.get_repeat_effect_title().as_str(),
            format!("Repeat {name}")
        );
        let workspace = app.controller.borrow();
        assert_ne!(workspace.document().composite(false), vec![red; 4]);
        assert_eq!(workspace.document().undo_len(), 1);
    }
    assert_eq!(
        app.controller.borrow().document().composite(false),
        vec![Color::rgba(0, 255, 255, 255); 4]
    );
    assert!(repeat());
    assert_eq!(
        app.controller.borrow().document().composite(false),
        vec![red; 4]
    );
    assert_eq!(app.controller.borrow().document().undo_len(), 2);
    ui.invoke_cycle_document(true);
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Invert Alpha");
}

#[cfg(target_os = "linux")]
#[test]
fn adjustments_and_effects_menus_apply_and_repeat_an_edit() {
    let app = app();
    let ui = &app.ui;
    app.controller
        .borrow_mut()
        .new_image(2, 2, 96., Color::rgba(255, 0, 0, 255))
        .unwrap();
    refresh_workspace(ui, &app.controller);
    let menus = ui.global::<hoshi_desktop::MenusText>();
    let click = |label: &str| {
        ui.window().take_snapshot().unwrap();
        ElementHandle::find_by_accessible_label(ui, label)
            .next()
            .unwrap_or_else(|| panic!("missing menu item {label}"))
            .mock_single_click(PointerEventButton::Left);
    };
    click(&menus.get_menu_adjustments());
    click("Ctrl+Shift+I");
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    click(&menus.get_menu_effects());
    click("Repeat Invert Colors");
    assert_eq!(app.controller.borrow().document().undo_len(), 2);
    ui.hide().unwrap();
}

#[test]
fn parameterized_adjustment_chords_open_the_matching_dialog() {
    let app = app();
    let ui = &app.ui;
    let dialog = ui.global::<EffectDialogState>();
    for (key, shift, id) in [
        ("t", true, "adjust.brightness-contrast"),
        ("u", true, "adjust.hue-saturation"),
        ("l", false, "adjust.levels"),
        ("p", true, "adjust.posterize"),
        ("e", true, "adjust.sepia"),
    ] {
        assert!(ui.invoke_shortcut(key.into(), true, shift, false, false));
        assert!(dialog.get_open_dialog());
        assert_eq!(dialog.get_effect_id(), id);
        dialog.invoke_cancel();
        assert_eq!(app.controller.borrow().document().undo_len(), 0);
    }
}

#[test]
fn effect_chords_are_refused_with_a_modal_or_without_a_document() {
    let app = app();
    let ui = &app.ui;
    let refused = || {
        for key in ["g", "t", "i", "p", "e"] {
            assert!(!ui.invoke_shortcut(key.into(), true, true, false, false));
        }
        assert!(!ui.invoke_shortcut("i".into(), true, false, true, false));
        assert!(!ui.invoke_shortcut("f".into(), true, false, false, false));
    };
    assert!(ui.invoke_shortcut("i".into(), true, true, false, false));
    assert!(ui.get_can_repeat_effect());
    assert!(ui.invoke_shortcut("t".into(), true, true, false, false));
    refused();
    ui.global::<EffectDialogState>().invoke_cancel();
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(ui, &app.controller);
    assert!(!ui.get_has_document());
    refused();
}

#[test]
fn unmatched_chords_and_resize_without_a_document_are_rejected() {
    let app = app();
    let ui = &app.ui;
    let opens = Rc::new(Cell::new(0));
    let observed = opens.clone();
    ui.on_file_action(move |_| observed.set(observed.get() + 1));
    assert!(!ui.invoke_shortcut("O".into(), true, true, false, false));
    assert_eq!(opens.get(), 0);

    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(ui, &app.controller);
    assert!(!ui.get_has_document());
    for key in ["a", "d", "i", "h", "g", "c", "x"] {
        assert!(!ui.invoke_shortcut(key.into(), true, false, false, false));
    }
    assert!(!ui.invoke_shortcut("r".into(), true, false, false, false));
    assert!(!ui.invoke_shortcut("R".into(), true, true, false, false));
    assert_eq!(
        ui.global::<hoshi_desktop::ImageSettingsState>()
            .get_image_dialog_kind(),
        ImageDialog::Closed
    );
    ui.hide().unwrap();
}

#[test]
fn image_rotation_shortcuts_turn_pixels_once_per_press_in_every_window() {
    let app = app();
    let ui = &app.ui;
    let original = [1, 2, 3, 4, 5, 6];
    let color = |red| Color::rgba(red, 0, 0, 255);
    let document = Document::from_rgba(3, 2, 96., original.map(color).to_vec()).unwrap();
    app.controller.borrow_mut().replace_document(document);
    refresh_workspace(ui, &app.controller);

    let check = |size, pixels: [u8; 6], steps| {
        let state = app.controller.borrow();
        let doc = state.document();
        assert_eq!((doc.width(), doc.height()), size);
        assert_eq!(state.composite(), pixels.map(color));
        assert_eq!(doc.undo_len(), steps);
    };
    let clockwise = [4, 1, 5, 2, 6, 3];
    layer_chord(ui, "h", &[Key::Control]);
    check((2, 3), clockwise, 1);
    layer_chord(ui, "h", &[Key::Control]);
    check((3, 2), [6, 5, 4, 3, 2, 1], 2);
    ui.invoke_action(0);
    check((2, 3), clockwise, 1);
    ui.invoke_action(0);
    check((3, 2), original, 0);
    layer_chord(ui, "g", &[Key::Control]);
    check((2, 3), [3, 6, 2, 5, 1, 4], 1);
    ui.invoke_action(0);

    fn rotate_from(panel: &impl ComponentHandle, app: &AppPanels) {
        panel.show().unwrap();
        layer_chord(panel, "h", &[Key::Control]);
        assert_eq!(app.controller.borrow().document().width(), 2);
        layer_chord(panel, "g", &[Key::Control]);
        assert_eq!(app.controller.borrow().document().width(), 3);
        panel.hide().unwrap();
    }
    rotate_from(app.history.as_ref(), &app);
    rotate_from(app.colors.as_ref(), &app);
    rotate_from(app.layers.as_ref(), &app);
    rotate_from(app.tools.as_ref(), &app);
    check((3, 2), original, 8);
    ui.hide().unwrap();
}

// macOS shows the menu bar natively, so its items aren't in Slint's element
// tree there (the other menu-display tests run on Linux only for the same reason).
#[cfg(not(target_os = "macos"))]
#[test]
fn image_menu_shows_rotation_shortcuts() {
    let app = app();
    let ui = &app.ui;
    let image = ui.global::<hoshi_desktop::MenusText>().get_menu_image();
    ElementHandle::find_by_accessible_label(ui, &image)
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    for hint in ["Ctrl+H", "Ctrl+G"] {
        let item = ElementHandle::find_by_accessible_label(ui, hint)
            .next()
            .unwrap();
        assert!(item.size().width > 0.);
    }
    ui.hide().unwrap();
}

#[test]
fn escape_ends_a_space_pan_before_it_can_commit_the_active_shape() {
    let app = app();
    let ui = &app.ui;
    draw_rectangle(&app);
    let origin = canvas_point(ui, 200., 220.);
    key(ui, Key::Space, true);
    press(ui, origin);
    assert!(app.controller.borrow().is_dragging());
    tap(ui, Key::Escape);
    assert!(!app.controller.borrow().is_dragging());
    assert!(app.controller.borrow().document().active_shape().is_some());
    assert_eq!(app.controller.borrow().document().undo_len(), 0);
    release(ui, origin);
    key(ui, Key::Space, false);

    tap(ui, Key::Escape);
    assert!(app.controller.borrow().document().active_shape().is_none());
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    ui.hide().unwrap();
}

#[test]
fn floating_history_undoes_and_redoes_a_shape() {
    let app = app();
    draw_rectangle(&app);
    app.ui.invoke_action(2);
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    app.history.show().unwrap();

    key(app.history.as_ref(), Key::Control, true);
    tap(app.history.as_ref(), "z");
    assert_eq!(app.controller.borrow().document().undo_len(), 0);
    assert_eq!(app.controller.borrow().document().redo_len(), 1);
    tap(app.history.as_ref(), "y");
    key(app.history.as_ref(), Key::Control, false);
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    assert_eq!(app.controller.borrow().document().redo_len(), 0);
    app.history.hide().unwrap();
    app.ui.hide().unwrap();
}

#[test]
fn floating_colors_swaps_colors_and_keeps_hex_text_input() {
    let app = app();
    let colors = app.colors.as_ref();
    colors.set_expanded(true);
    colors.window().set_size(LogicalSize::new(640., 1200.));
    colors.show().unwrap();
    colors.window().take_snapshot().unwrap();
    let primary = app.controller.borrow().primary_color();
    let secondary = app.controller.borrow().secondary_color();
    assert_ne!(primary, secondary);

    tap(colors, "x");
    assert_eq!(app.controller.borrow().primary_color(), secondary);
    assert_eq!(app.controller.borrow().secondary_color(), primary);

    let label = colors.global::<Translations>().get_hex_color();
    ElementHandle::find_by_accessible_label(colors, &label)
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    let slot = colors.get_color_slot();
    assert!(!colors.get_hex_value().contains('c'));
    tap(colors, "c");
    assert!(colors.get_hex_value().contains('c'));
    assert_eq!(colors.get_color_slot(), slot);
    assert!(!colors.get_hex_value().contains('x'));
    tap(colors, "x");
    assert!(colors.get_hex_value().contains('x'));
    assert_eq!(app.controller.borrow().primary_color(), secondary);
    assert_eq!(app.controller.borrow().secondary_color(), primary);
    colors.hide().unwrap();
    app.ui.hide().unwrap();
}

fn assert_floating_tab_shortcuts(panel: &impl ComponentHandle, app: &AppPanels) {
    panel.show().unwrap();
    let before = app.controller.borrow().active_id();
    key(panel, Key::Control, true);
    tap(panel, Key::Tab);
    assert_ne!(app.controller.borrow().active_id(), before);
    key(panel, Key::Shift, true);
    tap(panel, "O");
    key(panel, Key::Shift, false);
    key(panel, Key::Control, false);
    panel.hide().unwrap();
}

#[test]
fn floating_tools_and_layers_cycle_tabs_and_reject_ctrl_shift_o() {
    let app = app();
    let first = app.controller.borrow().active_id();
    app.controller
        .borrow_mut()
        .new_image(8, 8, 96., hoshi_controller::Color::TRANSPARENT)
        .unwrap();
    refresh_workspace(&app.ui, &app.controller);
    let second = app.controller.borrow().active_id();
    let opens = Rc::new(Cell::new(0));
    let observed = opens.clone();
    app.ui
        .on_file_action(move |_| observed.set(observed.get() + 1));

    assert_floating_tab_shortcuts(app.tools.as_ref(), &app);
    assert_eq!(app.controller.borrow().active_id(), first);
    assert_eq!(opens.get(), 0);
    assert_floating_tab_shortcuts(app.layers.as_ref(), &app);
    assert_eq!(app.controller.borrow().active_id(), second);
    assert_eq!(opens.get(), 0);
    app.ui.hide().unwrap();
}

#[test]
fn about_blocks_shortcuts_from_floating_history() {
    let app = app();
    draw_rectangle(&app);
    app.ui.invoke_action(2);
    app.ui.invoke_show_about();
    assert!(app.ui.get_modal_visible());
    // About closes the panels, so show the host directly to test the dispatch guard.
    app.history.show().unwrap();
    assert_eq!(app.controller.borrow().document().undo_len(), 1);

    key(app.history.as_ref(), Key::Control, true);
    for key in ["a", "d", "i"] {
        tap(app.history.as_ref(), key);
        assert!(!app.ui.get_has_selection());
    }
    tap(app.history.as_ref(), "z");
    key(app.history.as_ref(), Key::Control, false);
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    assert_eq!(app.controller.borrow().document().redo_len(), 0);
    app.history.hide().unwrap();
    app.ui.hide().unwrap();
}

#[test]
fn save_menu_accelerator_consumes_the_key_and_runs_once() {
    let app = app();
    let ui = &app.ui;
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    ui.on_file_action(move |action| {
        assert_eq!(action, hoshi_desktop::FileAction::Save);
        observed.set(observed.get() + 1);
    });
    let scope_calls = Rc::new(Cell::new(0));
    let observed = scope_calls.clone();
    ui.on_shortcut(move |text, _, _, _, _| {
        if text.as_str() == "s" {
            observed.set(observed.get() + 1);
        }
        false
    });
    key(ui, Key::Control, true);
    tap(ui, "s");
    key(ui, Key::Control, false);
    assert_eq!(calls.get(), 1);
    assert_eq!(scope_calls.get(), 0);
    ui.hide().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn file_menu_displays_the_save_accelerator() {
    let app = app();
    let ui = &app.ui;
    let file = ui.global::<hoshi_desktop::MenusText>().get_menu_file();
    ElementHandle::find_by_accessible_label(ui, &file)
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    let hint = ElementHandle::find_by_accessible_label(ui, "Ctrl+S")
        .next()
        .unwrap();
    assert!(hint.size().width > 0. && hint.size().height > 0.);
    ui.hide().unwrap();
}

#[test]
fn color_shortcuts_appear_in_the_hovered_tooltips() {
    use i_slint_backend_testing::mock_elapsed_time;
    use std::time::Duration;

    let app = app();
    let colors = app.colors.as_ref();
    colors.set_expanded(true);
    colors.window().set_size(LogicalSize::new(640., 1200.));
    colors.show().unwrap();
    colors.window().take_snapshot().unwrap();
    let translations = colors.global::<Translations>();
    for (label, hint) in [
        (translations.get_primary_color(), "C"),
        (translations.get_secondary_color(), "C"),
        (translations.get_swap_colors_label(), "X"),
        (translations.get_reset_colors_label(), "D"),
    ] {
        let button = ElementHandle::find_by_accessible_label(colors, &label)
            .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
            .unwrap();
        let origin = button.absolute_position();
        let size = button.size();
        colors.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(origin.x + size.width / 2., origin.y + size.height / 2.),
        });
        mock_elapsed_time(Duration::ZERO);
        mock_elapsed_time(Duration::from_millis(1000));
        colors.window().take_snapshot().unwrap();
        let expected = if hint == "C" {
            format!(
                "{label} · {hint}\n{}",
                button.accessible_description().unwrap()
            )
        } else {
            format!("{label} · {hint}")
        };
        assert!(
            ElementHandle::find_by_accessible_label(colors, &expected)
                .next()
                .is_some(),
            "missing tooltip {expected}"
        );
    }
    colors.hide().unwrap();
    app.ui.hide().unwrap();
}

#[test]
fn function_keys_toggle_layers_tools_and_history() {
    let app = app();
    let ui = &app.ui;
    ui.invoke_close_layers();
    assert!(!ui.get_layers_visible());
    tap(ui, Key::F7);
    assert!(ui.get_layers_visible());
    tap(ui, Key::F7);
    assert!(!ui.get_layers_visible());

    assert!(ui.get_tools_visible());
    tap(ui, Key::F5);
    assert!(!ui.get_tools_visible());
    tap(ui, Key::F5);
    assert!(ui.get_tools_visible());

    ui.invoke_close_history();
    tap(ui, Key::F6);
    assert!(ui.get_history_visible());
    tap(ui, Key::F6);
    assert!(!ui.get_history_visible());
    ui.hide().unwrap();
}

#[test]
fn floating_panel_forwards_function_keys_and_about_blocks_them() {
    let app = app();
    let ui = &app.ui;
    ui.invoke_hide_colors();
    app.history.show().unwrap();
    tap(app.history.as_ref(), Key::F8);
    assert!(ui.get_colors_visible());

    ui.invoke_show_about();
    slint::platform::update_timers_and_animations();
    assert!(ui.get_modal_visible());
    app.history.show().unwrap();
    let visible = ui.get_colors_visible();
    tap(app.history.as_ref(), Key::F8);
    assert_eq!(ui.get_colors_visible(), visible);
    app.history.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn paintbrush_tooltip_displays_its_letter_in_both_tools_hosts() {
    let app = app();
    let ui = &app.ui;
    ui.set_in_window_panels(true);
    ui.window().take_snapshot().unwrap();
    let translations = ui.global::<Translations>();
    let label = ui.global::<ToolsText>().get_brush();
    assert_eq!(translations.get_hint_paintbrush(), "B");
    assert_paintbrush_hint(ui, &label, "in-window");

    ui.set_in_window_panels(false);
    ui.invoke_show_tools();
    let floating = app.tools.as_ref();
    floating.window().set_size(LogicalSize::new(220., 380.));
    floating.window().take_snapshot().unwrap();
    assert_eq!(floating.global::<Translations>().get_hint_paintbrush(), "B");
    assert_paintbrush_hint(floating, &label, "floating");
    floating.hide().unwrap();
    ui.hide().unwrap();
}

fn assert_paintbrush_hint(ui: &impl ComponentHandle, label: &str, host: &str) {
    let button = ElementHandle::find_by_accessible_label(ui, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    let origin = button.absolute_position();
    let size = button.size();
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(origin.x + size.width / 2., origin.y + size.height / 2.),
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
    ui.window().take_snapshot().unwrap();
    assert!(
        ElementHandle::find_by_accessible_label(ui, &format!("{label} · B"))
            .next()
            .is_some(),
        "missing {host} brush tooltip at {origin:?} with size {size:?}",
    );
}

#[test]
fn layers_rail_tooltip_displays_f7() {
    let app = app();
    let ui = &app.ui;
    let label = ui.global::<Translations>().get_layers();
    let button = ElementHandle::find_by_accessible_label(ui, &label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    let origin = button.absolute_position();
    let size = button.size();
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(origin.x + size.width / 2., origin.y + size.height / 2.),
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
    ui.window().take_snapshot().unwrap();
    assert!(
        ElementHandle::find_by_accessible_label(ui, &format!("{label} · F7"))
            .next()
            .is_some()
    );
    ui.hide().unwrap();
}

#[test]
fn zoom_accelerators_match_the_view_actions_once_per_press() {
    let app = app();
    let ui = &app.ui;
    let center = (ui.get_canvas_width() / 2., ui.get_canvas_height() / 2.);

    key(ui, Key::Control, true);
    for (text, shift, expected) in [
        ("=", false, 1.5),
        ("+", false, 1.5),
        ("+", true, 1.5),
        ("-", false, 0.67),
    ] {
        ui.invoke_action(4);
        if shift {
            key(ui, Key::Shift, true);
        }
        tap(ui, text);
        if shift {
            key(ui, Key::Shift, false);
        }
        assert_eq!(ui.get_zoom(), expected, "{text} with Shift={shift}");
    }

    ui.invoke_fit_canvas();
    let fitted = ui.get_zoom();
    assert!(fitted <= 1.);
    ui.invoke_zoom_step(center.0, center.1, true);
    tap(ui, "b");
    assert_eq!(ui.get_zoom(), fitted);
    ui.invoke_zoom_step(center.0, center.1, true);
    tap(ui, "0");
    assert_eq!(ui.get_zoom(), 1.);
    key(ui, Key::Control, false);

    app.history.show().unwrap();
    key(app.history.as_ref(), Key::Control, true);
    tap(app.history.as_ref(), "b");
    key(app.history.as_ref(), Key::Control, false);
    assert_eq!(ui.get_zoom(), fitted);
    app.history.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn zoom_to_selection_centers_the_rectangle_from_view_canvas_and_history() {
    use hoshi_core::{SelectionArea, SelectionMode};

    let app = app();
    let ui = &app.ui;
    app.controller
        .borrow_mut()
        .active_mut()
        .unwrap()
        .select(
            SelectionArea::Rectangle {
                x: 40.,
                y: 30.,
                width: 80.,
                height: 40.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
    refresh_workspace(ui, &app.controller);
    ui.invoke_fit_canvas();
    let fitted = app.controller.borrow().viewport();
    let check_selection = || {
        assert!(ui.get_zoom() > 1.);
        let view = app.controller.borrow().viewport();
        let (x, y) = view.to_document(
            f64::from(ui.get_canvas_width()) / 2.,
            f64::from(ui.get_canvas_height()) / 2.,
        );
        assert!((x - 80.).abs() < 1e-8 && (y - 50.).abs() < 1e-8);
        layer_chord(ui, "b", &[Key::Control]);
        assert_eq!(app.controller.borrow().viewport(), fitted);
    };

    ui.invoke_focus_canvas();
    #[cfg(target_os = "linux")]
    {
        let text = ui.global::<hoshi_desktop::MenusText>();
        for label in [text.get_menu_view(), text.get_menu_zoom_selection()] {
            ElementHandle::find_by_accessible_label(ui, &label)
                .next()
                .unwrap()
                .mock_single_click(PointerEventButton::Left);
            ui.window().take_snapshot().unwrap();
        }
        check_selection();
    }
    layer_chord(ui, "B", &[Key::Control, Key::Shift]);
    check_selection();
    app.history.show().unwrap();
    layer_chord(app.history.as_ref(), "B", &[Key::Control, Key::Shift]);
    check_selection();
    app.history.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn zoom_shortcuts_are_disabled_in_about_and_without_a_document() {
    let app = app();
    let ui = &app.ui;
    let assert_blocked = || {
        let zoom = ui.get_zoom();
        key(ui, Key::Control, true);
        for text in ["=", "+", "-", "b", "0"] {
            tap(ui, text);
            assert!(!ui.invoke_shortcut(text.into(), true, false, false, false));
            assert_eq!(ui.get_zoom(), zoom);
        }
        key(ui, Key::Shift, true);
        tap(ui, "B");
        assert!(!ui.invoke_shortcut("B".into(), true, true, false, false));
        assert_eq!(ui.get_zoom(), zoom);
        key(ui, Key::Shift, false);
        key(ui, Key::Control, false);
    };
    ui.invoke_show_about();
    assert!(ui.get_modal_visible());
    assert_blocked();
    tap(ui, Key::Escape);
    assert!(!ui.get_modal_visible());
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(ui, &app.controller);
    assert!(!ui.get_has_document());
    assert_blocked();
    ui.hide().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn edit_menu_undo_cancels_an_uncommitted_shape() {
    let app = app();
    let ui = &app.ui;
    draw_rectangle(&app);
    assert!(ui.get_has_shape());
    let translations = ui.global::<hoshi_desktop::MenusText>();
    ElementHandle::find_by_accessible_label(ui, &translations.get_menu_edit())
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    ElementHandle::find_by_accessible_label(ui, "Ctrl+Z")
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert!(!ui.get_has_shape());
    ui.hide().unwrap();
}

#[test]
fn zoom_in_tooltip_displays_its_shortcut() {
    let app = app();
    let ui = &app.ui;
    let translations = ui.global::<Translations>();
    let label = translations.get_zoom_in();
    let hint = translations.get_hint_zoom_in();
    assert_eq!(
        hint,
        if cfg!(target_os = "macos") {
            "⌘+"
        } else {
            "Ctrl++"
        }
    );
    let button = ElementHandle::find_by_accessible_label(ui, &label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    let origin = button.absolute_position();
    let size = button.size();
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(origin.x + size.width / 2., origin.y + size.height / 2.),
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
    ui.window().take_snapshot().unwrap();
    assert!(
        ElementHandle::find_by_accessible_label(ui, &format!("{label} · {hint}"))
            .next()
            .is_some()
    );
    ui.hide().unwrap();
}

fn layer_chord(ui: &impl ComponentHandle, text: impl Into<SharedString>, modifiers: &[Key]) {
    for &modifier in modifiers {
        key(ui, modifier, true);
    }
    tap(ui, text);
    for &modifier in modifiers.iter().rev() {
        key(ui, modifier, false);
    }
}

#[test]
fn layer_shortcuts_use_the_same_commands_from_main_and_floating_windows() {
    let app = app();
    let ui = &app.ui;
    let count = || app.controller.borrow().document().layers().len();
    let selected = || app.controller.borrow().document().selected_layer();
    let ctrl_shift = [Key::Control, Key::Shift];

    layer_chord(ui, Key::Delete, &ctrl_shift);
    assert!(!ui.invoke_shortcut(Key::Delete.into(), true, true, false, false));
    assert_eq!(count(), 1);

    layer_chord(ui, "n", &ctrl_shift);
    assert_eq!((count(), selected()), (2, 1));
    ui.invoke_show_history();
    layer_chord(app.history.as_ref(), "d", &ctrl_shift);
    assert_eq!((count(), selected()), (3, 2));

    let visible = || app.controller.borrow().document().layers()[selected()].visible();
    layer_chord(ui, ",", &[Key::Control]);
    assert!(!visible());
    layer_chord(ui, ",", &[Key::Control]);
    assert!(visible());

    layer_chord(ui, Key::PageUp, &[Key::Alt]);
    assert_eq!(selected(), 2);
    for expected in [1, 0, 0] {
        layer_chord(ui, Key::PageDown, &[Key::Alt]);
        assert_eq!(selected(), expected);
    }
    layer_chord(ui, Key::PageUp, &[Key::Alt]);
    assert_eq!(selected(), 1);
    let moved = app.controller.borrow().document().layers()[1]
        .name()
        .to_owned();
    layer_chord(ui, Key::PageUp, &[Key::Alt, Key::Shift]);
    assert_eq!(selected(), 2);
    assert_eq!(app.controller.borrow().document().layers()[2].name(), moved);
    layer_chord(ui, Key::PageDown, &[Key::Alt, Key::Shift]);
    assert_eq!(selected(), 1);
    assert_eq!(app.controller.borrow().document().layers()[1].name(), moved);

    tap(ui, Key::F4);
    assert!(
        ui.global::<hoshi_desktop::LayerPropertiesState>()
            .get_layer_properties_open()
    );
    assert!(!ui.invoke_shortcut("n".into(), true, true, false, false));
    assert_eq!(count(), 3);
    tap(ui, Key::Escape);
    assert!(
        !ui.global::<hoshi_desktop::LayerPropertiesState>()
            .get_layer_properties_open()
    );
    layer_chord(ui, Key::Delete, &ctrl_shift);
    assert_eq!(count(), 2);

    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(ui, &app.controller);
    assert!(!ui.invoke_shortcut("n".into(), true, true, false, false));
    assert!(!ui.invoke_shortcut(Key::F4.into(), false, false, false, false));
    ui.hide().unwrap();
}

#[test]
fn floating_layers_tooltip_shows_add_shortcut_and_rename_keeps_editing_keys() {
    let app = app();
    let ui = &app.ui;
    ui.invoke_layer_add();
    let panel = app.layers.as_ref();
    panel.window().set_size(LogicalSize::new(360., 520.));
    ui.invoke_show_layers();
    panel.window().take_snapshot().unwrap();
    let labels = panel.global::<LayersText>();
    let add = labels.get_layer_add();
    let hint = panel.global::<Translations>().get_hint_layer_add();
    assert_eq!(
        hint,
        if cfg!(target_os = "macos") {
            "⇧⌘N"
        } else {
            "Ctrl+Shift+N"
        }
    );
    let button = ElementHandle::find_by_accessible_label(panel, &add)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    let origin = button.absolute_position();
    let size = button.size();
    panel.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(origin.x + size.width / 2., origin.y + size.height / 2.),
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
    panel.window().take_snapshot().unwrap();
    assert!(
        ElementHandle::find_by_accessible_label(panel, &format!("{add} · {hint}"))
            .next()
            .is_some()
    );

    layer_chord(ui, "a", &[Key::Control]);
    assert!(ui.get_has_selection());
    ElementHandle::find_by_accessible_label(panel, &labels.get_layer_name())
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.on_clipboard_command(|_| panic!("image shortcut while renaming a layer"));
    for (key, shift) in [
        ("x", false),
        ("c", false),
        ("C", true),
        ("v", false),
        ("V", true),
    ] {
        assert!(!panel.invoke_shortcut(key.into(), true, shift, false, false));
    }
    assert!(!panel.invoke_shortcut("v".into(), true, false, true, false));
    let before = app.controller.borrow().document().layers()[1]
        .name()
        .to_owned();
    if cfg!(target_os = "macos") {
        layer_chord(panel, Key::LeftArrow, &[Key::Control]);
    } else {
        tap(panel, Key::Home);
    }
    tap(panel, Key::Delete);
    assert!(ui.get_has_selection());
    assert_eq!(
        app.controller.borrow().document().layers()[1].name(),
        &before[1..]
    );
    tap(panel, Key::PageUp);
    tap(panel, Key::PageDown);
    let state = app.controller.borrow();
    assert_eq!(state.document().layers().len(), 2);
    assert_eq!(state.document().selected_layer(), 1);
}

#[cfg(target_os = "linux")]
#[test]
fn layers_menu_activates_the_existing_add_command() {
    let app = app();
    let ui = &app.ui;
    let translations = ui.global::<Translations>();
    ElementHandle::find_by_accessible_label(
        ui,
        &ui.global::<hoshi_desktop::MenusText>().get_menu_layers(),
    )
    .next()
    .unwrap()
    .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    ElementHandle::find_by_accessible_label(ui, &translations.get_hint_layer_add())
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(app.controller.borrow().document().layers().len(), 2);
    ui.hide().unwrap();
}

#[test]
fn reset_layers_from_history_reopens_only_layers_and_about_blocks_resets() {
    let app = app();
    let ui = &app.ui;
    ui.set_in_window_panels(true);
    ui.window().take_snapshot().unwrap();
    let default = ui.get_layers_float();
    let mut moved = default.clone();
    moved.x -= 100.;
    moved.width += 25.;
    ui.set_layers_float(moved.clone());
    ui.invoke_close_layers();
    let mut colors = ui.get_colors_float();
    colors.x += 40.;
    ui.set_colors_float(colors.clone());
    ui.invoke_close_tools();
    let history = ui.get_history_float();

    app.history.show().unwrap();
    layer_chord(app.history.as_ref(), Key::F7, &[Key::Control, Key::Shift]);
    assert!(ui.get_layers_visible());
    assert_eq!(ui.get_layers_float(), default);
    assert_eq!(ui.get_history_float(), history);
    assert_eq!(ui.get_colors_float(), colors);
    assert!(!ui.get_tools_visible());

    ui.invoke_show_about();
    assert!(ui.get_modal_visible());
    ui.set_layers_float(moved.clone());
    app.history.show().unwrap();
    layer_chord(app.history.as_ref(), Key::F7, &[Key::Control, Key::Shift]);
    ui.invoke_reset_layout();
    assert_eq!(ui.get_layers_float(), moved);
    assert_eq!(ui.get_colors_float(), colors);
    assert!(!ui.get_tools_visible());
    app.history.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn layer_extremes_and_merge_respect_bounds_history_and_about() {
    use slint::Model;

    let app = app();
    let ui = &app.ui;
    ui.invoke_layer_add();
    ui.invoke_layer_add();
    let panel = app.history.as_ref();
    // Synthetic WindowEvents lack winit's unmodified key text, so Slint on
    // Windows interprets Ctrl+Alt+Page keys as AltGr. Supply the modifiers
    // at the floating window's shortcut callback.
    let select = |key: Key| panel.invoke_shortcut(key.into(), true, false, true, false);
    let reorder = |key: Key| panel.invoke_shortcut(key.into(), true, true, true, false);
    let state = || {
        let workspace = app.controller.borrow();
        let doc = workspace.document();
        (doc.selected_layer(), doc.layers().len(), doc.undo_len())
    };

    assert!(select(Key::PageDown));
    assert_eq!(state(), (0, 3, 2));
    assert!(!ui.get_layers_can_merge());
    layer_chord(ui, "m", &[Key::Control]);
    assert!(!ui.invoke_shortcut(Key::PageDown.into(), true, true, true, false));
    assert_eq!(state(), (0, 3, 2));
    assert!(select(Key::PageUp));
    assert!(!ui.invoke_shortcut(Key::PageUp.into(), true, true, true, false));
    assert_eq!(state(), (2, 3, 2));

    let name = ui.get_layers_rows().row_data(0).unwrap().name;
    assert!(reorder(Key::PageDown));
    assert_eq!(state(), (0, 3, 3));
    assert_eq!(ui.get_layers_rows().row_data(2).unwrap().name, name);
    assert!(reorder(Key::PageUp));
    assert_eq!(state(), (2, 3, 4));
    assert_eq!(ui.get_layers_rows().row_data(0).unwrap().name, name);
    layer_chord(panel, "m", &[Key::Control]);
    assert_eq!(state(), (1, 2, 5));
    let position = app.controller.borrow().history_position();
    assert_eq!(
        ui.get_history_rows().row_data(position).unwrap().label,
        "Merge Layer Down"
    );

    ui.invoke_show_about();
    layer_chord(panel, "m", &[Key::Control]);
    assert!(!select(Key::PageDown));
    assert_eq!(state(), (1, 2, 5));
    assert!(!reorder(Key::PageDown));
    assert_eq!(state(), (1, 2, 5));
}

#[test]
fn selection_clipboard_shortcuts_route_from_main_and_floating_windows() {
    let app = app();
    let ui = &app.ui;
    let received = Rc::new(Cell::new(None));
    let observed = received.clone();
    ui.on_clipboard_command(move |command| observed.set(Some(command)));
    assert!(!ui.invoke_shortcut("C".into(), true, true, true, false));
    assert_eq!(received.take(), None);
    assert!(ui.invoke_shortcut("a".into(), true, false, false, false));
    assert!(ui.invoke_shortcut("C".into(), true, true, true, false));
    assert_eq!(received.take(), Some(ClipboardCommand::CopySelection));
    assert!(
        app.history
            .invoke_shortcut("V".into(), true, true, true, false)
    );
    assert_eq!(
        received.take(),
        Some(ClipboardCommand::PasteSelectionReplace)
    );
}

#[test]
fn floating_selection_keys_update_history_and_outline_one_step_at_a_time() {
    use slint::Model;

    let app = app();
    let ui = &app.ui;
    ui.invoke_show_history();
    let panel = app.history.as_ref();
    assert!(!ui.invoke_shortcut("d".into(), true, false, false, false));
    for (step, key, label, selected) in [
        (1, "a", "Select All", true),
        (2, "d", "Deselect", false),
        (3, "i", "Invert Selection", true),
    ] {
        layer_chord(panel, key, &[Key::Control]);
        assert_eq!(ui.get_history_position(), step);
        let row = ui.get_history_rows().row_data(step as usize).unwrap();
        assert_eq!(row.label.as_str(), label);
        assert_eq!(ui.get_has_selection(), selected);
        let state = app.controller.borrow();
        let active = state.active().unwrap();
        let doc = active.document();
        assert_eq!(
            active.selection_bounds(),
            selected.then_some((0, 0, doc.width(), doc.height()))
        );
        let image = ui.get_selection_image();
        if selected {
            let pixels = image.to_rgba8().unwrap();
            assert!(pixels.as_slice().iter().any(|pixel| pixel.a != 0));
        } else {
            assert_eq!(image.size().width, 0);
        }
    }
    for selected in [false, true, false] {
        ui.invoke_action(0);
        assert_eq!(ui.get_has_selection(), selected);
    }
    assert_eq!(ui.get_history_position(), 0);
    ui.hide().unwrap();
}

#[test]
fn select_all_commits_a_live_shape_before_selecting() {
    let app = app();
    let ui = &app.ui;
    draw_rectangle(&app);
    layer_chord(ui, "a", &[Key::Control]);
    assert!(!ui.get_has_shape());
    assert!(ui.get_has_selection());
    assert_eq!(app.controller.borrow().document().undo_len(), 2);
    ui.invoke_action(0);
    assert!(!ui.get_has_selection());
    assert_eq!(app.controller.borrow().document().undo_len(), 1);
    ui.hide().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn edit_menu_shows_selection_shortcuts_and_activates_select_all() {
    let app = app();
    let ui = &app.ui;
    let edit = ui.global::<hoshi_desktop::MenusText>().get_menu_edit();
    ElementHandle::find_by_accessible_label(ui, &edit)
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
    for hint in [
        "Ctrl+X",
        "Ctrl+C",
        "Ctrl+Shift+C",
        "Ctrl+Shift+V",
        "Ctrl+A",
        "Ctrl+D",
        "Ctrl+I",
    ] {
        let item = ElementHandle::find_by_accessible_label(ui, hint)
            .next()
            .unwrap();
        assert!(item.size().width > 0.);
    }
    ElementHandle::find_by_accessible_label(ui, "Ctrl+A")
        .next()
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert!(ui.get_has_selection());
    layer_chord(ui, "d", &[Key::Control]);
    assert!(!ui.get_has_selection());

    // A disabled menu accelerator must not invoke the selection callback.
    let called = Rc::new(Cell::new(false));
    let observed = called.clone();
    ui.on_selection_command(move |_| observed.set(true));
    layer_chord(ui, "d", &[Key::Control]);
    tap(ui, Key::Delete);
    tap(ui, Key::Backspace);
    layer_chord(ui, "X", &[Key::Control, Key::Shift]);
    assert!(!called.get());
    ui.hide().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn edit_and_image_menus_apply_selection_commands() {
    let app = app();
    let ui = &app.ui;
    let translations = ui.global::<hoshi_desktop::MenusText>();
    let click = |label: &str| {
        ElementHandle::find_by_accessible_label(ui, label)
            .next()
            .unwrap_or_else(|| panic!("missing menu item {label}"))
            .mock_single_click(PointerEventButton::Left);
    };
    let activate = |menu: &str, hint: &str| {
        ui.invoke_focus_canvas();
        click(menu);
        ui.window().take_snapshot().unwrap();
        click(hint);
    };
    layer_chord(ui, "a", &[Key::Control]);
    activate(&translations.get_menu_edit(), "Backspace");
    assert!(ui.get_has_selection());
    assert_eq!(ui.get_history_position(), 2);
    activate(&translations.get_menu_edit(), "Delete");
    assert!(!ui.get_has_selection());
    assert_eq!(ui.get_history_position(), 3);
    ui.invoke_action(0);
    activate(&translations.get_menu_image(), "Ctrl+Shift+X");
    assert!(!ui.get_has_selection());
    assert_eq!(ui.get_history_position(), 3);
    ui.hide().unwrap();
}

#[test]
fn selection_keys_fill_erase_and_crop_the_rectangle_once_each() {
    use hoshi_core::{SelectionArea, SelectionMode};

    let app = app();
    let ui = &app.ui;
    let primary = Color::rgba(28, 63, 104, 255);
    {
        let mut workspace = app.controller.borrow_mut();
        let active = workspace.active_mut().unwrap();
        active.set_primary_color(primary).unwrap();
        active
            .select(
                SelectionArea::Rectangle {
                    x: 3.,
                    y: 4.,
                    width: 8.,
                    height: 5.,
                },
                SelectionMode::Replace,
            )
            .unwrap();
    }
    refresh_workspace(ui, &app.controller);
    ui.invoke_focus_canvas();
    let pixel = |x, y| {
        app.controller.borrow().document().layers()[0]
            .pixels()
            .get(x, y)
    };
    let outside = pixel(2, 4);
    assert_eq!(ui.get_history_position(), 1);
    tap(ui, Key::Backspace);
    assert_eq!(ui.get_history_position(), 2);
    assert_eq!(pixel(3, 4), primary);
    assert_eq!(pixel(10, 8), primary);
    assert_eq!(pixel(2, 4), outside);
    assert!(ui.get_has_selection());

    tap(ui, Key::Delete);
    assert_eq!(ui.get_history_position(), 3);
    assert_eq!(pixel(3, 4), Color::TRANSPARENT);
    assert_eq!(pixel(10, 8), Color::TRANSPARENT);
    assert_eq!(pixel(2, 4), outside);
    assert!(!ui.get_has_selection());

    ui.invoke_action(0);
    assert!(ui.get_has_selection());
    layer_chord(ui, "X", &[Key::Control, Key::Shift]);
    assert_eq!(ui.get_history_position(), 3);
    assert!(!ui.get_has_selection());
    let state = app.controller.borrow();
    let doc = state.document();
    assert_eq!((doc.width(), doc.height()), (8, 5));
    assert_eq!(doc.layers()[0].pixels().get(0, 0), primary);
}

#[test]
fn selection_keys_require_a_selection_and_plain_edit_keys_stay_on_canvas() {
    let app = app();
    let ui = &app.ui;
    ui.invoke_focus_canvas();
    tap(ui, Key::Delete);
    tap(ui, Key::Backspace);
    layer_chord(ui, "X", &[Key::Control, Key::Shift]);
    assert_eq!(ui.get_history_position(), 0);
    layer_chord(ui, "a", &[Key::Control]);
    app.history.show().unwrap();
    for key in [Key::Delete, Key::Backspace] {
        assert!(
            !app.history
                .invoke_shortcut(key.into(), false, false, false, false)
        );
    }
    assert_eq!(ui.get_history_position(), 1);
    assert!(ui.get_has_selection());
    app.history.hide().unwrap();
}

#[test]
fn enter_commits_then_deselects_and_escape_keeps_the_selection() {
    let app = app();
    let ui = &app.ui;
    let undo_len = || app.controller.borrow().document().undo_len();

    // Without a selection, Enter only commits the live shape.
    draw_rectangle(&app);
    tap(ui, Key::Return);
    assert!(!ui.get_has_shape());
    assert_eq!(undo_len(), 1);
    tap(ui, Key::Return);
    assert_eq!(undo_len(), 1);

    // Esc commits and keeps the selection.
    layer_chord(ui, "a", &[Key::Control]);
    assert!(ui.get_has_selection());
    // Each redraw uses swapped colors, so every commit changes pixels.
    tap(ui, "x");
    draw_rectangle(&app);
    tap(ui, Key::Escape);
    assert!(!ui.get_has_shape());
    assert!(ui.get_has_selection());
    assert_eq!(undo_len(), 3);

    // Enter commits the live shape, then deselects as its own history step.
    tap(ui, "x");
    draw_rectangle(&app);
    tap(ui, Key::Return);
    assert!(!ui.get_has_shape());
    assert!(!ui.get_has_selection());
    assert_eq!(undo_len(), 5);
    ui.invoke_action(0);
    assert!(ui.get_has_selection());
    assert_eq!(undo_len(), 4);

    // Floating windows forward Enter to the same command; About blocks it.
    ui.invoke_show_about();
    assert!(!ui.invoke_shortcut("\n".into(), false, false, false, false));
    assert!(ui.get_has_selection());
    tap(ui, Key::Escape);
    assert!(!ui.get_modal_visible());
    assert!(ui.get_has_selection());
    ui.invoke_show_history();
    tap(app.history.as_ref(), Key::Return);
    assert!(!ui.get_has_selection());
    assert_eq!(undo_len(), 5);
    ui.hide().unwrap();
}

#[test]
fn physical_letters_reach_the_dispatcher_from_main_and_floating_windows() {
    let app = app();
    let ui = &app.ui;
    tap(ui, "e");
    assert_eq!(ui.get_selected_tool(), "eraser");
    simulate_press(KeyCode::KeyB);
    tap(ui, "и");
    assert_eq!(ui.get_selected_tool(), "paintbrush");

    app.history.show().unwrap();
    simulate_press(KeyCode::KeyE);
    tap(app.history.as_ref(), "у");
    assert_eq!(ui.get_selected_tool(), "eraser");
    app.history.hide().unwrap();
    ui.hide().unwrap();
}

#[test]
fn physical_shortcuts_save_once_and_reset_zoom_but_preserve_altgr() {
    let app = app();
    let ui = &app.ui;
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    ui.on_file_action(move |action| {
        assert_eq!(action, hoshi_desktop::FileAction::Save);
        observed.set(observed.get() + 1);
    });

    key(ui, Key::Control, true);
    simulate_press(KeyCode::KeyS);
    tap(ui, "ы");
    assert_eq!(calls.get(), 1);
    key(ui, Key::Alt, true);
    simulate_press(KeyCode::KeyS);
    tap(ui, "ś");
    key(ui, Key::Alt, false);
    assert_eq!(calls.get(), 1);

    ui.invoke_zoom_step(0., 0., true);
    assert_ne!(ui.get_zoom(), 1.);
    simulate_press(KeyCode::Digit0);
    tap(ui, "à");
    assert_eq!(ui.get_zoom(), 1.);
    key(ui, Key::Control, false);
    ui.hide().unwrap();
}

#[test]
fn cyrillic_meta_s_dispatches_save_once() {
    let app = app();
    let ui = &app.ui;
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    ui.on_file_action(move |action| {
        assert_eq!(action, hoshi_desktop::FileAction::Save);
        observed.set(observed.get() + 1);
    });
    key(ui, Key::Meta, true);
    simulate_press(KeyCode::KeyS);
    tap(ui, "ы");
    key(ui, Key::Meta, false);
    assert_eq!(calls.get(), 1);
    ui.hide().unwrap();
}

#[test]
fn canvas_page_steps_and_corner_shortcuts_use_the_visible_view() {
    let app = app();
    let ui = &app.ui;
    ui.invoke_focus_canvas();
    ui.invoke_zoom_step(0., 0., true);
    let w = f64::from(ui.get_canvas_width());
    let h = f64::from(ui.get_canvas_height());
    let view = || app.controller.borrow().viewport();
    let zoom = view().zoom;
    let width = f64::from(app.controller.borrow().document().width()) * zoom;
    let height = f64::from(app.controller.borrow().document().height()) * zoom;
    let check = |x: f64, y: f64| {
        let v = view();
        assert_eq!(v.zoom, zoom);
        assert!((v.offset_x - x).abs() < 1e-8, "{v:?}, expected x {x}");
        assert!((v.offset_y - y).abs() < 1e-8, "{v:?}, expected y {y}");
    };

    layer_chord(ui, Key::Home, &[Key::Control]);
    check(w / 2., h / 2.);
    tap(ui, Key::PageUp);
    check(w / 2., 1.4 * h);
    tap(ui, Key::PageDown);
    check(w / 2., h / 2.);
    layer_chord(ui, Key::PageUp, &[Key::Shift]);
    check(1.4 * w, h / 2.);
    layer_chord(ui, Key::PageDown, &[Key::Shift]);
    check(w / 2., h / 2.);
    tap(ui, Key::Home);
    check(1.4 * w, h / 2.);
    tap(ui, Key::Home);
    check(0., 0.);
    tap(ui, Key::End);
    check(-0.9 * w, 0.);
    tap(ui, Key::End);
    check(w - width, h - height);
    layer_chord(ui, Key::Home, &[Key::Shift]);
    check(0., 0.);
    layer_chord(ui, Key::End, &[Key::Shift]);
    check(w - width, h - height);
    layer_chord(ui, Key::End, &[Key::Control]);
    check(w / 2. - width, h / 2. - height);
    ui.hide().unwrap();
}

#[test]
fn control_page_keys_cycle_like_tab_and_modal_dialogs_block_navigation() {
    let app = app();
    let ui = &app.ui;
    let active = || app.controller.borrow().active_id();
    let first = active();
    for size in [8, 16] {
        app.controller
            .borrow_mut()
            .new_image(size, size, 96., hoshi_controller::Color::TRANSPARENT)
            .unwrap();
    }
    refresh_workspace(ui, &app.controller);
    ui.invoke_focus_canvas();
    let last = active();
    layer_chord(ui, Key::PageDown, &[Key::Control]);
    assert_eq!(active(), first);
    layer_chord(ui, Key::PageUp, &[Key::Control]);
    assert_eq!(active(), last);
    layer_chord(ui, Key::Tab, &[Key::Control]);
    assert_eq!(active(), first);
    layer_chord(ui, Key::Tab, &[Key::Control, Key::Shift]);
    assert_eq!(active(), last);

    ui.invoke_show_about();
    let before = app.controller.borrow().viewport();
    for key in [Key::PageUp, Key::PageDown, Key::Home, Key::End] {
        for (ctrl, shift) in [(false, false), (true, false), (false, true)] {
            assert!(!ui.invoke_shortcut(key.into(), ctrl, shift, false, false));
            assert_eq!(active(), last);
            assert_eq!(app.controller.borrow().viewport(), before);
        }
    }
    ui.hide().unwrap();
}
