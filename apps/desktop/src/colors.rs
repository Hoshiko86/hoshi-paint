use crate::{
    AppWindow, ColorPickerWindow, SharedController, color_wheel::narrow_f32,
    localization::Localizer, refresh, screen_pick::PickResult, update, workspace::WorkspaceError,
};
use hoshi_controller::{
    Color, ColorState,
    color::{self, Hsv},
    convert,
};
use slint::ComponentHandle;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::TryRecvError,
    time::Duration,
};

/// Applies a color edit using the same refresh and error handling as controller edits.
pub(super) fn update_colors(
    main: &slint::Weak<AppWindow>,
    state: &SharedController,
    finish_gesture: bool,
    edit: impl FnOnce(&mut ColorState),
) {
    let Some(ui) = main.upgrade() else { return };
    if ui.get_modal_visible() {
        return;
    }
    let result = (|| {
        let mut workspace = state.borrow_mut();
        if finish_gesture && let Some(active) = workspace.active_mut() {
            active.pointer_up()?;
        }
        let mut colors = workspace.colors();
        edit(&mut colors);
        workspace.set_colors(colors)
    })();
    // Release the mutable borrow before refresh synchronizes the color controls.
    match result {
        Ok(()) => update(main, state, |_| Ok(())),
        Err(WorkspaceError::Controller(error)) => update(main, state, |_| Err(error)),
        Err(error) => {
            let message = crate::error_text::workspace(state.borrow().text(), &error);
            ui.set_status(message.into());
        }
    }
}

fn synchronize(picker: &ColorPickerWindow, value: Color, override_hsv: Option<Hsv>) {
    let mut hsv = override_hsv.unwrap_or_else(|| color::color_to_hsv(value));
    if override_hsv.is_none() {
        if hsv.saturation == 0.0 {
            hsv.hue = picker.get_hue().into();
        }
        if hsv.value == 0.0 {
            hsv.saturation = picker.get_saturation().into();
        }
    }
    if let Some(image) = wheel_image(
        &picker.get_wheel_image(),
        picker.get_brightness(),
        narrow_f32(hsv.value),
        picker.get_wheel_size(),
    ) {
        picker.set_wheel_image(image);
    }
    let (x, y) = crate::color_wheel::marker(hsv.hue, hsv.saturation, 1.0);
    picker.set_wheel_marker_x(narrow_f32(x));
    picker.set_wheel_marker_y(narrow_f32(y));
    picker.set_red(value.r.into());
    picker.set_green(value.g.into());
    picker.set_blue(value.b.into());
    picker.set_alpha(value.a.into());
    picker.set_hue(narrow_f32(hsv.hue));
    picker.set_saturation(narrow_f32(hsv.saturation));
    picker.set_brightness(narrow_f32(hsv.value));
    picker.set_hex_value(color::format_hex(value).into());
    picker.set_current_description(describe_swatch(value, None).into());
    picker.set_current_color(slint::Color::from_argb_u8(
        value.a, value.r, value.g, value.b,
    ));
}

// Each host caches its own image at min(displayed size, 256). Color and alpha
// changes that preserve V do not invalidate the wheel.
fn wheel_image(
    previous: &slint::Image,
    old_value: f32,
    value: f32,
    displayed: f32,
) -> Option<slint::Image> {
    let size = convert::saturating_u32(f64::from(displayed.clamp(0.0, 256.0).ceil()));
    if size == 0 || (previous.size().width == size && old_value == value) {
        return None;
    }
    Some(slint::Image::from_rgba8(crate::color_wheel::render(
        size,
        value.into(),
    )))
}

