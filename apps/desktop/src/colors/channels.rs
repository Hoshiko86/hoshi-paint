use super::{sync_in_window, synchronize, update_colors};
use crate::{AppWindow, ColorPickerWindow, SharedController, localization::Localizer};
use hoshi_controller::{
    Color,
    color::{self, Hsv},
    convert,
};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

pub(super) fn bind_channels(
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

pub(super) fn bind_hex(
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

pub(super) fn swatch_hex(value: Color) -> String {
    if value.a == 255 {
        format!("#{:02X}{:02X}{:02X}", value.r, value.g, value.b)
    } else {
        color::format_hex(value)
    }
}
