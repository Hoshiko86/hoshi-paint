//! Connect the shared color library to both Colors hosts. Palette persistence is
//! independent of document history; choosing a color uses the existing editor commands.
mod bindings;

use crate::{
    AppWindow, ColorPickerWindow, NamedColorSuggestion, PaletteSwatch, SharedController,
    localization::Localizer,
    palette_store::{PaletteLibrary, PaletteStoreError},
};
use bindings::{
    bind_named_colors, bind_palette_editing, bind_palette_files, bind_palette_selection,
    bind_picker_forwarding,
};
use hoshi_controller::named_colors;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

#[derive(Clone, Copy)]
enum PaletteFileAction {
    Import,
    SaveAs,
    Export,
}

struct Library {
    main: slint::Weak<AppWindow>,
    picker: slint::Weak<ColorPickerWindow>,
    controller: SharedController,
    palettes: RefCell<PaletteLibrary>,
    inserting: Cell<bool>,
    expanded: Cell<bool>,
    startup_error: Option<String>,
    text: Localizer,
}
impl Library {
    /// Shows the outcome of a palette operation: its error in the window's locale.
    fn report(&self, result: Result<(), PaletteStoreError>) {
        self.refresh(
            result
                .err()
                .map(|error| crate::error_text::palette(&self.text, &error)),
        );
    }

    fn blocked(&self) -> bool {
        self.main.upgrade().is_none_or(|ui| ui.get_modal_visible())
    }

    fn refresh(&self, error: Option<String>) {
        let (Some(ui), Some(picker)) = (self.main.upgrade(), self.picker.upgrade()) else {
            return;
        };
        let error = error.or_else(|| self.startup_error.clone());
        let library = self.palettes.borrow();
        let swatches: ModelRc<PaletteSwatch> = Rc::new(VecModel::from(
            library
                .current()
                .colors()
                .iter()
                .zip(0..)
                .map(|(&color, index)| PaletteSwatch {
                    red: color.r.into(),
                    green: color.g.into(),
                    blue: color.b.into(),
                    alpha: color.a.into(),
                    index,
                    label: hoshi_controller::color::format_hex(color).into(),
                    description: crate::colors::describe_swatch(
                        color,
                        named_colors::name_for(color),
                    )
                    .into(),
                })
                .collect::<Vec<_>>(),
        ))
        .into();
        let names: ModelRc<slint::SharedString> = Rc::new(VecModel::from(
            std::iter::once(self.text.text("palette_default").into())
                .chain(library.entries().iter().map(|p| p.name.clone().into()))
                .collect::<Vec<_>>(),
        ))
        .into();
        ui.set_color_swatches(swatches.clone());
        picker.set_swatches(swatches);
        ui.set_palette_names(names.clone());
        picker.set_palette_names(names);
        ui.set_palette_selected(library.selected_index());
        picker.set_palette_selected(library.selected_index());
        let title = library
            .title()
            .unwrap_or_else(|| self.text.text("palette_default"));
        ui.set_palette_title(title.into());
        picker.set_palette_title(title.into());
        ui.set_palette_dirty(library.dirty());
        picker.set_palette_dirty(library.dirty());
        ui.set_palette_inserting(self.inserting.get());
        picker.set_palette_inserting(self.inserting.get());
        ui.set_palette_expanded(self.expanded.get());
        picker.set_palette_expanded(self.expanded.get());
        ui.set_palette_error(error.clone().unwrap_or_default().into());
        picker.set_palette_error(error.unwrap_or_default().into());
    }
    fn search(&self, query: slint::SharedString) {
        let suggestions: ModelRc<NamedColorSuggestion> = Rc::new(VecModel::from(
            named_colors::suggestions(&query)
                .into_iter()
                .map(|entry| NamedColorSuggestion {
                    name: entry.name.into(),
                    preview: slint::Color::from_argb_u8(
                        entry.color.a,
                        entry.color.r,
                        entry.color.g,
                        entry.color.b,
                    ),
                    description: crate::colors::describe_swatch(entry.color, Some(entry.name))
                        .into(),
                })
                .collect::<Vec<_>>(),
        ))
        .into();
        if let Some(ui) = self.main.upgrade() {
            ui.set_color_name_query(query.clone());
            ui.set_color_name_suggestions(suggestions.clone());
        }
        if let Some(picker) = self.picker.upgrade() {
            picker.set_color_name_query(query);
            picker.set_color_name_suggestions(suggestions);
        }
    }
    fn path_action(&self, path: PathBuf, action: PaletteFileAction) {
        if self.blocked() {
            return;
        }
        let result = match action {
            PaletteFileAction::Import => self.palettes.borrow_mut().import(&path),
            PaletteFileAction::SaveAs => self.palettes.borrow_mut().save_as(&path),
            PaletteFileAction::Export => self.palettes.borrow().export(&path),
        };
        if result.is_ok() {
            self.inserting.set(false);
        }
        self.report(result);
    }
    fn dialog(&self, action: PaletteFileAction) {
        let Some(ui) = self.main.upgrade() else {
            return;
        };
        if ui.get_modal_visible() {
            return;
        }
        let picker = self.picker.upgrade();
        let parent = if ui.get_in_window_panels() {
            ui.window()
        } else if let Some(p) = &picker {
            p.window()
        } else {
            ui.window()
        };
        let mut dialog = rfd::FileDialog::new()
            .set_parent(&parent.window_handle())
            .add_filter(self.text.text("palette_dialog_filter"), &["txt"]);
        if let Ok(folder) = self.palettes.borrow().folder() {
            dialog = dialog.set_directory(folder);
        }
        ui.set_file_busy(true);
        let path = if matches!(action, PaletteFileAction::Import) {
            dialog
                .set_title(self.text.text("palette_dialog_import"))
                .pick_file()
        } else {
            dialog
                .set_file_name(self.text.text("palette_dialog_file_name"))
                .save_file()
        };
        ui.set_file_busy(false);
        if let Some(path) = path {
            self.path_action(path, action);
        }
    }
}

pub(super) fn bind(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: SharedController,
    root: Option<PathBuf>,
    text: &Localizer,
) {
    let (palettes, error) = match PaletteLibrary::open(root) {
        Ok(library) => (library, None),
        Err(error) => (
            PaletteLibrary::in_memory(),
            Some(text.format(
                "palette_error_temporary",
                &[("error", &crate::error_text::palette(text, &error))],
            )),
        ),
    };
    let library = Rc::new(Library {
        main: ui.as_weak(),
        picker: picker.as_weak(),
        controller,
        palettes: RefCell::new(palettes),
        inserting: Cell::new(false),
        expanded: Cell::new(false),
        startup_error: error.clone(),
        text: text.clone(),
    });
    let l = library.clone();
    ui.on_refresh_palette_library(move || {
        let result = l.palettes.borrow_mut().refresh();
        l.report(result);
    });
    bind_named_colors(ui, &library);
    bind_palette_editing(ui, &library);
    bind_palette_selection(ui, &library);
    bind_palette_files(ui, &library);
    bind_picker_forwarding(ui, picker);
    library.search("".into());
    library.refresh(error);
}