fn bind_wheel(ui: &AppWindow, picker: &ColorPickerWindow) {
    let weak = picker.as_weak();
    picker.on_pick_wheel(move |x, y, size| {
        if !x.is_finite() || !y.is_finite() || !size.is_finite() || size <= 0.0 {
            return;
        }
        if let Some(p) = weak.upgrade() {
            let (hue, saturation) =
                crate::color_wheel::hue_saturation_at(x.into(), y.into(), size.into());
            // Hue is undefined at the center: preserve the editor's hue there.
            let hue = if saturation == 0.0 {
                p.get_hue()
            } else {
                narrow_f32(hue)
            };
            p.invoke_set_hsv(hue, narrow_f32(saturation), p.get_brightness());
        }
    });
    let weak = picker.as_weak();
    ui.on_pick_color_wheel(move |x, y, size| {
        if let Some(p) = weak.upgrade() {
            p.invoke_pick_wheel(x, y, size);
        }
    });
    let (weak, main) = (picker.as_weak(), ui.as_weak());
    picker.on_wheel_size_changed(move |_| {
        if let Some(p) = weak.upgrade() {
            if let Some(image) = wheel_image(
                &p.get_wheel_image(),
                p.get_brightness(),
                p.get_brightness(),
                p.get_wheel_size(),
            ) {
                p.set_wheel_image(image);
            }
            if let Some(ui) = main.upgrade() {
                sync_in_window(&ui, &p);
            }
        }
    });
    let (weak, main) = (picker.as_weak(), ui.as_weak());
    ui.on_color_wheel_size_changed(move |_| {
        if let (Some(p), Some(ui)) = (weak.upgrade(), main.upgrade()) {
            sync_in_window(&ui, &p);
        }
    });
}

fn resize_picker(picker: &ColorPickerWindow) {
    let position = picker.window().position();
    picker.window().set_size(slint::LogicalSize::new(
        picker.get_preferred_panel_width(),
        picker.get_preferred_panel_height(),
    ));
    picker.window().set_position(position);
}

fn bind_expansion(ui: &AppWindow, picker: &ColorPickerWindow) {
    let (main, colors) = (ui.as_weak(), picker.as_weak());
    picker.on_set_expanded(move |expanded| {
        if let (Some(ui), Some(picker)) = (main.upgrade(), colors.upgrade()) {
            if picker.get_expanded() == expanded {
                return;
            }
            picker.set_expanded(expanded);
            ui.set_colors_expanded(expanded);
            ui.invoke_layout_panels();
            if ui.get_in_window_panels() {
                let mut rect = ui.get_colors_float();
                if rect.width > 0.0 {
                    rect.width = picker.get_preferred_panel_width();
                    rect.height = picker.get_preferred_panel_height();
                    ui.set_colors_float(rect);
                }
            } else {
                resize_picker(&picker);
            }
        }
    });
    let colors = picker.as_weak();
    ui.on_set_colors_expanded(move |expanded| {
        if let Some(picker) = colors.upgrade() {
            picker.invoke_set_expanded(expanded);
        }
    });
}

pub(super) fn bind_picker(
    ui: &AppWindow,
    controller: SharedController,
    palette_root: Option<std::path::PathBuf>,
    text: &Localizer,
) -> Result<Rc<ColorPickerWindow>, slint::PlatformError> {
    let picker = Rc::new(ColorPickerWindow::new()?);
    crate::panel_windows::bind_chrome!(picker);
    bind_wheel(ui, &picker);
    bind_expansion(ui, &picker);
    let initial = controller.borrow().colors();
    let original = Rc::new(Cell::new(initial.selected()));
    let originals = Rc::new(Cell::new([initial.primary, initial.secondary]));
    bind_restore(ui, &picker, &original);
    bind_slots(ui, &picker, &controller, &original, &originals);
    bind_swap_reset(ui, &picker, &controller);
    bind_edits(ui, &picker);
    let request = Rc::new(RefCell::new(None::<crate::screen_pick::ScreenPick>));
    let timer = Rc::new(slint::Timer::default());
    bind_visibility(ui, &picker, &controller, &original);
    bind_color_sync(ui, &picker);
    bind_show_colors(ui, &picker, &controller, &original, &originals);
    bind_channels(ui, &picker, &controller, &request, &timer);
    bind_hex(ui, &picker, &controller, &request, &timer, text);
    bind_screen_pick(ui, &picker, &controller, &request, &timer, text);
    bind_picker_close(ui, &picker, &request, &timer);
    crate::color_library::bind(ui, &picker, controller.clone(), palette_root, text);
    Ok(picker)
}

