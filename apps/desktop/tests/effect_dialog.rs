use hoshi_core::Color;
use hoshi_desktop::{
    AppWindow, EffectDialogState, EffectParamKind, ErrorsText, SharedController, create_app,
    refresh_workspace,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::{
    ComponentHandle, Model,
    platform::{Key, WindowEvent},
};

const RED: Color = Color::rgba(255, 0, 0, 255);

fn app() -> (AppWindow, SharedController) {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    state.borrow_mut().new_image(4, 4, 96., RED).unwrap();
    refresh_workspace(&ui, &state);
    ui.window().set_size(slint::LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    (ui, state)
}

fn key(ui: &AppWindow, key: impl Into<slint::SharedString>) {
    ui.window().take_snapshot().unwrap();
    let text: slint::SharedString = key.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

#[test]
fn invert_applies_immediately_as_one_edit() {
    let (ui, state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.invert-colors".into());
    assert!(!dialog.get_open_dialog() && !ui.get_modal_visible());
    let c = state.borrow();
    assert!(!c.has_effect_preview());
    assert_eq!(
        c.document().composite(false),
        vec![Color::rgba(0, 255, 255, 255); 16]
    );
    assert_eq!(c.document().undo_len(), 1);
}

#[test]
fn exposure_opens_at_zero_and_applies_one_history_entry() {
    let (ui, state) = app();
    let mid = Color::rgba(128, 64, 0, 255);
    state.borrow_mut().new_image(4, 4, 96., mid).unwrap();
    refresh_workspace(&ui, &state);
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.exposure".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Exposure");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 1);
    let row = rows.row_data(0).unwrap();
    assert_eq!(row.kind, EffectParamKind::Decimal);
    assert_eq!(row.label, "Exposure");
    assert_eq!((row.minimum, row.maximum, row.step), (-4., 4., 0.01));
    assert_eq!(row.value, 0.);
    dialog.invoke_edit_param(0, 1.);
    assert_eq!(state.borrow().document().undo_len(), 0);
    dialog.invoke_apply();
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(ui.get_history_rows().row_data(1).unwrap().label, "Exposure");
}

#[test]
fn temperature_tint_opens_at_zero_and_applies_one_history_entry() {
    let (ui, state) = app();
    let gray = Color::rgba(128, 128, 128, 255);
    state.borrow_mut().new_image(4, 4, 96., gray).unwrap();
    refresh_workspace(&ui, &state);
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.temperature-tint".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Temperature / Tint");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    for (row, label) in rows.iter().zip(["Temperature", "Tint"]) {
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!(row.label, label);
        assert_eq!((row.minimum, row.maximum, row.value), (-100., 100., 0.));
    }
    dialog.invoke_edit_param(0, 50.);
    assert_eq!(state.borrow().document().undo_len(), 0);
    dialog.invoke_apply();
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(
        ui.get_history_rows().row_data(1).unwrap().label,
        "Temperature / Tint"
    );
}

#[test]
fn posterize_links_channels_for_preview_and_commits_once() {
    let (ui, state) = app();
    let original = Color::rgba(200, 100, 50, 255);
    state.borrow_mut().new_image(4, 4, 96., original).unwrap();
    refresh_workspace(&ui, &state);
    let dialog = ui.global::<EffectDialogState>();
    let values = || {
        dialog
            .get_rows()
            .iter()
            .map(|row| row.value)
            .collect::<Vec<_>>()
    };
    dialog.invoke_open("adjust.posterize".into());
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 4);
    let linked = rows.row_data(3).unwrap();
    assert_eq!(linked.kind, EffectParamKind::Boolean);
    assert_eq!(linked.label, "Linked");
    assert_eq!(values(), [16., 16., 16., 1.]);

    dialog.invoke_edit_param(0, 4.);
    assert_eq!(values(), [4., 4., 4., 1.]);
    let expected = vec![Color::rgba(255, 85, 0, 255); 16];
    assert_eq!(state.borrow().document().composite(true), expected);
    dialog.invoke_cancel();
    assert_eq!(
        state.borrow().document().composite(true),
        vec![original; 16]
    );
    assert_eq!(state.borrow().document().undo_len(), 0);

    dialog.invoke_open("adjust.posterize".into());
    dialog.invoke_edit_param(3, 0.);
    dialog.invoke_edit_param(0, 4.);
    assert_eq!(values(), [4., 16., 16., 0.]);
    assert_eq!(
        state.borrow().document().composite(true),
        vec![Color::rgba(255, 102, 51, 255); 16]
    );
    dialog.invoke_edit_param(3, 1.);
    assert_eq!(values(), [4., 4., 4., 1.]);
    assert_eq!(state.borrow().document().undo_len(), 0);
    dialog.invoke_apply();
    assert_eq!(state.borrow().document().composite(false), expected);
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(
        ui.get_history_rows().row_data(1).unwrap().label,
        "Posterize"
    );
}

