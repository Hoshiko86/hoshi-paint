//! Dialog drafts do not touch the document until Apply succeeds.
use crate::{
    AppWindow, ImageDialog, ImageField, ImageSettingsState, SharedController,
    localization::Localizer, refresh, update,
};
use hoshi_controller::{Anchor, Color, ControllerError, ImageTransform, Resampling, ResizeOptions};
use hoshi_core::Error as CoreError;
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

/// Why a dialog value or Apply was rejected. Text lives in the catalogs (#119).
#[derive(Clone, Debug, PartialEq)]
enum SettingsError {
    NotPositive,
    FractionalPixels,
    PixelRange,
    ResolutionRange,
    DocumentLimit,
    /// An out-of-range combo-box index; the UI cannot produce one.
    InvalidChoice,
    Apply(ControllerError),
}

/// Catalog keys this module uses. `localization::REQUIRED_KEYS` must list them.
#[cfg(test)]
const KEYS: &[&str] = &[
    "image_error_apply_limits",
    "image_error_invalid_choice",
    "image_error_not_positive",
    "image_error_pixel_range",
    "image_error_resolution_range",
    "image_error_whole_pixels",
    "image_summary",
];

fn describe(text: &Localizer, error: &SettingsError) -> String {
    match error {
        SettingsError::NotPositive => text.text("image_error_not_positive").into(),
        SettingsError::FractionalPixels => text.text("image_error_whole_pixels").into(),
        SettingsError::PixelRange => text.text("image_error_pixel_range").into(),
        SettingsError::ResolutionRange => text.text("image_error_resolution_range").into(),
        SettingsError::DocumentLimit => text.format(
            "error_document_limit",
            &[("max", &crate::workspace::MAX_DOCUMENTS.to_string())],
        ),
        SettingsError::InvalidChoice => text.text("image_error_invalid_choice").into(),
        SettingsError::Apply(
            error @ ControllerError::Core(
                CoreError::MemoryLimit | CoreError::HistoryIo | CoreError::HistoryCorrupt,
            ),
        ) => crate::error_text::controller(text, error),
        SettingsError::Apply(_) => text.text("image_error_apply_limits").into(),
    }
}

/// The dialog being applied; `ImageDialog::Closed` has no Apply.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenDialog {
    NewImage,
    Resize,
    CanvasSize,
}

struct Draft {
    original: (u32, u32),
    size: (u32, u32),
    resolution: f64,
    units: i32,
    ratio: f64,
}
impl Draft {
    fn factor(&self) -> f64 {
        match self.units {
            1 => self.resolution,
            2 => self.resolution / 2.54,
            _ => 1.0,
        }
    }
    fn dimension(&self, value: &str) -> Result<u32, SettingsError> {
        let number = positive(value)?;
        if self.units == 0 && number.fract() != 0.0 {
            return Err(SettingsError::FractionalPixels);
        }
        pixel_count(number * self.factor())
    }
    fn text(&self, pixels: u32) -> slint::SharedString {
        if self.units == 0 {
            pixels.to_string().into()
        } else {
            format!("{:.6}", f64::from(pixels) / self.factor())
                .trim_end_matches('0')
                .trim_end_matches('.')
                .into()
        }
    }
    fn sync(&self, ui: &AppWindow, text: &Localizer) {
        let settings = ui.global::<ImageSettingsState>();
        settings.set_image_width_text(self.text(self.size.0));
        settings.set_image_height_text(self.text(self.size.1));
        let (width, height) = (self.size.0.to_string(), self.size.1.to_string());
        let width_in = format!("{:.3}", f64::from(self.size.0) / self.resolution);
        let height_in = format!("{:.3}", f64::from(self.size.1) / self.resolution);
        settings.set_image_summary(
            text.format(
                "image_summary",
                &[
                    ("width", &width),
                    ("height", &height),
                    ("width_in", &width_in),
                    ("height_in", &height_in),
                ],
            )
            .into(),
        );
    }
}
fn positive(text: &str) -> Result<f64, SettingsError> {
    let value = text
        .trim()
        .parse::<f64>()
        .map_err(|_| SettingsError::NotPositive)?;
    if !value.is_finite() || value <= 0.0 {
        return Err(SettingsError::NotPositive);
    }
    Ok(value)
}
fn pixel_count(value: f64) -> Result<u32, SettingsError> {
    if !value.is_finite() || value < 0.5 || value.round() > f64::from(u32::MAX) {
        return Err(SettingsError::PixelRange);
    }
    Ok(hoshi_controller::convert::saturating_u32(value.round()))
}
fn percent_size(draft: &Draft, text: &str) -> Result<(u32, u32), SettingsError> {
    let scale = positive(text)? / 100.0;
    Ok((
        pixel_count(f64::from(draft.original.0) * scale)?,
        pixel_count(f64::from(draft.original.1) * scale)?,
    ))
}