fn bind_restore(ui: &AppWindow, picker: &ColorPickerWindow, original: &Rc<Cell<Color>>) {
    let (weak, reference) = (picker.as_weak(), original.clone());
    picker.on_restore_original(move || {
        if let Some(picker) = weak.upgrade() {
            let color = reference.get();
            picker.invoke_set_rgba(
                color.r.into(),
                color.g.into(),
                color.b.into(),
                color.a.into(),
            );
        }
    });
    let weak = picker.as_weak();
    ui.on_restore_original_color(move || {
        if let Some(picker) = weak.upgrade() {
            picker.invoke_restore_original();
        }
    });
}

fn bind_slots(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    original: &Rc<Cell<Color>>,
    originals: &Rc<Cell<[Color; 2]>>,
) {
    let (main, colors, state, reference) = (
        ui.as_weak(),
        picker.as_weak(),
        controller.clone(),
        original.clone(),
    );
    let baselines = originals.clone();
    ui.on_select_color_slot(move |target| {
        if let (Some(ui), Some(picker)) = (main.upgrade(), colors.upgrade()) {
            let target = if target == 1 {
                hoshi_controller::ColorSlot::Secondary
            } else {
                hoshi_controller::ColorSlot::Primary
            };
            let mut workspace_colors = state.borrow().colors();
            if workspace_colors.slot == target || ui.get_screen_picking() {
                return;
            }
            workspace_colors.slot = target;
            if state.borrow_mut().set_colors(workspace_colors).is_err() {
                return;
            }
            picker.set_color_slot(if target == hoshi_controller::ColorSlot::Primary {
                0
            } else {
                1
            });
            let current = workspace_colors.selected();
            let baseline = baselines.get()[if target == hoshi_controller::ColorSlot::Primary {
                0
            } else {
                1
            }];
            begin_comparison(&ui, &picker, &reference, baseline);
            synchronize(&picker, current, None);
            sync_in_window(&ui, &picker);
            refresh(&ui, &state.borrow());
        }
    });
    let main = ui.as_weak();
    picker.on_select_color_slot(move |target| {
        if let Some(ui) = main.upgrade() {
            ui.invoke_select_color_slot(target);
        }
    });
}

fn bind_swap_reset(ui: &AppWindow, picker: &ColorPickerWindow, controller: &SharedController) {
    for swap in [true, false] {
        let (main, state) = (ui.as_weak(), controller.clone());
        let action = move || {
            if let Some(ui) = main.upgrade() {
                if ui.get_screen_picking() {
                    return;
                }
                update_colors(&ui.as_weak(), &state, true, |colors| {
                    *colors = if swap {
                        colors.swapped()
                    } else {
                        ColorState {
                            slot: colors.slot,
                            ..ColorState::default()
                        }
                    };
                });
            }
        };
        if swap {
            ui.on_swap_colors(action);
        } else {
            ui.on_reset_colors(action);
        }
    }
    let main = ui.as_weak();
    picker.on_swap_colors(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_swap_colors();
        }
    });
    let main = ui.as_weak();
    picker.on_reset_colors(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_reset_colors();
        }
    });
}

fn bind_edits(ui: &AppWindow, picker: &ColorPickerWindow) {
    // Both hosts edit the same controller and use the same panel component.
    let weak = picker.as_weak();
    ui.on_edit_rgba(move |r, g, b, a| {
        if let Some(p) = weak.upgrade() {
            p.invoke_set_rgba(r, g, b, a);
        }
    });
    let weak = picker.as_weak();
    ui.on_edit_hsv(move |h, s, v| {
        if let Some(p) = weak.upgrade() {
            p.invoke_set_hsv(h, s, v);
        }
    });
    let weak = picker.as_weak();
    ui.on_edit_hex(move |text| {
        if let Some(p) = weak.upgrade() {
            p.invoke_set_hex(text);
        }
    });
}

fn bind_visibility(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    original: &Cell<Color>,
) {
    let weak = picker.as_weak();
    ui.on_close_colors(move || {
        if let Some(p) = weak.upgrade() {
            p.invoke_close_picker();
        }
    });
    let colors = picker.as_weak();
    let main = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_history();
        }
        if let Some(p) = colors.upgrade() {
            p.invoke_close_picker();
        }
        slint::CloseRequestResponse::HideWindow
    });
    synchronize(picker, controller.borrow().colors().selected(), None);
    let has_active_shape = controller
        .borrow()
        .active()
        .is_some_and(|active| active.document().active_shape().is_some());
    picker.set_has_active_shape(has_active_shape);
    begin_comparison(ui, picker, original, original.get());
    let weak = picker.as_weak();
    ui.on_hide_colors(move || {
        if let Some(p) = weak.upgrade() {
            p.invoke_close_picker();
        }
    });
}

