use super::{sync_in_window, update_colors};
use crate::{
    AppWindow, ColorPickerWindow, SharedController,
    color_wheel::{WheelModifiers, constrain, hue_saturation_at, narrow_f32},
};
use hoshi_controller::{ColorSlot, color, convert};
use slint::ComponentHandle;
use std::cell::Cell;

// Each host caches its own image at min(displayed size, 256). Color and alpha
// changes that preserve V do not invalidate the wheel.
pub(super) fn wheel_image(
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

/// Routes both hosts through the same wheel gesture and color update.
pub(super) fn bind_wheel(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
) {
    let (weak, main, state) = (picker.as_weak(), ui.as_weak(), controller.clone());
    let origin = Cell::new((0.0, 0.0));
    picker.on_pick_wheel(move |x, y, size, inactive, control, alt, shift, press| {
        if !x.is_finite() || !y.is_finite() || !size.is_finite() || size <= 0.0 {
            return;
        }
        let Some(p) = weak.upgrade() else { return };
        if press {
            origin.set(if inactive {
                let target = state.borrow().colors().swapped().selected();
                let hsv = color::color_to_hsv(target);
                (hsv.hue, hsv.saturation)
            } else {
                (p.get_hue().into(), p.get_saturation().into())
            });
        }
        let (h0, s0) = origin.get();
        let (h, s) = hue_saturation_at(x.into(), y.into(), size.into());
        let modifiers = WheelModifiers {
            control,
            alt,
            shift,
        };
        let (hue, saturation) = constrain(h, s, h0, s0, modifiers);
        let brightness = p.get_brightness();
        if inactive {
            update_colors(&main, &state, false, |colors| {
                let target = match colors.slot {
                    ColorSlot::Primary => &mut colors.secondary,
                    ColorSlot::Secondary => &mut colors.primary,
                };
                if let Ok(value) =
                    color::color_from_hsv(hue, saturation, brightness.into(), target.a)
                {
                    *target = value;
                }
            });
        } else {
            // A drag through gray retains the last displayed hue.
            let hue = if s == 0.0 && saturation == 0.0 {
                p.get_hue()
            } else {
                narrow_f32(hue)
            };
            p.invoke_set_hsv(hue, narrow_f32(saturation), brightness);
        }
    });
    let weak = picker.as_weak();
    ui.on_pick_color_wheel(move |x, y, size, inactive, control, alt, shift, press| {
        if let Some(p) = weak.upgrade() {
            p.invoke_pick_wheel(x, y, size, inactive, control, alt, shift, press);
        }
    });
    bind_wheel_size(ui, picker);
}

fn bind_wheel_size(ui: &AppWindow, picker: &ColorPickerWindow) {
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

#[cfg(test)]
mod tests {
    use super::{ColorPickerWindow, wheel_image};
    use crate::colors::synchronize;
    use hoshi_controller::{Color, color::Hsv};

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
}
