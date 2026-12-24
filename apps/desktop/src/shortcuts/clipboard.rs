use crate::{
    AppWindow, ClipContent, ClipImage, Clipboard, ClipboardCommand, ClipboardError,
    PasteCanvasChoice, SharedController, selection_json,
};
use hoshi_controller::ControllerError;
use hoshi_core::{Color, PixelStore, SelectionMode};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;

fn clipboard_pixels(image: ClipImage) -> Result<PixelStore, hoshi_core::Error> {
    let (width, height, colors) = image.parts();
    // Populate tiles directly so we don't need a second full RGBA buffer.
    let mut pixels = PixelStore::new(width, height, Color::TRANSPARENT);
    for (y, row) in (0..height).zip(colors.chunks_exact(width as usize)) {
        for (x, &color) in (0..width).zip(row) {
            pixels.set(x, y, color)?;
        }
    }
    Ok(pixels)
}

pub(super) fn clipboard_enabled(ui: &AppWindow, command: ClipboardCommand) -> bool {
    !ui.get_modal_visible()
        && (command != ClipboardCommand::CopySelection || ui.get_has_selection())
        && (ui.get_has_document() || command == ClipboardCommand::PasteIntoNewImage)
}

fn paste_selection(
    ui: &AppWindow,
    state: &SharedController,
    content: ClipContent,
    mode: SelectionMode,
) {
    let no_selection = ui
        .global::<crate::Translations>()
        .get_clipboard_no_selection();
    let ClipContent::Text(json) = content else {
        return report_clipboard_error(ui, state, no_selection);
    };
    let Ok(polygons) = selection_json::decode(&json) else {
        return report_clipboard_error(ui, state, no_selection);
    };
    let result = {
        let mut workspace = state.borrow_mut();
        let Some(active) = workspace.active_mut() else {
            return;
        };
        active.paste_selection(&polygons, mode)
    };
    match result {
        Ok(()) => crate::refresh_workspace(ui, state),
        Err(ControllerError::Core(hoshi_core::Error::InvalidShape)) => {
            report_clipboard_error(ui, state, no_selection);
        }
        Err(error) => {
            let message = crate::error_text::controller(state.borrow().text(), &error);
            report_clipboard_error(ui, state, message.into());
        }
    }
}

fn paste_image(ui: &AppWindow, state: &SharedController, image: ClipImage) {
    let pixels = match clipboard_pixels(image) {
        Ok(pixels) => pixels,
        Err(error) => {
            let message = crate::error_text::controller(state.borrow().text(), &error.into());
            return report_clipboard_error(ui, state, message.into());
        }
    };
    let oversized = state.borrow().active().is_some_and(|active| {
        pixels.width() > active.document().width() || pixels.height() > active.document().height()
    });
    if oversized {
        return prompt_paste(ui, state, pixels);
    }
    paste_pixels(ui, state, &pixels, PasteCanvasChoice::Keep);
}

fn prompt_paste(ui: &AppWindow, state: &SharedController, pixels: PixelStore) {
    let pending = RefCell::new(Some(pixels));
    let weak = ui.as_weak();
    let state = state.clone();
    ui.on_paste_canvas_response(move |choice| {
        let Some(pixels) = pending.take() else { return };
        let Some(ui) = weak.upgrade() else { return };
        ui.set_paste_canvas_visible(false);
        paste_pixels(&ui, &state, &pixels, choice);
    });
    ui.set_paste_canvas_visible(true);
}

fn paste_pixels(
    ui: &AppWindow,
    state: &SharedController,
    pixels: &PixelStore,
    choice: PasteCanvasChoice,
) {
    let result = {
        let mut workspace = state.borrow_mut();
        let Some(active) = workspace.active_mut() else {
            return;
        };
        match choice {
            PasteCanvasChoice::Expand => active.paste_expanding_canvas(pixels),
            PasteCanvasChoice::Keep => active.paste(pixels),
            PasteCanvasChoice::Cancel => return,
        }
    };
    match result {
        Ok(()) => crate::refresh_workspace(ui, state),
        Err(error) => {
            let message = crate::error_text::controller(state.borrow().text(), &error);
            report_clipboard_error(ui, state, message.into());
        }
    }
}

fn paste(
    ui: &AppWindow,
    state: &SharedController,
    command: ClipboardCommand,
    text: &crate::localization::Localizer,
    content: Result<ClipContent, ClipboardError>,
) {
    let translations = ui.global::<crate::Translations>();
    let mode = match command {
        ClipboardCommand::PasteSelectionReplace => Some(SelectionMode::Replace),
        ClipboardCommand::PasteSelectionAdd => Some(SelectionMode::Add),
        ClipboardCommand::PasteSelectionExclude => Some(SelectionMode::Subtract),
        ClipboardCommand::PasteSelectionIntersect => Some(SelectionMode::Intersect),
        ClipboardCommand::PasteSelectionInvert => Some(SelectionMode::Invert),
        _ => None,
    };
    let message = match (mode, content) {
        (Some(mode), Ok(content)) => return paste_selection(ui, state, content, mode),
        (None, Ok(ClipContent::Image(image))) => {
            if command == ClipboardCommand::PasteIntoNewImage {
                crate::update_workspace(&ui.as_weak(), state, |workspace| {
                    let pixels =
                        clipboard_pixels(image).map_err(hoshi_controller::ControllerError::from)?;
                    Ok(workspace.new_image_from_pixels(&pixels)?)
                });
                return;
            }
            if command == ClipboardCommand::Paste {
                return paste_image(ui, state, image);
            }
            let pixels = clipboard_pixels(image);
            crate::update(&ui.as_weak(), state, |active| {
                let pixels = pixels?;
                let number = (active.document().layers().len() + 1).to_string();
                let name = text.format("layer_numbered", &[("number", &number)]);
                active.paste_into_new_layer(&pixels, &name)
            });
            return;
        }
        (None, Ok(ClipContent::Text(_) | ClipContent::Empty)) => {
            translations.get_error_clipboard_no_image()
        }
        (_, Err(ClipboardError::MemoryLimit)) => translations.get_error_memory_limit(),
        (_, Err(_)) => translations.get_error_clipboard_read(),
    };
    report_clipboard_error(ui, state, message);
}