#[test]
fn hue_saturation_opens_with_three_integer_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.hue-saturation".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Hue / Saturation");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 3);
    let expected = [("Hue", 0.), ("Saturation", 100.), ("Lightness", 0.)];
    for (row, (label, value)) in rows.iter().zip(expected) {
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!(row.label, label);
        assert_eq!(row.value, value);
    }
}

fn auto_button(ui: &AppWindow) -> Option<i_slint_backend_testing::ElementHandle> {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    ui.window().take_snapshot().unwrap();
    ElementHandle::find_by_accessible_label(ui, "Auto")
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
}

#[test]
fn only_levels_shows_auto_and_histograms() {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    for id in [
        "adjust.levels",
        "adjust.curves",
        "adjust.brightness-contrast",
    ] {
        dialog.invoke_open(id.into());
        assert!(dialog.get_open_dialog());
        assert_eq!(dialog.get_has_histogram(), id == "adjust.levels");
        assert_eq!(auto_button(&ui).is_some(), id == "adjust.levels");
        for label in ["Input", "Output"] {
            let visible = ElementHandle::find_by_accessible_label(&ui, label)
                .any(|element| element.accessible_role() == Some(AccessibleRole::Image));
            assert_eq!(visible, id == "adjust.levels");
        }
        dialog.invoke_cancel();
    }
}

#[test]
fn levels_solid_red_histogram_draws_red_and_overlapping_green_blue() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.levels".into());
    let chart = dialog.get_input_histogram().to_rgba8().unwrap();
    assert_eq!((chart.width(), chart.height()), (256, 128));
    for (i, pixel) in chart.as_bytes().as_chunks::<4>().0.iter().enumerate() {
        let expected = match i % 256 {
            0 => [0, 255, 255, 255],
            255 => [255, 0, 0, 255],
            _ => [0; 4],
        };
        assert_eq!(*pixel, expected);
    }
}

#[test]
fn levels_reopens_with_empty_or_scaled_columns_for_the_new_source() {
    use hoshi_core::{Document, PixelStore};
    let (ui, state) = app();
    let dialog = ui.global::<EffectDialogState>();
    let clear = Color::rgba(255, 255, 255, 0);
    state.borrow_mut().new_image(4, 1, 96., clear).unwrap();
    refresh_workspace(&ui, &state);
    dialog.invoke_open("adjust.levels".into());
    let empty = dialog.get_input_histogram().to_rgba8().unwrap();
    assert!(empty.as_bytes().iter().all(|&byte| byte == 0));
    dialog.invoke_cancel();

    let gray = Color::rgba(80, 80, 80, 255);
    let pixels = PixelStore::from_vec(4, 1, vec![RED, RED, RED, gray]).unwrap();
    state
        .borrow_mut()
        .replace_document(Document::from_pixels(4, 1, 96., pixels).unwrap());
    refresh_workspace(&ui, &state);
    dialog.invoke_open("adjust.levels".into());
    let chart = dialog.get_input_histogram().to_rgba8().unwrap();
    for (y, row) in chart
        .as_slice()
        .as_chunks::<256>()
        .0
        .iter()
        .rev()
        .enumerate()
    {
        let pixel = row[80];
        let expected = if y < 43 { 255 } else { 0 };
        assert_eq!([pixel.r, pixel.g, pixel.b, pixel.a], [expected; 4]);
    }
}

