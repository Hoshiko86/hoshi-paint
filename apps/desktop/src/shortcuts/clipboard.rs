use crate::{
    AppWindow, ClipContent, ClipImage, Clipboard, ClipboardCommand, ClipboardError,
    SharedController,
};
use hoshi_core::{Color, PixelStore};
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
        && (ui.get_has_document() || command == ClipboardCommand::PasteIntoNewImage)
}

fn paste(
    ui: &AppWindow,
    state: &SharedController,
    command: ClipboardCommand,
    text: &crate::localization::Localizer,
    content: Result<ClipContent, ClipboardError>,
) {
    let translations = ui.global::<crate::Translations>();
    let message = match content {
        Ok(ClipContent::Image(image)) => {
            if command == ClipboardCommand::PasteIntoNewImage {
                crate::update_workspace(&ui.as_weak(), state, |workspace| {
                    let pixels =
                        clipboard_pixels(image).map_err(hoshi_controller::ControllerError::from)?;
                    Ok(workspace.new_image_from_pixels(&pixels)?)
                });
                return;
            }
            let pixels = clipboard_pixels(image);
            crate::update(&ui.as_weak(), state, |active| {
                let pixels = pixels?;
                if command == ClipboardCommand::PasteIntoNewLayer {
                    let number = (active.document().layers().len() + 1).to_string();
                    let name = text.format("layer_numbered", &[("number", &number)]);
                    active.paste_into_new_layer(&pixels, &name)
                } else {
                    active.paste(&pixels)
                }
            });
            return;
        }
        Ok(ClipContent::Text(_) | ClipContent::Empty) => {
            translations.get_error_clipboard_no_image()
        }
        Err(ClipboardError::MemoryLimit) => translations.get_error_memory_limit(),
        Err(_) => translations.get_error_clipboard_read(),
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
        if matches!(
            command,
            ClipboardCommand::Paste
                | ClipboardCommand::PasteIntoNewLayer
                | ClipboardCommand::PasteIntoNewImage
        ) {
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
            return;
        }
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
                report_clipboard_error(&ui, &state, message.into());
                return;
            }
        };
        if let Err(error) = result {
            let translations = ui.global::<crate::Translations>();
            let message = match error {
                ClipboardError::MemoryLimit => translations.get_error_memory_limit(),
                _ => translations.get_error_clipboard_write(),
            };
            report_clipboard_error(&ui, &state, message);
            return;
        }
        crate::update(&weak, &state, |active| match command {
            ClipboardCommand::Cut => active.cut().map(drop),
            _ => Ok(()),
        });
    });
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