const DEFAULT_SIZE: (u32, u32) = (512, 512);
const DEFAULT_RESOLUTION: f64 = 96.0;

pub(super) fn bind(ui: &AppWindow, state: SharedController, text: &Localizer) {
    let draft = Rc::new(RefCell::new(Draft {
        original: DEFAULT_SIZE,
        size: DEFAULT_SIZE,
        resolution: DEFAULT_RESOLUTION,
        units: 0,
        ratio: 1.0,
    }));
    let (main, controller, data, words) =
        (ui.as_weak(), state.clone(), draft.clone(), text.clone());
    ui.on_show_image_settings(move |kind| {
        show_image_settings(&main, &controller, &data, &words, kind)
    });
    let settings = ui.global::<ImageSettingsState>();
    let (main, data, words) = (ui.as_weak(), draft.clone(), text.clone());
    settings.on_edit_image_setting(move |which, value| {
        edit_image_setting(&main, &data, &words, which, value)
    });
    let (main, data, words) = (ui.as_weak(), draft.clone(), text.clone());
    settings.on_select_image_units(move |units| select_image_units(&main, &data, &words, units));
    let (main, data) = (ui.as_weak(), draft.clone());
    settings.on_select_image_aspect(move |checked| select_image_aspect(&main, &data, checked));
    let (main, data, words) = (ui.as_weak(), draft.clone(), text.clone());
    settings.on_select_image_percentage(move |percentage| {
        select_image_percentage(&main, &data, &words, percentage)
    });
    let (main, controller, data, words) = (ui.as_weak(), state.clone(), draft, text.clone());
    settings
        .on_apply_image_settings(move || apply_image_settings(&main, &controller, &data, &words));
    let (main, controller) = (ui.as_weak(), state);
    ui.on_image_command(move |command| image_command(&main, &controller, command));
}

fn show_image_settings(
    main: &slint::Weak<AppWindow>,
    controller: &SharedController,
    data: &RefCell<Draft>,
    words: &Localizer,
    kind: ImageDialog,
) {
    if let Some(ui) = main.upgrade() {
        if ui.get_modal_visible()
            || kind == ImageDialog::Closed
            || (kind != ImageDialog::NewImage && !controller.borrow().has_document())
        {
            return;
        }
        {
            // A drag that cannot finish keeps the canvas as it is; the
            // dialog simply does not open.
            if controller.borrow_mut().active_mut().is_some_and(|active| {
                active.pointer_up().is_err() || active.set_aspect_lock(false).is_err()
            }) {
                return;
            }
        }
        ui.invoke_clear_navigation_state();
        let (size, resolution) =
            controller
                .borrow()
                .active()
                .map_or((DEFAULT_SIZE, DEFAULT_RESOLUTION), |active| {
                    let document = active.document();
                    ((document.width(), document.height()), document.resolution())
                });
        *data.borrow_mut() = Draft {
            original: size,
            size,
            resolution,
            units: 0,
            ratio: f64::from(size.0) / f64::from(size.1),
        };
        let settings = ui.global::<ImageSettingsState>();
        settings.set_image_units(0);
        settings.set_image_aspect(kind != ImageDialog::CanvasSize);
        settings.set_image_percentage(false);
        settings.set_image_percent_text("100".into());
        settings.set_image_anchor(4);
        settings.set_image_background(0);
        settings.set_image_resampling(0);
        settings.set_image_gamma_correction(true);
        settings.set_image_resolution_text(resolution.to_string().into());
        settings.set_image_error("".into());
        data.borrow().sync(&ui, words);
        settings.set_image_dialog_kind(kind);
    }
}