#[test]
fn levels_updates_only_output_and_cancel_discards_preview() {
    let (ui, state) = app();
    let original = Color::rgba(80, 110, 140, 255);
    state.borrow_mut().new_image(4, 4, 96., original).unwrap();
    refresh_workspace(&ui, &state);
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.levels".into());
    let input = dialog.get_input_histogram().to_rgba8().unwrap();
    let output = || dialog.get_output_histogram().to_rgba8().unwrap();
    assert_eq!(input.as_bytes(), output().as_bytes());
    dialog.invoke_edit_param(0, 50.);
    let edited = output();
    assert_ne!(edited.as_bytes(), input.as_bytes());
    dialog.invoke_auto();
    assert_ne!(output().as_bytes(), edited.as_bytes());
    assert_eq!(
        dialog.get_input_histogram().to_rgba8().unwrap().as_bytes(),
        input.as_bytes()
    );
    dialog.invoke_cancel();
    assert!(!dialog.get_has_histogram());
    assert_eq!(
        state.borrow().document().composite(true),
        vec![original; 16]
    );
    assert_eq!(state.borrow().document().undo_len(), 0);
}

#[test]
fn levels_auto_previews_then_cancels_or_commits_once() {
    let (ui, state) = app();
    let original = Color::rgba(80, 110, 140, 255);
    state.borrow_mut().new_image(4, 4, 96., original).unwrap();
    refresh_workspace(&ui, &state);
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.levels".into());
    dialog.invoke_edit_param(2, 30.);
    dialog.invoke_edit_param(4, 2.);
    dialog.invoke_edit_param(5, 0.);
    auto_button(&ui)
        .unwrap()
        .mock_single_click(slint::platform::PointerEventButton::Left);
    let values: Vec<_> = dialog.get_rows().iter().map(|row| row.value).collect();
    assert_eq!(values, [80., 140., 0., 255., 1., 1., 1., 1.]);
    let preview = state.borrow().document().composite(true);
    assert_ne!(preview, vec![original; 16]);
    assert_eq!(state.borrow().document().undo_len(), 0);
    dialog.invoke_cancel();
    assert_eq!(
        state.borrow().document().composite(true),
        vec![original; 16]
    );
    assert_eq!(state.borrow().document().undo_len(), 0);

    dialog.invoke_open("adjust.levels".into());
    dialog.invoke_auto();
    dialog.invoke_apply();
    assert_eq!(state.borrow().document().composite(false), preview);
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(ui.get_history_rows().row_data(1).unwrap().label, "Levels");
}

#[test]
fn levels_opens_with_ordered_ranges_gamma_and_channels() {
    use EffectParamKind::{Boolean, Decimal, Integer};
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.levels".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Levels");
    let rows = dialog.get_rows();
    let expected = [
        (Integer, "Input black", 0.),
        (Integer, "Input white", 255.),
        (Integer, "Output black", 0.),
        (Integer, "Output white", 255.),
        (Decimal, "Gamma", 1.),
        (Boolean, "Red", 1.),
        (Boolean, "Green", 1.),
        (Boolean, "Blue", 1.),
    ];
    assert_eq!(rows.row_count(), expected.len());
    for (row, (kind, label, value)) in rows.iter().zip(expected) {
        assert_eq!(row.kind, kind);
        assert_eq!(row.label, label);
        assert_eq!(row.value, value);
    }
}

#[test]
fn applying_hue_saturation_sets_repeat_title() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.hue-saturation".into());
    dialog.invoke_edit_param(0, 60.);
    dialog.invoke_apply();
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Hue / Saturation");
}

