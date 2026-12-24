use super::{Library, PaletteFileAction};
use crate::{
    AppWindow, ColorPickerWindow, colors::update_colors, palette_store::PaletteStoreError,
};
use hoshi_controller::{ColorSlot, named_colors};
use slint::ComponentHandle;
use std::{path::PathBuf, rc::Rc};

pub(super) fn bind_named_colors(ui: &AppWindow, library: &Rc<Library>) {
    let l = library.clone();
    ui.on_search_color_name(move |q| l.search(q));
    let l = library.clone();
    ui.on_choose_named_color(move |name| {
        if let Some(color) = named_colors::lookup(&name) {
            if let Some(p) = l.picker.upgrade() {
                p.invoke_set_rgba(
                    color.r.into(),
                    color.g.into(),
                    color.b.into(),
                    color.a.into(),
                );
            }
            l.search("".into());
            l.refresh(None);
        } else {
            l.refresh(Some(l.text.text("palette_error_unknown_color_name").into()));
        }
    });
}

pub(super) fn bind_palette_editing(ui: &AppWindow, library: &Rc<Library>) {
    let l = library.clone();
    ui.on_select_palette_color(move |index, inactive| {
        if l.blocked() {
            return;
        }
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        if l.inserting.get() {
            let color = l.controller.borrow().colors().selected();
            let result = l.palettes.borrow_mut().replace(index, color);
            if result.is_ok() {
                l.inserting.set(false);
            }
            l.report(result);
        } else {
            let color = l.palettes.borrow().current().colors().get(index).copied();
            if let Some(color) = color {
                if inactive {
                    update_colors(&l.main, &l.controller, false, |colors| match colors.slot {
                        ColorSlot::Primary => colors.secondary = color,
                        ColorSlot::Secondary => colors.primary = color,
                    });
                } else if let Some(p) = l.picker.upgrade() {
                    p.invoke_set_rgba(
                        color.r.into(),
                        color.g.into(),
                        color.b.into(),
                        color.a.into(),
                    );
                }
            }
        }
    });
    let l = library.clone();
    ui.on_toggle_palette_insert(move || {
        l.inserting.set(!l.inserting.get());
        l.refresh(None);
    });
    let l = library.clone();
    ui.on_set_palette_expanded(move |value| {
        l.expanded.set(value);
        l.refresh(None);
    });
}

pub(super) fn bind_palette_selection(ui: &AppWindow, library: &Rc<Library>) {
    let l = library.clone();
    ui.on_select_palette(move |index| {
        if l.blocked() {
            return;
        }
        let result = usize::try_from(index)
            .map_err(|_| PaletteStoreError::InvalidSelection)
            .and_then(|i| l.palettes.borrow_mut().select(i));
        l.inserting.set(false);
        l.report(result);
    });
    let l = library.clone();
    ui.on_reset_palette(move || {
        if l.blocked() {
            return;
        }
        let result = l.palettes.borrow_mut().reset();
        l.inserting.set(false);
        l.report(result);
    });
}

pub(super) fn bind_palette_files(ui: &AppWindow, library: &Rc<Library>) {
    let l = library.clone();
    ui.on_import_palette_path(move |p| {
        l.path_action(PathBuf::from(p.as_str()), PaletteFileAction::Import)
    });
    let l = library.clone();
    ui.on_save_palette_path(move |p| {
        l.path_action(PathBuf::from(p.as_str()), PaletteFileAction::SaveAs)
    });
    let l = library.clone();
    ui.on_export_palette_path(move |p| {
        l.path_action(PathBuf::from(p.as_str()), PaletteFileAction::Export)
    });
    let l = library.clone();
    ui.on_import_palette(move || l.dialog(PaletteFileAction::Import));
    let l = library.clone();
    ui.on_save_palette_as(move || l.dialog(PaletteFileAction::SaveAs));
    let l = library.clone();
    ui.on_export_palette(move || l.dialog(PaletteFileAction::Export));
    let l = library.clone();
    ui.on_open_palettes_folder(move || {
        let folder = l.palettes.borrow().folder();
        let result = folder
            .map_err(|error| crate::error_text::palette(&l.text, &error))
            .and_then(|folder| {
                let command = if cfg!(target_os = "windows") {
                    "explorer.exe"
                } else if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                std::process::Command::new(command)
                    .arg(folder)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| {
                        l.text
                            .format("palette_error_open_folder", &[("error", &e.to_string())])
                    })
            });
        l.refresh(result.err());
    });
}

pub(super) fn bind_picker_forwarding(ui: &AppWindow, picker: &ColorPickerWindow) {
    macro_rules! forward { ($on:ident, $invoke:ident $(, $arg:ident)*) => { let weak = ui.as_weak(); picker.$on(move |$($arg),*| { if let Some(ui) = weak.upgrade() { ui.$invoke($($arg),*); } }); }; }
    forward!(on_search_color_name, invoke_search_color_name, q);
    forward!(on_choose_named_color, invoke_choose_named_color, name);
    forward!(
        on_select_palette_color,
        invoke_select_palette_color,
        index,
        inactive
    );
    forward!(on_toggle_palette_insert, invoke_toggle_palette_insert);
    forward!(on_set_palette_expanded, invoke_set_palette_expanded, value);
    forward!(on_select_palette, invoke_select_palette, index);
    forward!(on_reset_palette, invoke_reset_palette);
    forward!(on_import_palette, invoke_import_palette);
    forward!(on_save_palette_as, invoke_save_palette_as);
    forward!(on_export_palette, invoke_export_palette);
    forward!(on_open_palettes_folder, invoke_open_palettes_folder);
}