fn bind_color_sync(ui: &AppWindow, picker: &ColorPickerWindow) {
    let weak = picker.as_weak();
    let main = ui.as_weak();
    ui.on_sync_color(move |r, g, b, a, active| {
        if let Some(picker) = weak.upgrade() {
            picker.set_has_active_shape(active);
            if let Some(ui) = main.upgrade() {
                picker.set_color_slot(ui.get_color_slot());
                picker.set_workspace_primary(ui.get_workspace_primary());
                picker.set_workspace_secondary(ui.get_workspace_secondary());
                picker.set_primary_description(ui.get_workspace_primary_description());
                picker.set_secondary_description(ui.get_workspace_secondary_description());
            }
            // Geometry/viewport updates do not change the color controls. Avoid
            // HSV conversion, image/property syncing and layout invalidation on
            // every resize event when the selected color is unchanged.
            if (
                picker.get_red(),
                picker.get_green(),
                picker.get_blue(),
                picker.get_alpha(),
            ) == (r, g, b, a)
                && picker.get_wheel_image().size().width != 0
            {
                return;
            }
            // Alpha-only edits leave the wheel and exact HSV controls unchanged.
            let same_rgb = (picker.get_red(), picker.get_green(), picker.get_blue()) == (r, g, b);
            let hsv = same_rgb.then(|| Hsv {
                hue: picker.get_hue().into(),
                saturation: picker.get_saturation().into(),
                value: picker.get_brightness().into(),
            });
            // Sync keeps the low byte of each channel, even for out-of-range inputs.
            let [r, g, b, a] = [r, g, b, a].map(|channel| convert::channel_u8(channel & 0xff));
            synchronize(&picker, Color::rgba(r, g, b, a), hsv);
            if let Some(ui) = main.upgrade() {
                sync_in_window(&ui, &picker);
            }
        }
    });
}

fn bind_show_colors(
    ui: &AppWindow,
    picker: &Rc<ColorPickerWindow>,
    controller: &SharedController,
    original: &Rc<Cell<Color>>,
    originals: &Rc<Cell<[Color; 2]>>,
) {
    let (colors, main, state) = (picker.clone(), ui.as_weak(), controller.clone());
    let reference = original.clone();
    let baselines = originals.clone();
    ui.on_show_colors(move || {
        if let Some(ui) = main.upgrade() {
            if ui.get_modal_visible() {
                return;
            }
            ui.invoke_refresh_palette_library();
            if !ui.get_colors_visible() {
                let workspace_colors = state.borrow().colors();
                baselines.set([workspace_colors.primary, workspace_colors.secondary]);
                begin_comparison(&ui, &colors, &reference, workspace_colors.selected());
            }
            // Switching to our color window must preserve the editable preview,
            // even if native pointer release/capture has not settled yet.
            {
                // A drag that cannot finish keeps the color window closed.
                if state.borrow_mut().active_mut().is_some_and(|active| {
                    active.pointer_up().is_err() || active.set_aspect_lock(false).is_err()
                }) {
                    return;
                }
            }
            refresh(&ui, &state.borrow());
            ui.set_colors_visible(true);
            if !ui.get_in_window_panels() {
                match colors.show() {
                    Ok(()) => crate::panel_windows::attach(colors.window(), ui.window()),
                    Err(error) => {
                        ui.set_colors_visible(false);
                        eprintln!("show color picker: {error}");
                    }
                }
            }
        }
    });
}

