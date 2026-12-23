use crate::{AppWindow, DocumentTabRow, workspace::Workspace};
use slint::Model;
use std::{path::Path, rc::Rc};

fn thumbnail(controller: &hoshi_controller::Controller) -> slint::Image {
    let preview = controller.thumbnail(40, 32);
    let mut pixels =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(preview.width, preview.height);
    pixels.make_mut_bytes().copy_from_slice(&preview.rgba);
    slint::Image::from_rgba8(pixels)
}
pub(crate) fn refresh(ui: &AppWindow, state: &Workspace) {
    let old = ui.get_document_tabs();
    let rows: Vec<_> = state
        .tabs()
        .iter()
        .map(|tab| {
            let id = tab.id.cast_signed();
            let generation = tab.generation().cast_signed();
            let cached = (0..old.row_count())
                .filter_map(|i| old.row_data(i))
                .find(|row| row.id == id && row.generation == generation);
            let thumbnail = if let Some(cached) = cached {
                cached.thumbnail
            } else {
                thumbnail(&tab.controller)
            };
            DocumentTabRow {
                id,
                title: state.tab_name(&tab.name).into(),
                detail: tab
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| state.text().text("tab_unsaved").into())
                    .into(),
                thumbnail,
                active: state.active_id() == Some(tab.id),
                dirty: tab.dirty(),
                generation,
            }
        })
        .collect();
    let same = old.row_count() == rows.len()
        && rows.iter().enumerate().all(|(i, row)| {
            old.row_data(i).is_some_and(|old| {
                old.id == row.id
                    && old.title == row.title
                    && old.detail == row.detail
                    && old.active == row.active
                    && old.dirty == row.dirty
                    && old.generation == row.generation
            })
        });
    if !same {
        ui.set_document_tabs(Rc::new(slint::VecModel::from(rows)).into())
    }
    ui.set_any_dirty(state.any_dirty());
    let recents: Vec<slint::SharedString> = state
        .recent()
        .iter()
        .map(|path| recent_menu_title(path, cfg!(windows)).into())
        .collect();
    let old = ui.get_recent_files();
    if old.row_count() != recents.len()
        || recents
            .iter()
            .enumerate()
            .any(|(i, p)| old.row_data(i).as_ref() != Some(p))
    {
        ui.set_recent_files(Rc::new(slint::VecModel::from(recents)).into());
    }
    ui.set_document_title(
        state
            .active_tab()
            .map(|tab| {
                let dirty = if tab.dirty() { " *" } else { "" };
                let document = format!("{}{dirty}", state.tab_name(&tab.name));
                state
                    .text()
                    .format("window_title", &[("document", &document)])
            })
            .unwrap_or_else(|| "Hoshi Paint".into())
            .into(),
    );
    if !state.has_document() {
        ui.set_status(state.text().text("status_no_image").into())
    }
}

pub(super) fn recent_menu_title(path: &Path, escape_ampersands: bool) -> String {
    let title = path.to_string_lossy();
    if escape_ampersands {
        title.replace('&', "&&")
    } else {
        title.into_owned()
    }
}