fn brightness_preview(ui: &AppWindow, state: &SharedController) -> Vec<Color> {
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.brightness-contrast".into());
    assert!(dialog.get_open_dialog() && ui.get_modal_visible());
    assert_eq!(dialog.get_title(), "Brightness / Contrast");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    for (row, label) in rows.iter().zip(["Brightness", "Contrast"]) {
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!(row.label, label);
        assert_eq!(row.value, 0.);
    }
    dialog.invoke_edit_param(0, 50.);
    let preview = state.borrow().document().composite(true);
    assert_ne!(preview, vec![RED; 16]);
    assert_eq!(state.borrow().document().composite(false), vec![RED; 16]);
    let canvas = ui.get_canvas_image().to_rgba8().unwrap();
    let pixel = preview[0];
    assert_eq!(
        canvas.as_bytes(),
        [pixel.r, pixel.g, pixel.b, pixel.a].repeat(16)
    );
    for invalid in [101., 0.5, f32::NAN] {
        dialog.invoke_edit_param(0, invalid);
    }
    dialog.invoke_edit_param(2, 10.);
    dialog.invoke_open("adjust.invert-colors".into());
    assert_eq!(rows.row_data(0).unwrap().value, 50.);
    assert_eq!(state.borrow().document().composite(true), preview);
    assert_eq!(state.borrow().document().undo_len(), 0);
    preview
}

fn history_app() -> (AppWindow, SharedController, tempfile::TempDir) {
    let (ui, state) = app();
    let directory = tempfile::tempdir().unwrap();
    let mut document = hoshi_core::Document::new_with_background(4, 4, 96., RED).unwrap();
    document.set_history_directory(directory.path()).unwrap();
    state.borrow_mut().replace_document(document);
    refresh_workspace(&ui, &state);
    (ui, state, directory)
}

#[test]
fn failed_apply_keeps_the_preview_and_rows_for_retry() {
    let (ui, state, directory) = history_app();
    let dialog = ui.global::<EffectDialogState>();
    let preview = brightness_preview(&ui, &state);
    let canvas = ui.get_canvas_image().to_rgba8().unwrap();
    std::fs::remove_dir(directory.path()).unwrap();
    key(&ui, Key::Return);

    assert!(dialog.get_open_dialog() && ui.get_modal_visible());
    assert!(!dialog.get_error().is_empty());
    assert_eq!(
        dialog.get_error(),
        ui.global::<ErrorsText>().get_error_history_io()
    );
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    assert_eq!(rows.row_data(0).unwrap().value, 50.);
    assert_eq!(rows.row_data(1).unwrap().value, 0.);
    assert!(state.borrow().has_effect_preview());
    assert_eq!(state.borrow().document().composite(true), preview);
    assert_eq!(
        ui.get_canvas_image().to_rgba8().unwrap().as_bytes(),
        canvas.as_bytes()
    );
    assert_eq!(state.borrow().document().undo_len(), 0);

    std::fs::create_dir(directory.path()).unwrap();
    key(&ui, Key::Return);
    assert!(!dialog.get_open_dialog() && !ui.get_modal_visible());
    assert!(!state.borrow().has_effect_preview());
    assert_eq!(state.borrow().document().composite(false), preview);
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(
        ui.get_history_rows().row_data(1).unwrap().label,
        "Brightness / Contrast"
    );
}

#[test]
fn failed_apply_allows_further_edits_and_cancel() {
    let (ui, state, directory) = history_app();
    let dialog = ui.global::<EffectDialogState>();
    brightness_preview(&ui, &state);
    directory.close().unwrap();
    dialog.invoke_apply();
    assert!(!dialog.get_error().is_empty());
    dialog.invoke_edit_param(0, 101.);
    assert!(!dialog.get_error().is_empty());
    dialog.invoke_edit_param(0, 25.);
    assert!(dialog.get_error().is_empty());
    dialog.invoke_apply();
    assert!(!dialog.get_error().is_empty());
    dialog.invoke_cancel();
    assert!(!dialog.get_open_dialog() && !ui.get_modal_visible());
    assert!(dialog.get_error().is_empty());
    assert!(!state.borrow().has_effect_preview());
    assert_eq!(state.borrow().document().composite(true), vec![RED; 16]);
    assert_eq!(state.borrow().document().undo_len(), 0);
}

#[test]
fn failed_invert_discards_preview_and_reports_in_status_bar() {
    let (ui, state, directory) = history_app();
    directory.close().unwrap();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.invert-colors".into());
    assert!(!dialog.get_open_dialog() && !ui.get_modal_visible());
    assert!(!state.borrow().has_effect_preview());
    assert_eq!(state.borrow().document().composite(true), vec![RED; 16]);
    assert_eq!(state.borrow().document().undo_len(), 0);
    assert_eq!(
        ui.get_status(),
        ui.global::<ErrorsText>().get_error_history_io()
    );
}