fn bind_channels(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    request: &Rc<RefCell<Option<crate::screen_pick::ScreenPick>>>,
    timer: &Rc<slint::Timer>,
) {
    let (main, colors, state) = (ui.as_weak(), picker.as_weak(), controller.clone());
    let (pending, polling) = (request.clone(), timer.clone());
    picker.on_set_rgba(move |r, g, b, a| {
        pending.borrow_mut().take();
        polling.stop();
        if let Some(p) = colors.upgrade() {
            p.set_screen_picking(false);
        }
        let value = Color::rgba(
            convert::channel_u8(r),
            convert::channel_u8(g),
            convert::channel_u8(b),
            convert::channel_u8(a),
        );
        update_colors(&main, &state, true, |colors| colors.set_selected(value));
        if let Some(picker) = colors.upgrade() {
            picker.set_error("".into());
            if let Some(ui) = main.upgrade() {
                sync_in_window(&ui, &picker);
            }
        }
    });
    let (main, colors, state) = (ui.as_weak(), picker.as_weak(), controller.clone());
    let (pending, polling) = (request.clone(), timer.clone());
    picker.on_set_hsv(move |h, s, v| {
        pending.borrow_mut().take();
        polling.stop();
        if let Some(p) = colors.upgrade() {
            p.set_screen_picking(false);
        }
        if !h.is_finite() || !s.is_finite() || !v.is_finite() {
            return;
        }
        let hsv = Hsv {
            hue: f64::from(h.clamp(0.0, 360.0)),
            saturation: f64::from(s.clamp(0.0, 100.0)),
            value: f64::from(v.clamp(0.0, 100.0)),
        };
        let alpha = state.borrow().colors().selected().a;
        if let Ok(value) = color::color_from_hsv(hsv.hue, hsv.saturation, hsv.value, alpha) {
            // Keep exact HSV through the RGB-based refresh: hue/saturation edits
            // must not redraw the wheel merely because RGB quantizes the value.
            if let Some(picker) = colors.upgrade() {
                synchronize(&picker, value, Some(hsv));
            }
            update_colors(&main, &state, true, |colors| colors.set_selected(value));
            if let Some(picker) = colors.upgrade() {
                synchronize(&picker, value, Some(hsv));
                picker.set_error("".into());
                if let Some(ui) = main.upgrade() {
                    sync_in_window(&ui, &picker);
                }
            }
        }
    });
}

fn bind_hex(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    request: &Rc<RefCell<Option<crate::screen_pick::ScreenPick>>>,
    timer: &Rc<slint::Timer>,
    text: &Localizer,
) {
    let (main, colors, state) = (ui.as_weak(), picker.as_weak(), controller.clone());
    let (pending, polling) = (request.clone(), timer.clone());
    let words = text.clone();
    picker.on_set_hex(move |text| {
        pending.borrow_mut().take();
        polling.stop();
        if let Some(p) = colors.upgrade() {
            p.set_screen_picking(false);
        }
        match color::parse_hex(&text) {
            Ok(value) => {
                update_colors(&main, &state, true, |colors| colors.set_selected(value));
                if let Some(p) = colors.upgrade() {
                    p.set_error("".into());
                    if let Some(ui) = main.upgrade() {
                        sync_in_window(&ui, &p);
                    }
                }
            }
            Err(_) => {
                if let Some(p) = colors.upgrade() {
                    p.set_error(words.text("color_error_hex").into());
                    if let Some(ui) = main.upgrade() {
                        sync_in_window(&ui, &p);
                    }
                }
            }
        }
    });
}

fn bind_screen_pick(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    request: &Rc<RefCell<Option<crate::screen_pick::ScreenPick>>>,
    timer: &Rc<slint::Timer>,
    text: &Localizer,
) {
    // Retain the request and polling timer with the picker callbacks.
    let (main, colors, state) = (ui.as_weak(), picker.as_weak(), controller.clone());
    let (pending, polling) = (request.clone(), timer.clone());
    let words = text.clone();
    ui.on_pick_screen(move || {
        if pending.borrow().is_some() {
            return;
        }
        let Some(ui) = main.upgrade() else { return };
        if ui.get_modal_visible() {
            return;
        }
        if !ui.get_colors_visible() {
            ui.invoke_show_colors();
        }
        // Finish the pointer gesture before the system picker takes activation.
        update(&main, &state, |c| c.pointer_up());
        if let Some(picker) = colors.upgrade() {
            picker.set_error(words.text("screen_pick_prompt").into());
            picker.set_screen_picking(true);
            sync_in_window(&ui, &picker);
        }
        *pending.borrow_mut() = Some(crate::screen_pick::start());
        let (pending, main, colors, state, words) = (
            pending.clone(),
            main.clone(),
            colors.clone(),
            state.clone(),
            words.clone(),
        );
        let timer = Rc::downgrade(&polling);
        polling.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(30),
            move || {
                let result = {
                    let borrowed = pending.borrow();
                    let Some(request) = borrowed.as_ref() else {
                        return;
                    };
                    match request.receiver.try_recv() {
                        Ok(value) => ScreenPickOutcome::Sampled(value),
                        Err(TryRecvError::Empty) => return,
                        Err(TryRecvError::Disconnected) => ScreenPickOutcome::Closed,
                    }
                };
                pending.borrow_mut().take();
                if let Some(timer) = timer.upgrade() {
                    timer.stop();
                }
                finish_screen_pick(&main, &state, &colors, result, &words);
            },
        );
    });
}