fn edit_image_setting(
    main: &slint::Weak<AppWindow>,
    data: &RefCell<Draft>,
    words: &Localizer,
    which: ImageField,
    value: slint::SharedString,
) {
    let Some(ui) = main.upgrade() else {
        return;
    };
    let settings = ui.global::<ImageSettingsState>();
    if settings.get_image_dialog_kind() == ImageDialog::Closed {
        return;
    }
    match which {
        ImageField::Width => settings.set_image_width_text(value.clone()),
        ImageField::Height => settings.set_image_height_text(value.clone()),
        ImageField::Resolution => settings.set_image_resolution_text(value.clone()),
        ImageField::Percent => settings.set_image_percent_text(value.clone()),
    }
    let mut d = data.borrow_mut();
    let result = (|| -> Result<(), SettingsError> {
        match which {
            ImageField::Width => {
                d.size.0 = d.dimension(&value)?;
                if settings.get_image_aspect() {
                    d.size.1 = pixel_count(f64::from(d.size.0) / d.ratio)?;
                }
            }
            ImageField::Height => {
                d.size.1 = d.dimension(&value)?;
                if settings.get_image_aspect() {
                    d.size.0 = pixel_count(f64::from(d.size.1) * d.ratio)?;
                }
            }
            ImageField::Resolution => {
                let resolution = positive(&value)?;
                if !(1.0..=100_000.0).contains(&resolution) {
                    return Err(SettingsError::ResolutionRange);
                }
                d.resolution = resolution;
            }
            ImageField::Percent => {
                d.size = percent_size(&d, &value)?;
            }
        }
        let width_text = settings.get_image_width_text();
        let height_text = settings.get_image_height_text();
        d.sync(&ui, words);
        // Preserve the user's unfinished formatting/caret in the active field.
        match which {
            ImageField::Width => settings.set_image_width_text(width_text),
            ImageField::Height => settings.set_image_height_text(height_text),
            ImageField::Resolution | ImageField::Percent => {}
        }
        Ok(())
    })();
    settings.set_image_error(
        result
            .err()
            .map(|error| describe(words, &error))
            .unwrap_or_default()
            .into(),
    );
}

fn select_image_units(
    main: &slint::Weak<AppWindow>,
    data: &RefCell<Draft>,
    words: &Localizer,
    units: i32,
) {
    if let Some(ui) = main.upgrade() {
        data.borrow_mut().units = units.clamp(0, 2);
        let settings = ui.global::<ImageSettingsState>();
        settings.set_image_units(units.clamp(0, 2));
        data.borrow().sync(&ui, words);
        settings.set_image_error("".into());
    }
}

fn select_image_aspect(main: &slint::Weak<AppWindow>, data: &RefCell<Draft>, checked: bool) {
    if let Some(ui) = main.upgrade() {
        let mut d = data.borrow_mut();
        d.ratio = f64::from(d.size.0) / f64::from(d.size.1);
        ui.global::<ImageSettingsState>().set_image_aspect(checked);
    }
}

fn select_image_percentage(
    main: &slint::Weak<AppWindow>,
    data: &RefCell<Draft>,
    words: &Localizer,
    percentage: bool,
) {
    if let Some(ui) = main.upgrade() {
        let settings = ui.global::<ImageSettingsState>();
        settings.set_image_percentage(percentage);
        if percentage {
            let result = percent_size(&data.borrow(), &settings.get_image_percent_text());
            match result {
                Ok(size) => data.borrow_mut().size = size,
                Err(e) => {
                    settings.set_image_error(describe(words, &e).into());
                    return;
                }
            }
        }
        data.borrow().sync(&ui, words);
    }
}

fn resampling(ui: &AppWindow) -> Result<Resampling, SettingsError> {
    let settings = ui.global::<ImageSettingsState>();
    Ok(match settings.get_image_resampling() {
        0 => Resampling::Bicubic,
        1 => Resampling::BicubicSmooth,
        2 => Resampling::Bilinear,
        3 => Resampling::BilinearLowQuality,
        4 => Resampling::AdaptiveSharp,
        5 => Resampling::Lanczos,
        6 => Resampling::Fant,
        7 => Resampling::Nearest,
        _ => return Err(SettingsError::InvalidChoice),
    })
}

fn dimensions(
    ui: &AppWindow,
    d: &Draft,
    kind: OpenDialog,
) -> Result<(u32, u32, f64), SettingsError> {
    let settings = ui.global::<ImageSettingsState>();
    let (width, height) = if settings.get_image_percentage() && kind == OpenDialog::Resize {
        percent_size(d, &settings.get_image_percent_text())?
    } else {
        (
            d.dimension(&settings.get_image_width_text())?,
            d.dimension(&settings.get_image_height_text())?,
        )
    };
    let resolution = if kind == OpenDialog::CanvasSize {
        d.resolution
    } else {
        positive(&settings.get_image_resolution_text())?
    };
    Ok((width, height, resolution))
}