#[test]
fn enter_commits_only_the_last_valid_preview() {
    let (ui, state) = app();
    let preview = brightness_preview(&ui, &state);
    key(&ui, Key::Return);
    assert!(!ui.get_modal_visible());
    assert!(!state.borrow().has_effect_preview());
    assert_eq!(state.borrow().document().composite(false), preview);
    assert_eq!(state.borrow().document().undo_len(), 1);
}

#[test]
fn escape_discards_the_preview() {
    let (ui, state) = app();
    brightness_preview(&ui, &state);
    key(&ui, Key::Escape);
    assert!(!ui.get_modal_visible());
    assert!(!state.borrow().has_effect_preview());
    assert_eq!(state.borrow().document().composite(false), vec![RED; 16]);
    assert_eq!(state.borrow().document().undo_len(), 0);
    assert_eq!(
        ui.get_canvas_image().to_rgba8().unwrap().as_bytes(),
        [255, 0, 0, 255].repeat(16)
    );
}

fn run_in_spanish(test: &str) -> bool {
    let spanish = std::env::var("HOSHI_LOCALE").as_deref() == Ok("es-ES");
    if !spanish {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test])
            .env("HOSHI_LOCALE", "es-ES")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("running 1 test"));
    }
    spanish
}

#[test]
fn decimal_input_follows_the_locale() {
    let spanish = run_in_spanish("effect_dialog::decimal_input_follows_the_locale");
    let (ui, state) = app();
    let source = Color::rgba(16, 32, 0, 255);
    state.borrow_mut().new_image(4, 4, 96., source).unwrap();
    refresh_workspace(&ui, &state);
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.exposure".into());
    let rows = dialog.get_rows();
    dialog.invoke_edit_param(0, 2.5);
    let expected = state.borrow().document().composite(true);
    assert_ne!(expected, vec![source; 16]);

    let inputs: &[&str] = if spanish { &["2,5", "2.5"] } else { &["2.5"] };
    for input in inputs {
        dialog.invoke_edit_param(0, 0.);
        ui.window().take_snapshot().unwrap();
        let field = ElementHandle::find_by_accessible_label(&ui, &rows.row_data(0).unwrap().label)
            .find(|element| element.accessible_role() == Some(AccessibleRole::TextInput))
            .unwrap();
        field.mock_single_click(slint::platform::PointerEventButton::Left);
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        key(&ui, "a");
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        for c in input.chars() {
            key(&ui, c.to_string());
        }
        assert_eq!(rows.row_data(0).unwrap().value, 2.5);
        assert_eq!(state.borrow().document().composite(true), expected);
        key(&ui, Key::Tab);
        ui.window().take_snapshot().unwrap();
        let display = if spanish { "2,5" } else { "2.5" };
        assert_eq!(field.accessible_value().as_deref(), Some(display));
    }
}

#[test]
fn gaussian_options_follow_the_locale() {
    let spanish = run_in_spanish("effect_dialog::gaussian_options_follow_the_locale");
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.gaussian".into());
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    assert_eq!(rows.row_data(0).unwrap().kind, EffectParamKind::Integer);
    let gamma = rows.row_data(1).unwrap();
    assert_eq!(gamma.kind, EffectParamKind::Choice);
    assert_eq!(gamma.options.row_count(), 2);
    assert_eq!(gamma.options.row_data(0).unwrap(), "sRGB");
    assert_eq!(
        gamma.options.row_data(1).unwrap(),
        if spanish { "Ninguna" } else { "None" }
    );
    dialog.invoke_edit_param(1, 1.);
    dialog.invoke_edit_param(1, -1.);
    assert_eq!(rows.row_data(1).unwrap().value, 1.);
    dialog.invoke_cancel();
    assert!(!ui.get_modal_visible());
    assert!(!ui.get_can_repeat_effect());
    dialog.invoke_open("blur.gaussian".into());
    dialog.invoke_apply();
    assert!(!ui.get_modal_visible());
    assert!(ui.get_can_repeat_effect());
    assert_eq!(
        ui.get_repeat_effect_title(),
        if spanish {
            "Repetir Desenfoque gaussiano"
        } else {
            "Repeat Gaussian Blur"
        }
    );
}

