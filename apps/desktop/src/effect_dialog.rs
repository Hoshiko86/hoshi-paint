//! Schema-driven controls for synchronous effect previews.
use crate::{
    AppWindow, EffectDialogState, EffectParamKind, EffectParamRow, SharedController, curve_editor,
    error_text, localization::Localizer, refresh_workspace,
};
use hoshi_controller::{Controller, ControllerError};
use hoshi_core::convert::{index_f64, saturating_i32, saturating_usize, unit_f32};
use hoshi_core::effects::{
    Effect, ParamKind, ParamSpec, ParamValue, RgbHistogram, adjustments, defaults, effects,
    levels_output_histogram, validate,
};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::rc::Rc;

fn registry() -> impl Iterator<Item = &'static dyn Effect> {
    adjustments()
        .iter()
        .map(|op| op as &dyn Effect)
        .chain(effects().iter().copied())
}

fn title_key(id: &str) -> &'static str {
    match id {
        "adjust.auto-level" => "effect_title_auto_level",
        "adjust.brightness-contrast" => "effect_title_brightness_contrast",
        "adjust.curves" => "effect_title_curves",
        "adjust.exposure" => "effect_title_exposure",
        "adjust.highlights-shadows" => "effect_title_highlights_shadows",
        "adjust.temperature-tint" => "effect_title_temperature_tint",
        "adjust.hue-saturation" => "effect_title_hue_saturation",
        "adjust.levels" => "effect_title_levels",
        "adjust.posterize" => "effect_title_posterize",
        "adjust.sepia" => "effect_title_sepia",
        "blur.bokeh" => "effect_title_bokeh_blur",
        "blur.fragment" => "effect_title_fragment",
        "blur.gaussian" => "effect_title_gaussian_blur",
        "blur.median" => "effect_title_median",
        "blur.motion" => "effect_title_motion_blur",
        "blur.radial" => "effect_title_radial_blur",
        "blur.sketch" => "effect_title_sketch_blur",
        "blur.square" => "effect_title_square_blur",
        "blur.surface" => "effect_title_surface_blur",
        "blur.zoom" => "effect_title_zoom_blur",
        "distort.pixelate" => "effect_title_pixelate",
        "noise.add" => "effect_title_add_noise",
        "noise.reduce_noise" => "effect_title_reduce_noise",
        "photo.sharpen" => "effect_title_sharpen",
        "stylize.emboss" => "effect_title_emboss",
        "stylize.outline" => "effect_title_outline",
        "stylize.relief" => "effect_title_relief",
        _ => "",
    }
}

fn menu_key(id: &str) -> &'static str {
    match id {
        "adjust.auto-level" => "menu_auto_level",
        "adjust.black-and-white" => "menu_black_and_white",
        "adjust.brightness-contrast" => "menu_brightness_contrast",
        "adjust.curves" => "menu_curves",
        "adjust.exposure" => "menu_exposure",
        "adjust.highlights-shadows" => "menu_highlights_shadows",
        "adjust.temperature-tint" => "menu_temperature_tint",
        "adjust.hue-saturation" => "menu_hue_saturation",
        "adjust.invert-alpha" => "menu_invert_alpha",
        "adjust.invert-colors" => "menu_invert_colors",
        "adjust.levels" => "menu_levels",
        "adjust.posterize" => "menu_posterize",
        "adjust.sepia" => "menu_sepia",
        "blur.bokeh" => "menu_bokeh_blur",
        "blur.fragment" => "menu_fragment",
        "blur.gaussian" => "menu_gaussian_blur",
        "blur.median" => "menu_median",
        "blur.motion" => "menu_motion_blur",
        "blur.radial" => "menu_radial_blur",
        "blur.sketch" => "menu_sketch_blur",
        "blur.square" => "menu_square_blur",
        "blur.surface" => "menu_surface_blur",
        "blur.zoom" => "menu_zoom_blur",
        "distort.pixelate" => "menu_pixelate",
        "noise.add" => "menu_add_noise",
        "noise.reduce_noise" => "menu_reduce_noise",
        "photo.sharpen" => "menu_sharpen",
        "stylize.emboss" => "menu_emboss",
        "stylize.outline" => "menu_outline",
        "stylize.relief" => "menu_relief",
        // A dialog can also be opened before it has a menu entry.
        _ => title_key(id),
    }
}