pub(super) fn bind_clipboard(
    ui: &AppWindow,
    state: SharedController,
    clipboard: RefCell<Box<dyn Clipboard>>,
) {
    let weak = ui.as_weak();
    // The callback owns the selected catalog for its lifetime.
    let text = state.borrow().text().clone();
    ui.on_clipboard_command(move |command| {
        let Some(ui) = weak.upgrade() else { return };
        if !clipboard_enabled(&ui, command) {
            return;
        }
        match command {
            ClipboardCommand::CopySelection => {
                let Some(polygons) = state
                    .borrow()
                    .active()
                    .map(|active| active.selection_polygons())
                else {
                    return;
                };
                if polygons.is_empty() {
                    return;
                }
                let result = clipboard
                    .borrow_mut()
                    .write_text(&selection_json::encode(&polygons));
                if let Err(error) = result {
                    report_write_error(&ui, &state, error);
                }
            }
            ClipboardCommand::Cut | ClipboardCommand::Copy | ClipboardCommand::CopyFlattened => {
                copy_image(&ui, &state, command, &clipboard);
            }
            _ => {
                if command == ClipboardCommand::PasteIntoNewImage
                    && state.borrow().tabs().len() >= crate::workspace::MAX_DOCUMENTS
                {
                    crate::update_workspace(&weak, &state, |_| {
                        Err(crate::workspace::WorkspaceError::DocumentLimit)
                    });
                    return;
                }
                let content = clipboard.borrow_mut().read();
                paste(&ui, &state, command, &text, content);
            }
        }
    });
}

fn copy_image(
    ui: &AppWindow,
    state: &SharedController,
    command: ClipboardCommand,
    clipboard: &RefCell<Box<dyn Clipboard>>,
) {
    let copied = {
        let mut workspace = state.borrow_mut();
        let Some(active) = workspace.active_mut() else {
            return;
        };
        if command == ClipboardCommand::CopyFlattened {
            active.copy_flattened()
        } else {
            active.copy()
        }
    };
    // Release both pixel buffers before cut reserves its own copy.
    let result = match copied {
        Ok(pixels) => {
            let image = ClipImage::new(pixels.width(), pixels.height(), pixels.iter().copied());
            drop(pixels);
            image.and_then(|image| clipboard.borrow_mut().write_image(&image, None))
        }
        Err(error) => {
            let message = crate::error_text::controller(state.borrow().text(), &error);
            report_clipboard_error(ui, state, message.into());
            return;
        }
    };
    if let Err(error) = result {
        report_write_error(ui, state, error);
        return;
    }
    crate::update(&ui.as_weak(), state, |active| match command {
        ClipboardCommand::Cut => active.cut().map(drop),
        _ => Ok(()),
    });
}

fn report_write_error(ui: &AppWindow, state: &SharedController, error: ClipboardError) {
    let translations = ui.global::<crate::Translations>();
    let message = match error {
        ClipboardError::MemoryLimit => translations.get_error_memory_limit(),
        _ => translations.get_error_clipboard_write(),
    };
    report_clipboard_error(ui, state, message);
}

fn report_clipboard_error(ui: &AppWindow, state: &SharedController, message: SharedString) {
    crate::refresh_workspace(ui, state);
    crate::panel_hosts::close_adjustment_panels(ui);
    ui.set_file_error(message.clone());
    ui.set_status(message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_into_new_image_skips_clipboard_read_at_document_limit() {
        struct UnusedClipboard;

        impl Clipboard for UnusedClipboard {
            fn read(&mut self) -> Result<ClipContent, ClipboardError> {
                panic!("unexpected clipboard read");
            }

            fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
                panic!("unexpected clipboard write");
            }

            fn write_image(
                &mut self,
                _: &ClipImage,
                _: Option<&str>,
            ) -> Result<(), ClipboardError> {
                panic!("unexpected clipboard write");
            }
        }

        i_slint_backend_testing::init_no_event_loop();
        let app = crate::create_app_with_clipboard(Box::new(UnusedClipboard)).unwrap();
        {
            let mut workspace = app.controller.borrow_mut();
            for _ in workspace.tabs().len()..crate::workspace::MAX_DOCUMENTS {
                workspace.new_image(1, 1, 96., Color::TRANSPARENT).unwrap();
            }
        }
        crate::refresh_workspace(&app.ui, &app.controller);
        app.ui
            .invoke_clipboard_command(ClipboardCommand::PasteIntoNewImage);
        assert_eq!(
            app.ui.get_status(),
            crate::describe_error(&crate::workspace::WorkspaceError::DocumentLimit)
        );
    }
}