#[test]
fn unknown_id_and_empty_workspace_are_ignored() {
    let (ui, state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("unknown".into());
    assert!(!ui.get_modal_visible());
    {
        let mut workspace = state.borrow_mut();
        assert!(!workspace.has_effect_preview());
        assert_eq!(workspace.document().undo_len(), 0);
        while let Some(id) = workspace.active_id() {
            workspace.close_discard(id).unwrap();
        }
    }
    refresh_workspace(&ui, &state);
    dialog.invoke_open("adjust.sepia".into());
    assert!(!ui.get_modal_visible());
    assert!(!state.borrow().has_document());
}

#[test]
fn emboss_opens_with_one_decimal_angle() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("stylize.emboss".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Emboss");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 1);
    let row = rows.row_data(0).unwrap();
    assert_eq!(row.kind, EffectParamKind::Decimal);
    assert_eq!(row.label, "Angle");
    assert_eq!(row.value, 0.);
    assert_eq!((row.minimum, row.maximum, row.step), (-180., 180., 1.));
    dialog.invoke_apply();
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Emboss");
}

#[test]
fn relief_opens_with_one_decimal_angle() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("stylize.relief".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Relief");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 1);
    let row = rows.row_data(0).unwrap();
    assert_eq!(row.kind, EffectParamKind::Decimal);
    assert_eq!(row.label, "Angle");
    assert_eq!(row.value, 45.);
    assert_eq!((row.minimum, row.maximum, row.step), (-180., 180., 1.));
    dialog.invoke_apply();
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Relief");
}

#[test]
fn pixelate_opens_with_one_integer_cell_size() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("distort.pixelate".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Pixelate");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 1);
    let row = rows.row_data(0).unwrap();
    assert_eq!(row.kind, EffectParamKind::Integer);
    assert_eq!(row.label, "Cell Size");
    assert_eq!(row.value, 2.);
    assert_eq!((row.minimum, row.maximum, row.step), (1., 100., 1.));
    dialog.invoke_apply();
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Pixelate");
}

#[test]
fn add_noise_opens_with_four_default_parameters() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("noise.add".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Add Noise");
    let rows = dialog.get_rows();
    let expected = [
        ("Intensity", EffectParamKind::Integer, 64.),
        ("Color Saturation", EffectParamKind::Integer, 100.),
        ("Coverage", EffectParamKind::Decimal, 100.),
        ("Random Noise Seed", EffectParamKind::Integer, 0.),
    ];
    assert_eq!(rows.row_count(), expected.len());
    for (index, (label, kind, value)) in expected.into_iter().enumerate() {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, kind);
        assert_eq!(row.value, value);
    }
    dialog.invoke_apply();
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Add Noise");
}

#[test]
fn motion_blur_opens_with_angle_distance_and_centered_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.motion".into());
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 3);
    for (index, kind, value) in [
        (0, EffectParamKind::Decimal, 25.),
        (1, EffectParamKind::Integer, 10.),
        (2, EffectParamKind::Boolean, 1.),
    ] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.kind, kind);
        assert_eq!(row.value, value);
    }
}

#[test]
fn median_opens_with_radius_and_percentile_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.median".into());
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    for (index, label, value) in [(0, "Radius", 10.), (1, "Percentile", 50.)] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!(row.value, value);
    }
}

#[test]
fn sketch_blur_opens_with_schema_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.sketch".into());
    assert_eq!(dialog.get_title(), "Sketch Blur");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 3);
    for (index, label, value) in [
        (0, "Radius", 10.),
        (1, "Percentile", 50.),
        (2, "Smoothness", 5.),
    ] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!(row.value, value);
    }
}

#[test]
fn outline_opens_with_thickness_and_intensity_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("stylize.outline".into());
    assert_eq!(dialog.get_title(), "Outline");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    for (index, label, value) in [(0, "Thickness", 3.), (1, "Intensity", 50.)] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!(row.value, value);
    }
}