/// Projects the active tab's last effect into the command and its menu title.
pub(super) fn refresh_repeat(ui: &AppWindow, active: Option<&Controller>, text: &Localizer) {
    let last = active.and_then(Controller::last_effect);
    ui.set_can_repeat_effect(last.is_some());
    let title = if let Some(effect) = last {
        let name = text
            .text(menu_key(effect.id().0))
            .trim_end_matches('…')
            .replace('&', "");
        text.format("menu_repeat_effect", &[("effect", &name)])
    } else {
        text.text("menu_repeat").to_owned()
    };
    // Only the native Windows menu needs the access marker.
    ui.set_repeat_effect_title(title.replace('&', "").into());
    ui.global::<crate::MenusText>()
        .set_repeat(if cfg!(windows) {
            title.into()
        } else {
            ui.get_repeat_effect_title()
        });
}

fn param_key(id: &str) -> &'static str {
    match id {
        "mode" => "effect_param_mode",
        "luminosity" => "effect_param_luminosity",
        "brightness" => "effect_param_brightness",
        "contrast" => "effect_param_contrast",
        "exposure" => "effect_param_exposure",
        "shadows" => "effect_param_shadows",
        "highlights" => "effect_param_highlights",
        "temperature" => "effect_param_temperature",
        "tint" => "effect_param_tint",
        "hue" => "effect_param_hue",
        "saturation" => "effect_param_saturation",
        "lightness" => "effect_param_lightness",
        "input_low" | "red_low" | "green_low" | "blue_low" => "effect_param_input_low",
        "input_high" | "red_high" | "green_high" | "blue_high" => "effect_param_input_high",
        "output_low" => "effect_param_output_low",
        "output_high" => "effect_param_output_high",
        "red" => "effect_param_red",
        "green" => "effect_param_green",
        "blue" => "effect_param_blue",
        "linked" => "effect_param_linked",
        "intensity" => "effect_param_intensity",
        "thickness" => "effect_param_thickness",
        "color_saturation" => "effect_param_color_saturation",
        "coverage" => "effect_param_coverage",
        "seed" => "effect_param_seed",
        "radius" => "effect_param_radius",
        "threshold" => "effect_param_threshold",
        "strength" => "effect_param_strength",
        "amount" => "effect_param_amount",
        "center_x" => "effect_param_center_x",
        "center_y" => "effect_param_center_y",
        "quality" => "effect_param_quality",
        "percentile" => "effect_param_percentile",
        "smoothness" => "effect_param_smoothness",
        "gamma" => "effect_param_gamma",
        "cell_size" => "effect_param_cell_size",
        "angle" => "effect_param_angle",
        "fragment_count" => "effect_param_fragment_count",
        "distance" => "effect_param_distance",
        "rotation" => "effect_param_rotation",
        "centered" => "effect_param_centered",
        _ => "",
    }
}

fn option_key(param: &str, option: &str) -> &'static str {
    match (param, option) {
        ("mode", "luminosity") => "effect_option_mode_luminosity",
        ("mode", "rgb") => "effect_option_mode_rgb",
        ("gamma", "srgb") => "effect_option_gamma_srgb",
        ("gamma", "none") => "effect_option_gamma_none",
        _ => "",
    }
}