fn bind_picker_close(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    request: &Rc<RefCell<Option<crate::screen_pick::ScreenPick>>>,
    timer: &Rc<slint::Timer>,
) {
    let colors = picker.as_weak();
    let weak = picker.as_weak();
    picker.window().on_close_requested(move || {
        if let Some(p) = weak.upgrade() {
            p.invoke_close_picker();
        }
        slint::CloseRequestResponse::HideWindow
    });
    let main = ui.as_weak();
    let (request, timer) = (request.clone(), timer.clone());
    picker.on_close_picker(move || {
        if let Some(ui) = main.upgrade() {
            ui.set_colors_visible(false);
            ui.set_screen_picking(false);
        }
        request.borrow_mut().take();
        timer.stop();
        if let Some(p) = colors.upgrade() {
            p.set_screen_picking(false);
            p.set_error("".into());
            let _ = p.hide();
        }
    });
}

/// What ends a screen pick: the sampler's result, or its worker vanished.
enum ScreenPickOutcome {
    Sampled(PickResult),
    Closed,
}

fn finish_screen_pick(
    main: &slint::Weak<AppWindow>,
    state: &SharedController,
    colors: &slint::Weak<ColorPickerWindow>,
    outcome: ScreenPickOutcome,
    text: &Localizer,
) {
    if let Some(picker) = colors.upgrade() {
        picker.set_screen_picking(false);
        let result = match outcome {
            ScreenPickOutcome::Sampled(result) => result,
            ScreenPickOutcome::Closed => {
                picker.set_error(text.text("screen_pick_error_closed").into());
                if let Some(ui) = main.upgrade() {
                    sync_in_window(&ui, &picker);
                }
                return;
            }
        };
        match result {
            Ok(Some(value)) => {
                update_colors(main, state, false, |colors| colors.set_selected(value));
                picker.set_error("".into());
            }
            Ok(None) => picker.set_error("".into()),
            Err(error) => {
                picker.set_error(crate::error_text::screen_pick(text, &error).into());
            }
        }
        if let Some(ui) = main.upgrade() {
            sync_in_window(&ui, &picker);
        }
    }
}

fn swatch_hex(value: Color) -> String {
    if value.a == 255 {
        format!("#{:02X}{:02X}{:02X}", value.r, value.g, value.b)
    } else {
        color::format_hex(value)
    }
}

pub(super) fn describe_swatch(value: Color, name: Option<&str>) -> String {
    let hsv = color::color_to_hsv(value);
    let heading = name
        .filter(|name| !name.is_empty())
        .map(|name| format!("{name}\n"))
        .unwrap_or_default();
    format!(
        "{heading}Hex: {}\nRGB: {}, {}, {}\nHSV: {:.0}°, {:.0}%, {:.0}%",
        swatch_hex(value),
        value.r,
        value.g,
        value.b,
        hsv.hue,
        hsv.saturation,
        hsv.value
    )
}

fn begin_comparison(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    original: &Cell<Color>,
    value: Color,
) {
    original.set(value);
    // A new comparison also discards any hex draft that was never accepted.
    synchronize(picker, value, None);
    picker.set_error("".into());
    picker.set_original_color(slint::Color::from_argb_u8(
        value.a, value.r, value.g, value.b,
    ));
    picker.set_original_description(describe_swatch(value, None).into());
    sync_in_window(ui, picker);
}