#[test]
fn reduce_noise_opens_with_radius_and_strength_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("noise.reduce_noise".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Reduce Noise");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    let radius = rows.row_data(0).unwrap();
    assert_eq!(radius.label, "Radius");
    assert_eq!(radius.kind, EffectParamKind::Integer);
    assert_eq!(radius.value, 6.);
    assert_eq!(
        (radius.minimum, radius.maximum, radius.step),
        (1., 200., 1.)
    );
    let strength = rows.row_data(1).unwrap();
    assert_eq!(strength.label, "Strength");
    assert_eq!(strength.kind, EffectParamKind::Decimal);
    assert_eq!(strength.value, 0.4);
    assert_eq!(
        (strength.minimum, strength.maximum, strength.step),
        (0., 1., 0.01)
    );
}

#[test]
fn sharpen_opens_with_one_integer_amount() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("photo.sharpen".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Sharpen");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 1);
    let amount = rows.row_data(0).unwrap();
    assert_eq!(amount.label, "Amount");
    assert_eq!(amount.kind, EffectParamKind::Integer);
    assert_eq!(amount.value, 2.);
    assert_eq!((amount.minimum, amount.maximum, amount.step), (1., 20., 1.));
}

#[test]
fn fragment_opens_with_count_distance_and_rotation_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.fragment".into());
    assert_eq!(dialog.get_title(), "Fragment");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 3);
    for (index, label, kind, value) in [
        (0, "Fragment Count", EffectParamKind::Integer, 4.),
        (1, "Distance", EffectParamKind::Integer, 8.),
        (2, "Rotation", EffectParamKind::Decimal, 0.),
    ] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, kind);
        assert_eq!(row.value, value);
    }
}

#[test]
fn zoom_blur_opens_with_amount_and_center_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.zoom".into());
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 3);
    for (index, label, kind, value) in [
        (0, "Amount", EffectParamKind::Integer, 10.),
        (1, "Center X", EffectParamKind::Decimal, 0.),
        (2, "Center Y", EffectParamKind::Decimal, 0.),
    ] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, kind);
        assert_eq!(row.value, value);
    }
}

#[test]
fn radial_blur_opens_with_angle_center_and_quality_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.radial".into());
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 4);
    for (index, label, kind, value) in [
        (0, "Angle", EffectParamKind::Decimal, 2.),
        (1, "Center X", EffectParamKind::Decimal, 0.),
        (2, "Center Y", EffectParamKind::Decimal, 0.),
        (3, "Quality", EffectParamKind::Integer, 2.),
    ] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, kind);
        assert_eq!(row.value, value);
    }
}

#[test]
fn curves_dialog_has_localized_keys_for_every_schema_row_and_option() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.curves".into());
    assert_eq!(dialog.get_title(), "Curves");
    assert_eq!(dialog.get_curve_label(), "Curve editor");
    let rows = dialog.get_rows();
    let mode = rows.row_data(0).unwrap();
    assert_eq!(mode.kind, EffectParamKind::Choice);
    assert_eq!(mode.label, "Mode");
    assert_eq!(mode.options.row_data(0).unwrap(), "Luminosity");
    assert_eq!(mode.options.row_data(1).unwrap(), "RGB");
    assert_eq!(rows.row_count(), 5);
    for (row, label) in rows
        .iter()
        .skip(1)
        .zip(["Luminosity", "Red", "Green", "Blue"])
    {
        assert_eq!(row.kind, EffectParamKind::Curve);
        assert_eq!(row.label, label);
        assert_eq!(row.points.row_count(), 2);
    }
}

#[test]
fn bokeh_blur_opens_with_radius_and_gamma_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.bokeh".into());
    assert_eq!(dialog.get_title(), "Bokeh Blur");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    let radius = rows.row_data(0).unwrap();
    assert_eq!(radius.label, "Radius");
    assert_eq!(radius.kind, EffectParamKind::Integer);
    assert_eq!(
        (radius.minimum, radius.maximum, radius.value),
        (0., 200., 10.)
    );
    let gamma = rows.row_data(1).unwrap();
    assert_eq!(gamma.label, "Gamma");
    assert_eq!(gamma.kind, EffectParamKind::Choice);
    assert_eq!(gamma.value, 0.);
    assert_eq!(gamma.options.row_data(0).unwrap(), "sRGB");
    assert_eq!(gamma.options.row_data(1).unwrap(), "None");
}