fn row(spec: &ParamSpec, text: &Localizer) -> EffectParamRow {
    let mut row = EffectParamRow::default();
    match spec.kind {
        ParamKind::Int { min, max, default } => {
            row.kind = EffectParamKind::Integer;
            row.minimum = unit_f32(f64::from(min));
            row.maximum = unit_f32(f64::from(max));
            row.step = 1.;
            row.value = unit_f32(f64::from(default));
        }
        ParamKind::Float {
            min,
            max,
            default,
            step,
        } => {
            row.kind = EffectParamKind::Decimal;
            row.minimum = unit_f32(min);
            row.maximum = unit_f32(max);
            row.step = unit_f32(step);
            row.value = unit_f32(default);
        }
        ParamKind::Bool { default } => {
            row.kind = EffectParamKind::Boolean;
            row.value = f32::from(default);
        }
        ParamKind::Choice { options, default } => {
            row.kind = EffectParamKind::Choice;
            row.options = ModelRc::new(VecModel::from(
                options
                    .iter()
                    .map(|id| text.text(option_key(spec.id, id)).into())
                    .collect::<Vec<_>>(),
            ));
            row.value = unit_f32(index_f64(default));
        }
        ParamKind::Curve { default } => {
            row.kind = EffectParamKind::Curve;
            row.ticked = true;
            curve_editor::set_points(&mut row, default);
        }
    }
    row.label = text.text(param_key(spec.id)).into();
    row
}

fn value(kind: ParamKind, row: &EffectParamRow) -> Option<ParamValue> {
    let input = row.value;
    match kind {
        ParamKind::Curve { .. } => curve_editor::points(row).map(ParamValue::Curve),
        ParamKind::Int { .. } if input.fract() == 0. => {
            Some(ParamValue::Int(saturating_i32(f64::from(input))))
        }
        ParamKind::Float { min, max, step, .. }
            if (unit_f32(min)..=unit_f32(max)).contains(&input) =>
        {
            let steps = ((f64::from(input) - min) / step).round();
            Some(ParamValue::Float((min + steps * step).clamp(min, max)))
        }
        ParamKind::Bool { .. } if input == 0. || input == 1. => Some(ParamValue::Bool(input == 1.)),
        ParamKind::Choice { .. } if input >= 0. && input.fract() == 0. => {
            Some(ParamValue::Choice(saturating_usize(f64::from(input))))
        }
        _ => None,
    }
}

// Modal callbacks cannot use update, which ignores input while a dialog is visible.
fn run(
    ui: &AppWindow,
    state: &SharedController,
    action: impl FnOnce(&mut Controller) -> Result<(), ControllerError>,
) -> bool {
    let result = {
        let mut workspace = state.borrow_mut();
        let Some(controller) = workspace.active_mut() else {
            return false;
        };
        action(controller)
    };
    refresh_workspace(ui, state);
    if let Err(error) = result {
        let message = error_text::controller(state.borrow().text(), &error);
        ui.set_status(message.into());
        return false;
    }
    true
}

fn apply_without_dialog(controller: &mut Controller) -> Result<(), ControllerError> {
    controller
        .apply_effect()
        .map(|_| ())
        .inspect_err(|_| controller.cancel_effect())
}

fn apply_dialog(ui: &AppWindow, state: &SharedController) {
    let result = {
        let mut workspace = state.borrow_mut();
        let Some(controller) = workspace.active_mut() else {
            return;
        };
        controller.apply_effect()
    };
    if let Err(error) = result {
        let message = error_text::controller(state.borrow().text(), &error);
        ui.global::<EffectDialogState>().set_error(message.into());
        return;
    }
    close(ui);
    refresh_workspace(ui, state);
}

fn histogram_image(histogram: &RgbHistogram) -> Image {
    let mut image = SharedPixelBuffer::<Rgba8Pixel>::new(256, 128);
    let max = u128::from(histogram.max());
    if max != 0 {
        let pixels = image.make_mut_slice();
        for (channel, bins) in histogram.bins.iter().enumerate() {
            for (x, &count) in bins.iter().enumerate() {
                // Widen before scaling even the largest sparse background.
                let height = (u128::from(count) * 128).div_ceil(max);
                let column = pixels.iter_mut().skip(x).step_by(256).rev();
                for (pixel, _) in column.zip(0..height) {
                    match channel {
                        0 => pixel.r = 255,
                        1 => pixel.g = 255,
                        _ => pixel.b = 255,
                    }
                    pixel.a = 255;
                }
            }
        }
    }
    Image::from_rgba8(image)
}