fn sync_in_window(ui: &AppWindow, picker: &ColorPickerWindow) {
    ui.set_color_original(picker.get_original_color());
    ui.set_color_original_description(picker.get_original_description());
    ui.set_color_current_description(picker.get_current_description());
    ui.set_color_r(picker.get_red());
    ui.set_color_g(picker.get_green());
    ui.set_color_b(picker.get_blue());
    ui.set_color_a(picker.get_alpha());
    ui.set_color_h(picker.get_hue());
    ui.set_color_s(picker.get_saturation());
    ui.set_color_hex(picker.get_hex_value());
    ui.set_color_error(picker.get_error());
    if let Some(image) = wheel_image(
        &ui.get_color_wheel_image(),
        ui.get_color_v(),
        picker.get_brightness(),
        ui.get_color_wheel_size(),
    ) {
        ui.set_color_wheel_image(image);
    }
    ui.set_color_v(picker.get_brightness());
    ui.set_color_wheel_marker_x(picker.get_wheel_marker_x());
    ui.set_color_wheel_marker_y(picker.get_wheel_marker_y());
    ui.set_screen_picking(picker.get_screen_picking());
}

/// Tooltip data for a workspace color swatch; the swatch's label heads it.
pub(super) fn describe_workspace_color(value: Color) -> String {
    describe_swatch(value, hoshi_controller::named_colors::name_for(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_edited_with_no_tab_are_used_by_the_next_document() {
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state, picker) = crate::create_app_with_colors().unwrap();
        let id = state.borrow().active_id().unwrap();
        state.borrow_mut().close_discard(id).unwrap();
        crate::refresh_workspace(&ui, &state);
        assert!(!ui.get_has_document());

        let edited = Color::rgba(12, 34, 56, 255);
        let secondary = state.borrow().colors().secondary;
        ui.invoke_show_colors();
        assert!(ui.get_colors_visible());
        assert!(!picker.get_has_active_shape());
        assert_eq!(
            picker.get_hex_value().as_str(),
            color::format_hex(state.borrow().colors().selected())
        );
        picker.invoke_set_hex("#0C2238".into());
        assert!(state.borrow().tabs().is_empty());
        assert_eq!(state.borrow().colors().primary, edited);
        ui.invoke_swap_colors();
        assert_eq!(state.borrow().colors().secondary, edited);
        assert_eq!(
            ui.get_workspace_secondary(),
            slint::Color::from_rgb_u8(12, 34, 56)
        );

        ui.invoke_show_image_settings(crate::ImageDialog::NewImage);
        ui.invoke_edit_image_setting(crate::ImageField::Width, "4".into());
        ui.invoke_edit_image_setting(crate::ImageField::Height, "4".into());
        ui.set_image_background(2);
        ui.invoke_apply_image_settings();
        let workspace = state.borrow();
        let tab = workspace.active_tab().unwrap();
        let colors = tab.controller.colors();
        assert_eq!((colors.primary, colors.secondary), (secondary, edited));
        assert_eq!(tab.controller.document().sampler(false).pixel(0, 0), edited);
    }

    #[test]
    fn wheel_cache_changes_only_for_value_or_raster_size() {
        let empty = slint::Image::default();
        let initial = wheel_image(&empty, 100.0, 100.0, 50.2).unwrap();
        assert_eq!(initial.size().width, 51);
        assert!(wheel_image(&initial, 100.0, 100.0, 50.9).is_none());
        assert!(wheel_image(&initial, 100.0, 50.0, 50.2).is_some());
        assert!(wheel_image(&initial, 100.0, 100.0, 100.0).is_some());
        let capped = wheel_image(&initial, 100.0, 100.0, 300.0).unwrap();
        assert_eq!(capped.size().width, 256);
        assert!(wheel_image(&capped, 100.0, 100.0, 400.0).is_none());
        assert!(wheel_image(&initial, 100.0, 100.0, 0.0).is_none());
        assert!(wheel_image(&initial, 100.0, 100.0, f32::NAN).is_none());
    }

    #[test]
    fn non_finite_hue_preserves_previous_wheel_image() {
        i_slint_backend_testing::init_no_event_loop();
        let picker = ColorPickerWindow::new().unwrap();
        let value = Color::rgba(255, 0, 0, 255);
        synchronize(&picker, value, None);
        let previous = picker.get_wheel_image();
        for hue in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            synchronize(
                &picker,
                value,
                Some(Hsv {
                    hue,
                    saturation: 100.0,
                    value: 100.0,
                }),
            );
            assert_eq!(picker.get_wheel_image(), previous);
        }
    }

    #[test]
    fn swatch_description_contains_exact_channels_hsv_and_optional_palette_name() {
        let red = Color::rgba(255, 0, 0, 255);
        let unnamed = describe_swatch(red, None);
        assert_eq!(unnamed, "Hex: #FF0000\nRGB: 255, 0, 0\nHSV: 0°, 100%, 100%");
        assert_eq!(describe_swatch(red, Some("Red")), format!("Red\n{unnamed}"));
        assert_eq!(describe_swatch(red, Some("")), unnamed);
        assert!(describe_swatch(Color::rgba(0, 0, 0, 128), None).contains("Hex: #00000080"));
    }

    #[test]
    fn screen_result_recolors_preview_and_cancel_or_failure_preserves_it() {
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state, picker) = crate::create_app_with_colors().unwrap();
        let english = Localizer::new(&crate::localization::select_preferred(["en-US"]));
        ui.invoke_pointer_down(40.0, 40.0);
        ui.invoke_pointer_move(100.0, 100.0);
        ui.invoke_pointer_up(100.0, 100.0);
        let original = state
            .borrow()
            .active()
            .unwrap()
            .document()
            .active_shape()
            .unwrap();
        let selected = Color::rgba(11, 123, 234, 255);
        picker.set_screen_picking(true);
        finish_screen_pick(
            &ui.as_weak(),
            &state,
            &picker.as_weak(),
            ScreenPickOutcome::Sampled(Ok(Some(selected))),
            &english,
        );
        assert_eq!(state.borrow().colors().selected(), selected);
        assert_eq!(
            state.borrow().active().unwrap().composite()[50 * 512 + 50],
            selected
        );
        let shape = state
            .borrow()
            .active()
            .unwrap()
            .document()
            .active_shape()
            .unwrap();
        assert_eq!(
            (shape.x, shape.y, shape.width, shape.height),
            (original.x, original.y, original.width, original.height)
        );
        assert_eq!(state.borrow().active().unwrap().document().undo_len(), 0);
        assert!(!picker.get_screen_picking());
        finish_screen_pick(
            &ui.as_weak(),
            &state,
            &picker.as_weak(),
            ScreenPickOutcome::Sampled(Ok(None)),
            &english,
        );
        assert_eq!(
            state.borrow().active().unwrap().document().active_shape(),
            Some(shape)
        );
        finish_screen_pick(
            &ui.as_weak(),
            &state,
            &picker.as_weak(),
            ScreenPickOutcome::Sampled(Err(crate::screen_pick::ScreenPickError::Denied)),
            &english,
        );
        assert_eq!(
            state.borrow().active().unwrap().document().active_shape(),
            Some(shape)
        );
        assert_eq!(state.borrow().colors().selected(), selected);
        assert_eq!(picker.get_error(), english.text("screen_pick_error_denied"));
        assert_eq!(state.borrow().active().unwrap().document().undo_len(), 0);
        picker.invoke_set_rgba(100, 80, 60, 255);
        assert_eq!(
            state.borrow().active().unwrap().composite()[50 * 512 + 50],
            Color::rgba(100, 80, 60, 255)
        );
        ui.set_in_window_panels(true);
        ui.invoke_show_colors();
        finish_screen_pick(
            &ui.as_weak(),
            &state,
            &picker.as_weak(),
            ScreenPickOutcome::Sampled(Ok(Some(selected))),
            &english,
        );
        ui.invoke_edit_rgba(20, 40, 60, 255);
        assert_eq!(
            state.borrow().active().unwrap().composite()[50 * 512 + 50],
            Color::rgba(20, 40, 60, 255)
        );
        assert_eq!(ui.get_color_r(), 20);
        assert!(
            state
                .borrow()
                .active()
                .unwrap()
                .document()
                .active_shape()
                .is_some()
        );
        assert_eq!(
            state.borrow().active().unwrap().tool(),
            hoshi_controller::Tool::Rectangle
        );
        assert_eq!(state.borrow().active().unwrap().document().undo_len(), 0);
    }
}