fn apply_dialog(
    ui: &AppWindow,
    controller: &SharedController,
    data: &RefCell<Draft>,
    kind: OpenDialog,
) -> Result<(), SettingsError> {
    let settings = ui.global::<ImageSettingsState>();
    let d = data.borrow();
    let (width, height, resolution) = dimensions(ui, &d, kind)?;
    let mut c = controller.borrow_mut();
    let secondary = c.secondary_color();
    let result = match kind {
        OpenDialog::NewImage => {
            if c.tabs().len() >= crate::workspace::MAX_DOCUMENTS {
                return Err(SettingsError::DocumentLimit);
            }
            let background = match settings.get_image_background() {
                0 => Color::rgba(255, 255, 255, 255),
                1 => Color::rgba(0, 0, 0, 0),
                2 => secondary,
                _ => return Err(SettingsError::InvalidChoice),
            };
            c.new_image(width, height, resolution, background)
        }
        OpenDialog::Resize => {
            let method = resampling(ui)?;
            let Some(active) = c.active_mut() else {
                return Ok(());
            };
            active.resize_image(
                width,
                height,
                resolution,
                ResizeOptions {
                    method,
                    gamma_correction: settings.get_image_gamma_correction(),
                },
            )
        }
        OpenDialog::CanvasSize => {
            let anchor = u8::try_from(settings.get_image_anchor())
                .map_err(|_| SettingsError::InvalidChoice)?;
            if anchor > 8 {
                return Err(SettingsError::InvalidChoice);
            }
            let fill = match settings.get_image_background() {
                0 => Color::rgba(0, 0, 0, 0),
                1 => c.colors().primary,
                2 => secondary,
                3 => Color::rgba(255, 255, 255, 255),
                4 => Color::rgba(0, 0, 0, 255),
                _ => return Err(SettingsError::InvalidChoice),
            };
            let Some(active) = c.active_mut() else {
                return Ok(());
            };
            active.resize_canvas(
                width,
                height,
                Anchor {
                    column: anchor % 3,
                    row: anchor / 3,
                },
                fill,
            )
        }
    };
    result.map_err(SettingsError::Apply)?;
    drop(c);
    drop(d);
    ui.invoke_close_image_settings();
    refresh(ui, &controller.borrow());
    Ok(())
}

fn apply_image_settings(
    main: &slint::Weak<AppWindow>,
    controller: &SharedController,
    data: &RefCell<Draft>,
    words: &Localizer,
) {
    let Some(ui) = main.upgrade() else {
        return;
    };
    let settings = ui.global::<ImageSettingsState>();
    let kind = match settings.get_image_dialog_kind() {
        ImageDialog::Closed => return,
        ImageDialog::NewImage => OpenDialog::NewImage,
        ImageDialog::Resize => OpenDialog::Resize,
        ImageDialog::CanvasSize => OpenDialog::CanvasSize,
    };
    if kind != OpenDialog::NewImage && controller.borrow().active().is_none() {
        return;
    }
    let result = apply_dialog(&ui, controller, data, kind);
    if let Err(error) = result {
        settings.set_image_error(describe(words, &error).into());
    }
}

fn image_command(main: &slint::Weak<AppWindow>, controller: &SharedController, command: i32) {
    update(main, controller, |c| match command {
        0 => c.transform_image(ImageTransform::FlipHorizontal),
        1 => c.transform_image(ImageTransform::FlipVertical),
        2 => c.transform_image(ImageTransform::RotateClockwise),
        3 => c.transform_image(ImageTransform::RotateCounterClockwise),
        4 => c.transform_image(ImageTransform::Rotate180),
        5 => c.flatten(),
        _ => Err(hoshi_controller::ControllerError::InvalidInput),
    });
}

#[cfg(test)]
mod tests {
    use super::{KEYS, SettingsError, describe};
    use crate::localization::{Localizer, REQUIRED_KEYS, select_preferred};
    use hoshi_controller::ControllerError;
    use hoshi_core::Error as CoreError;

    #[test]
    fn every_image_dialog_key_is_required_in_every_catalog() {
        for key in KEYS {
            assert!(
                REQUIRED_KEYS.contains(key),
                "{key} missing from REQUIRED_KEYS"
            );
        }
    }

    #[test]
    fn image_dialog_errors_follow_the_selected_locale() {
        let english = Localizer::new(&select_preferred(["en-US"]));
        let spanish = Localizer::new(&select_preferred(["es-ES"]));
        assert_eq!(
            describe(&english, &SettingsError::NotPositive),
            "Enter a valid positive number."
        );
        assert_eq!(
            describe(&spanish, &SettingsError::NotPositive),
            "Introduce un número positivo válido."
        );
        assert!(describe(&spanish, &SettingsError::DocumentLimit).contains("32"));
        // Memory and history failures reuse the shared error catalog (#86).
        assert_eq!(
            describe(
                &english,
                &SettingsError::Apply(ControllerError::Core(CoreError::MemoryLimit))
            ),
            english.text("error_memory_limit")
        );
        assert_eq!(
            describe(
                &spanish,
                &SettingsError::Apply(ControllerError::InvalidInput)
            ),
            spanish.text("image_error_apply_limits")
        );
    }
}