fn edit(
    ui: &AppWindow,
    state: &SharedController,
    index: usize,
    input: f32,
    histogram: Option<&RgbHistogram>,
) {
    let dialog = ui.global::<EffectDialogState>();
    let mut rows: Vec<_> = dialog.get_rows().iter().collect();
    let Some(changed) = rows.get_mut(index) else {
        return;
    };
    if changed.kind == EffectParamKind::Curve {
        return;
    }
    changed.value = input;
    if preview_edit(ui, state, &mut rows, Some(index), histogram) {
        let model = dialog.get_rows();
        for (i, row) in rows.into_iter().enumerate() {
            if i == index || model.row_data(i).is_some_and(|old| old.value != row.value) {
                model.set_row_data(i, row);
            }
        }
        if dialog.get_has_curves() {
            curve_editor::refresh(&dialog);
        }
    }
}

/// Validates a proposed set of rows and submits one preview before publishing changes.
pub(super) fn preview(
    ui: &AppWindow,
    state: &SharedController,
    rows: &mut [EffectParamRow],
) -> bool {
    preview_edit(ui, state, rows, None, None)
}

fn preview_edit(
    ui: &AppWindow,
    state: &SharedController,
    rows: &mut [EffectParamRow],
    changed: Option<usize>,
    histogram: Option<&RgbHistogram>,
) -> bool {
    let dialog = ui.global::<EffectDialogState>();
    if !dialog.get_open_dialog() {
        return false;
    }
    let id = dialog.get_effect_id();
    let Some(effect) = registry().find(|e| e.id().0 == id.as_str()) else {
        return false;
    };
    let schema = effect.schema();
    let values = schema
        .iter()
        .zip(rows.iter())
        .map(|(spec, row)| value(spec.kind, row))
        .collect::<Option<Vec<_>>>();
    let Some(mut values) = values else {
        return false;
    };
    if let Some(index) = changed
        && let Some(link) = effect.param_link()
    {
        link.propagate(&mut values, index);
        for &i in link.members {
            let (Some(row), Some(&updated)) = (rows.get_mut(i), values.get(i)) else {
                return false;
            };
            match updated {
                ParamValue::Int(n) => row.value = unit_f32(f64::from(n)),
                ParamValue::Float(n) => row.value = unit_f32(n),
                ParamValue::Bool(on) => row.value = f32::from(on),
                ParamValue::Choice(n) => row.value = unit_f32(index_f64(n)),
                ParamValue::Curve(points) => curve_editor::set_points(row, points),
            }
        }
    }
    let Ok(params) = validate(schema, &values) else {
        return false;
    };
    for (index, row) in rows.iter_mut().enumerate() {
        if let Some(number) = params.float(index) {
            row.value = unit_f32(number);
        }
    }
    let output = histogram.map(|h| levels_output_histogram(h, &params));
    if !run(ui, state, |c| c.set_effect_params(params)) {
        return false;
    }
    dialog.set_error(Default::default());
    if let Some(output) = output {
        dialog.set_output_histogram(histogram_image(&output));
    }
    true
}

fn levels_auto(ui: &AppWindow, state: &SharedController, histogram: &RgbHistogram) {
    let dialog = ui.global::<EffectDialogState>();
    if !dialog.get_open_dialog() || dialog.get_effect_id() != "adjust.levels" {
        return;
    }
    let mut rows: Vec<_> = dialog.get_rows().iter().collect();
    let mut output = None;
    let updated = run(ui, state, |controller| {
        let params = controller.levels_auto_params()?;
        for (index, row) in rows.iter_mut().enumerate() {
            if let Some(value) = params.int(index) {
                row.value = unit_f32(f64::from(value));
            } else if let Some(value) = params.float(index) {
                row.value = unit_f32(value);
            } else if let Some(value) = params.bool(index) {
                row.value = f32::from(value);
            }
        }
        output = Some(levels_output_histogram(histogram, &params));
        controller.set_effect_params(params)
    });
    if updated && let Some(output) = output {
        dialog.set_error(Default::default());
        dialog.set_output_histogram(histogram_image(&output));
        dialog.set_rows(ModelRc::new(VecModel::from(rows)));
    }
}