#[test]
fn square_blur_opens_with_radius_and_gamma_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.square".into());
    assert_eq!(dialog.get_title(), "Square Blur");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    let radius = rows.row_data(0).unwrap();
    assert_eq!(radius.label, "Radius");
    assert_eq!(radius.kind, EffectParamKind::Integer);
    assert_eq!(
        (radius.minimum, radius.maximum, radius.value),
        (0., 200., 2.)
    );
    let gamma = rows.row_data(1).unwrap();
    assert_eq!(gamma.label, "Gamma");
    assert_eq!(gamma.kind, EffectParamKind::Choice);
    assert_eq!(gamma.value, 0.);
    assert_eq!(gamma.options.row_data(0).unwrap(), "sRGB");
    assert_eq!(gamma.options.row_data(1).unwrap(), "None");
}

#[test]
fn surface_blur_opens_with_radius_and_threshold_defaults() {
    let (ui, _state) = app();
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("blur.surface".into());
    assert_eq!(dialog.get_title(), "Surface Blur");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 2);
    for (index, label, range) in [
        (0, "Radius", (0., 100., 5.)),
        (1, "Threshold", (1., 255., 15.)),
    ] {
        let row = rows.row_data(index).unwrap();
        assert_eq!(row.label, label);
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!((row.minimum, row.maximum, row.value), range);
    }
}

#[test]
fn ctrl_shift_l_applies_auto_level_without_a_dialog() {
    use hoshi_core::{Document, PixelStore};
    let (ui, state) = app();
    let mut pixels = PixelStore::new(2, 1, Color::rgba(10, 20, 30, 255));
    pixels.set(1, 0, Color::rgba(110, 120, 130, 255)).unwrap();
    state
        .borrow_mut()
        .active_mut()
        .unwrap()
        .replace_document(Document::from_pixels(2, 1, 96., pixels).unwrap());
    refresh_workspace(&ui, &state);

    assert!(ui.invoke_shortcut("L".into(), true, true, false, false));
    assert!(!ui.global::<EffectDialogState>().get_open_dialog());
    assert!(!ui.get_modal_visible());
    assert!(!state.borrow().has_effect_preview());
    assert_eq!(
        state.borrow().document().composite(false),
        vec![Color::rgba(0, 0, 0, 255), Color::rgba(255, 255, 255, 255)]
    );
    assert_eq!(
        ui.get_history_rows().row_data(1).unwrap().label,
        "Auto-Level"
    );
    assert_eq!(ui.get_repeat_effect_title(), "Repeat Auto-Level");
}

#[test]
fn highlights_shadows_opens_with_three_sliders_and_applies_one_edit() {
    let (ui, state) = app();
    let dark = Color::rgba(40, 40, 40, 255);
    state.borrow_mut().new_image(4, 4, 96., dark).unwrap();
    refresh_workspace(&ui, &state);
    let dialog = ui.global::<EffectDialogState>();
    dialog.invoke_open("adjust.highlights-shadows".into());
    assert!(dialog.get_open_dialog());
    assert_eq!(dialog.get_title(), "Highlights / Shadows");
    let rows = dialog.get_rows();
    assert_eq!(rows.row_count(), 3);
    let expected = [
        ("Shadows", 0., 0.),
        ("Highlights", 0., 0.),
        ("Radius", 1., 30.),
    ];
    for (row, (label, min, default)) in rows.iter().zip(expected) {
        assert_eq!(row.kind, EffectParamKind::Integer);
        assert_eq!(row.label, label);
        assert_eq!((row.minimum, row.maximum, row.value), (min, 100., default));
    }
    dialog.invoke_edit_param(0, 50.);
    assert_eq!(state.borrow().document().undo_len(), 0);
    dialog.invoke_apply();
    assert_eq!(state.borrow().document().undo_len(), 1);
    assert_eq!(
        ui.get_history_rows().row_data(1).unwrap().label,
        "Highlights / Shadows"
    );
}