// The dialog owns its source through the two preview callbacks until close.
fn bind_edits(ui: &AppWindow, state: &SharedController, histogram: Option<RgbHistogram>) {
    let dialog = ui.global::<EffectDialogState>();
    let histogram = histogram.map(Rc::new);
    dialog.set_has_histogram(histogram.is_some());
    if let Some(source) = histogram.clone() {
        // Default Levels is the identity, so the initial images share storage.
        let image = histogram_image(&source);
        dialog.set_input_histogram(image.clone());
        dialog.set_output_histogram(image);
        let (weak, controller) = (ui.as_weak(), state.clone());
        dialog.on_auto(move || {
            if let Some(ui) = weak.upgrade() {
                levels_auto(&ui, &controller, &source);
            }
        });
    }
    let (weak, controller) = (ui.as_weak(), state.clone());
    dialog.on_edit_param(move |index, input| {
        if let (Some(ui), Ok(index)) = (weak.upgrade(), usize::try_from(index)) {
            edit(&ui, &controller, index, input, histogram.as_deref());
        }
    });
}

fn close(ui: &AppWindow) {
    let dialog = ui.global::<EffectDialogState>();
    dialog.set_open_dialog(false);
    dialog.set_error(Default::default());
    dialog.on_edit_param(|_, _| {});
    dialog.on_auto(|| {});
    dialog.set_has_histogram(false);
    dialog.set_input_histogram(Image::default());
    dialog.set_output_histogram(Image::default());
}

/// Binds the effect entry point and the modal preview lifecycle.
pub(super) fn bind(ui: &AppWindow, state: SharedController, text: &Localizer) {
    let dialog = ui.global::<EffectDialogState>();
    ui.set_effect_ids(crate::EffectIds {
        auto_level: "adjust.auto-level".into(),
        black_and_white: "adjust.black-and-white".into(),
        brightness_contrast: "adjust.brightness-contrast".into(),
        curves: "adjust.curves".into(),
        exposure: "adjust.exposure".into(),
        highlights_shadows: "adjust.highlights-shadows".into(),
        temperature_tint: "adjust.temperature-tint".into(),
        hue_saturation: "adjust.hue-saturation".into(),
        invert_alpha: "adjust.invert-alpha".into(),
        invert_colors: "adjust.invert-colors".into(),
        levels: "adjust.levels".into(),
        posterize: "adjust.posterize".into(),
        sepia: "adjust.sepia".into(),
        bokeh_blur: "blur.bokeh".into(),
        fragment: "blur.fragment".into(),
        gaussian_blur: "blur.gaussian".into(),
        median: "blur.median".into(),
        motion_blur: "blur.motion".into(),
        radial_blur: "blur.radial".into(),
        sketch_blur: "blur.sketch".into(),
        square_blur: "blur.square".into(),
        surface_blur: "blur.surface".into(),
        zoom_blur: "blur.zoom".into(),
        pixelate: "distort.pixelate".into(),
        add_noise: "noise.add".into(),
        reduce_noise: "noise.reduce_noise".into(),
        sharpen: "photo.sharpen".into(),
        emboss: "stylize.emboss".into(),
        outline: "stylize.outline".into(),
        relief: "stylize.relief".into(),
    });
    curve_editor::bind(ui, state.clone());
    dialog.set_curve_label(text.text("effect_curve_editor").into());
    let (weak, controller, words) = (ui.as_weak(), state.clone(), text.clone());
    dialog.on_open(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_modal_visible() || !ui.get_has_document() {
            return;
        }
        if id == "adjust.auto-level" {
            run(&ui, &controller, |c| c.auto_level().map(|_| ()));
            return;
        }
        let Some(effect) = registry().find(|e| e.id().0 == id.as_str()) else {
            return;
        };
        let schema = effect.schema();
        let mut histogram = None;
        let started = run(&ui, &controller, |c| {
            c.begin_effect(effect, defaults(schema))?;
            if id == "adjust.levels" {
                histogram = Some(c.effect_histogram().inspect_err(|_| c.cancel_effect())?);
            }
            if schema.is_empty() {
                apply_without_dialog(c)?;
            }
            Ok(())
        });
        if !started || schema.is_empty() {
            return;
        }
        ui.invoke_clear_navigation_state();
        let dialog = ui.global::<EffectDialogState>();
        dialog.set_error(Default::default());
        dialog.set_title(words.text(title_key(&id)).into());
        dialog.set_has_auto(id == "adjust.levels");
        dialog.set_effect_id(id);
        let rows = schema
            .iter()
            .map(|spec| row(spec, &words))
            .collect::<Vec<_>>();
        dialog.set_has_curves(rows.iter().any(|r| r.kind == EffectParamKind::Curve));
        dialog.set_rows(ModelRc::new(VecModel::from(rows)));
        curve_editor::refresh(&dialog);
        bind_edits(&ui, &controller, histogram);
        dialog.set_open_dialog(true);
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    dialog.on_apply(move || {
        if let Some(ui) = weak.upgrade()
            && ui.global::<EffectDialogState>().get_open_dialog()
        {
            apply_dialog(&ui, &controller);
        }
    });
    let weak = ui.as_weak();
    dialog.on_cancel(move || {
        if let Some(ui) = weak.upgrade()
            && ui.global::<EffectDialogState>().get_open_dialog()
        {
            close(&ui);
            run(&ui, &state, |c| {
                c.cancel_effect();
                Ok(())
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localization::REQUIRED_KEYS;

    #[test]
    fn decimal_and_boolean_controls_respect_the_schema() {
        let text = Localizer::new(&crate::localization::select_preferred(["en-US"]));
        let decimal = ParamSpec {
            id: "radius",
            kind: ParamKind::Float {
                min: 0.25,
                max: 2.,
                default: 1.,
                step: 0.25,
            },
        };
        let mut control = row(&decimal, &text);
        assert_eq!(control.kind, EffectParamKind::Decimal);
        assert_eq!(
            (
                control.minimum,
                control.maximum,
                control.value,
                control.step
            ),
            (0.25, 2., 1., 0.25)
        );
        control.value = 1.21;
        assert_eq!(value(decimal.kind, &control), Some(ParamValue::Float(1.25)));
        control.value = 2.1;
        assert_eq!(value(decimal.kind, &control), None);
        let toggle = ParamSpec {
            id: "gamma",
            kind: ParamKind::Bool { default: true },
        };
        let mut control = row(&toggle, &text);
        assert_eq!(control.kind, EffectParamKind::Boolean);
        assert_eq!(control.value, 1.);
        control.value = 0.;
        assert_eq!(value(toggle.kind, &control), Some(ParamValue::Bool(false)));
        control.value = 2.;
        assert_eq!(value(toggle.kind, &control), None);
    }

    #[test]
    fn curves_round_trip_through_their_own_control() {
        let text = Localizer::new(&crate::localization::select_preferred(["en-US"]));
        let curve = ParamSpec {
            id: "luminosity",
            kind: ParamKind::Curve {
                default: hoshi_core::effects::CurvePoints::IDENTITY,
            },
        };
        let control = row(&curve, &text);
        assert_eq!(control.kind, EffectParamKind::Curve);
        assert_eq!(
            value(curve.kind, &control),
            Some(ParamValue::Curve(
                hoshi_core::effects::CurvePoints::IDENTITY
            ))
        );
        assert!(registry().any(|effect| effect.id().0 == "adjust.curves"));
    }

    #[test]
    fn all_dialog_strings_are_required() {
        for effect in registry().filter(|e| !e.schema().is_empty()) {
            assert!(
                REQUIRED_KEYS.contains(&title_key(effect.id().0)),
                "{:?}",
                effect.id()
            );
            for spec in effect.schema() {
                assert!(REQUIRED_KEYS.contains(&param_key(spec.id)), "{}", spec.id);
                if let ParamKind::Choice { options, .. } = spec.kind {
                    for option in options {
                        assert!(
                            REQUIRED_KEYS.contains(&option_key(spec.id, option)),
                            "{option}"
                        );
                    }
                }
            }
        }
    }
}
