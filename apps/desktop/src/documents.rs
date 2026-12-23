//! Native file workflow and queued Save / Don't Save / Cancel decisions.
use crate::{
    AppWindow, DocumentTabRow, FileAction, SharedController, files::FileFormat,
    localization::Localizer, refresh as refresh_app, workspace::Workspace,
};
use hoshi_controller::convert;
use slint::{ComponentHandle, Model};
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
};

/// Resolves the shared desktop settings folder.
pub(super) fn config_root() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HOSHI_CONFIG_DIR") {
        return Some(PathBuf::from(path));
    }
    #[cfg(target_os = "windows")]
    let root = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let root =
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")));
    root.map(|p| p.join("hoshi-paint"))
}

pub(super) fn recent_store_path() -> Option<PathBuf> {
    config_root().map(|root| root.join("recent-files.json"))
}
pub trait FileDialogs {
    fn open(&self, owner: &slint::Window) -> Option<Vec<PathBuf>>;
    fn save(&self, owner: &slint::Window, suggested: &Path) -> Option<PathBuf>;
}
struct NativeDialogs {
    text: Localizer,
}
impl FileDialogs for NativeDialogs {
    fn open(&self, owner: &slint::Window) -> Option<Vec<PathBuf>> {
        rfd::FileDialog::new()
            .set_parent(&owner.window_handle())
            .set_title(self.text.text("open_image"))
            .add_filter(
                self.text.text("images_hoshi_projects"),
                &[
                    "hoshi", "png", "jpg", "jpeg", "jpe", "jfif", "bmp", "dib", "gif", "tif",
                    "tiff", "tga", "webp", "ico",
                ],
            )
            .add_filter(self.text.text("all_files"), &["*"])
            .pick_files()
    }
    fn save(&self, owner: &slint::Window, suggested: &Path) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new()
            .set_parent(&owner.window_handle())
            .set_title(self.text.text("save_as"))
            .set_file_name(suggested.file_name().unwrap_or_default().to_string_lossy());
        if let Some(parent) = suggested.parent().filter(|p| p.is_dir()) {
            dialog = dialog.set_directory(parent)
        }
        let preferred = FileFormat::for_path(suggested).unwrap_or(FileFormat::Project);
        let filters = save_filters(preferred);
        for (_, key, extensions) in &filters {
            dialog = dialog.add_filter(self.text.text(key), extensions)
        }
        let (_, _, extensions) = filters.first()?;
        dialog
            .save_file()
            .map(|path| with_default_extension(path, extensions))
    }
}

type SaveFilter = (FileFormat, &'static str, &'static [&'static str]);

fn save_filters(preferred: FileFormat) -> [SaveFilter; 7] {
    let mut filters: [SaveFilter; 7] = [
        (FileFormat::Project, "hoshi_layered_project", &["hoshi"]),
        (FileFormat::Png, "png_image", &["png"]),
        (FileFormat::Jpeg, "jpeg_image", &["jpg", "jpeg"]),
        (FileFormat::Bmp, "bmp_image", &["bmp", "dib"]),
        (FileFormat::Tga, "tga_image", &["tga"]),
        (FileFormat::Tiff, "tiff_image", &["tif", "tiff"]),
        (FileFormat::WebP, "webp_image", &["webp"]),
    ];
    filters.sort_by_key(|(format, _, _)| *format != preferred);
    filters
}

fn with_default_extension(mut path: PathBuf, extensions: &[&str]) -> PathBuf {
    if path.extension().is_none()
        && let Some(extension) = extensions.first()
    {
        path.set_extension(extension);
    }
    path
}

#[derive(Clone, Copy, PartialEq)]
enum Goal {
    Close,
    Exit,
    SaveAll,
}
struct SaveRequest {
    id: u32,
    path: PathBuf,
}
#[derive(Default)]
struct Flow {
    goal: Option<Goal>,
    queue: VecDeque<u32>,
    exit_layout: Option<(crate::layout::Layout, crate::FloatRect)>,
    save: Option<SaveRequest>,
}
struct Manager {
    state: SharedController,
    flow: RefCell<Flow>,
    dialogs: Rc<dyn FileDialogs>,
    text: Localizer,
}
impl Manager {
    fn cancel(&self, ui: &AppWindow) {
        *self.flow.borrow_mut() = Flow::default();
        ui.set_file_prompt_visible(false);
        ui.set_save_config_visible(false);
        ui.set_file_busy(false);
        ui.invoke_focus_canvas();
    }
    fn error(&self, ui: &AppWindow, error: String) {
        self.cancel(ui);
        refresh_app(ui, &self.state.borrow());
        ui.set_file_error(error.into());
    }
    #[must_use]
    fn prepare(&self, ui: &AppWindow) -> bool {
        crate::panel_hosts::close_adjustment_panels(ui);
        ui.invoke_clear_navigation_state();
        ui.invoke_focus_canvas();
        let result = {
            let mut state = self.state.borrow_mut();
            let Some(active) = state.active_mut() else {
                return true;
            };
            // This first stroke commit shares the render cache's memory budget.
            active.release_caches();
            active.pointer_up().and(active.set_aspect_lock(false))
        };
        if let Err(error) = result {
            self.error(ui, crate::error_text::controller(&self.text, &error));
            return false;
        }
        true
    }
    fn open(&self, ui: &AppWindow, paths: Vec<PathBuf>) {
        if !self.prepare(ui) {
            return;
        }
        let mut failures = Vec::new();
        for path in paths {
            if let Err(e) = self.state.borrow_mut().open_path(&path) {
                failures.push(format!(
                    "{}: {}",
                    path.display(),
                    crate::error_text::workspace(&self.text, &e)
                ))
            }
        }
        refresh_app(ui, &self.state.borrow());
        if !failures.is_empty() {
            self.error(ui, failures.join("\n"))
        }
    }
    fn begin(&self, ui: &AppWindow, goal: Goal, ids: Vec<u32>) {
        // Preparing the close flow hides the panels, so snapshot their live state first.
        let exit_layout = (goal == Goal::Exit)
            .then(|| crate::layout::capture(ui))
            .flatten();
        if !self.prepare(ui) {
            return;
        }
        *self.flow.borrow_mut() = Flow {
            goal: Some(goal),
            queue: ids.into(),
            exit_layout,
            save: None,
        };
        self.advance(ui);
    }
    fn begin_all(&self, ui: &AppWindow, goal: Goal) {
        let ids = self.state.borrow().tabs().iter().map(|t| t.id).collect();
        self.begin(ui, goal, ids);
    }
    fn advance(&self, ui: &AppWindow) {
        loop {
            let (goal, id) = {
                let f = self.flow.borrow();
                (f.goal, f.queue.front().copied())
            };
            let Some(goal) = goal else { return };
            let Some(id) = id else {
                let exit_layout = self.flow.borrow_mut().exit_layout.take();
                self.cancel(ui);
                refresh_app(ui, &self.state.borrow());
                if goal == Goal::Exit {
                    crate::layout::save(ui, exit_layout);
                    crate::panel_windows::release_ownership(ui);
                    let _ = ui.hide();
                }
                return;
            };
            if !self.state.borrow().tabs().iter().any(|t| t.id == id) {
                self.flow.borrow_mut().queue.pop_front();
                continue;
            }
            let result = self.state.borrow_mut().activate(id);
            if let Err(e) = result {
                self.error(ui, crate::error_text::workspace(&self.text, &e));
                return;
            }
            refresh_app(ui, &self.state.borrow());
            let dirty = self.state.borrow().active_tab().is_some_and(|t| t.dirty());
            if dirty {
                if goal == Goal::SaveAll {
                    self.save(ui, false);
                    return;
                }
                let name = {
                    let state = self.state.borrow();
                    state
                        .active_tab()
                        .map(|tab| state.tab_name(&tab.name))
                        .unwrap_or_default()
                };
                ui.set_file_prompt_name(name.into());
                ui.set_file_prompt_visible(true);
                return;
            }
            self.flow.borrow_mut().queue.pop_front();
            if goal != Goal::SaveAll {
                let result = self.state.borrow_mut().close_discard(id);
                if let Err(e) = result {
                    self.error(ui, crate::error_text::workspace(&self.text, &e));
                    return;
                }
            }
        }
    }
    fn saved(&self, ui: &AppWindow, id: u32) {
        let goal = self.flow.borrow().goal;
        if let Some(goal) = goal {
            self.flow.borrow_mut().queue.pop_front();
            if goal != Goal::SaveAll {
                let result = self.state.borrow_mut().close_discard(id);
                if let Err(e) = result {
                    self.error(ui, crate::error_text::workspace(&self.text, &e));
                    return;
                }
            }
            self.advance(ui);
        } else {
            ui.invoke_focus_canvas();
            refresh_app(ui, &self.state.borrow());
        }
    }
    fn save(&self, ui: &AppWindow, force_as: bool) {
        let (id, existing, suggested) = {
            let c = self.state.borrow();
            let Some(tab) = c.active_tab() else { return };
            let supported = tab
                .path
                .as_ref()
                .filter(|p| FileFormat::for_path(p).is_ok())
                .cloned();
            let suggested = supported.clone().unwrap_or_else(|| {
                tab.path
                    .as_ref()
                    .map(|p| p.with_extension("hoshi"))
                    .unwrap_or_else(|| {
                        PathBuf::from(format!("{}.hoshi", self.state.borrow().tab_name(&tab.name)))
                    })
            });
            (tab.id, supported, suggested)
        };
        let path = if !force_as && existing.is_some() {
            existing
        } else {
            if !self.prepare(ui) {
                return;
            }
            ui.set_file_busy(true);
            let picked = self.dialogs.save(ui.window(), &suggested);
            ui.set_file_busy(false);
            picked
        };
        let Some(path) = path else {
            self.cancel(ui);
            return;
        };
        self.save_path(ui, id, path);
    }
    fn save_path(&self, ui: &AppWindow, id: u32, path: PathBuf) {
        let format = match FileFormat::for_path(&path) {
            Ok(f) => f,
            Err(e) => {
                self.error(ui, crate::error_text::file(&self.text, &e));
                return;
            }
        };
        if self.state.borrow().active_id() != Some(id) {
            self.error(
                ui,
                self.text.text("save_target_changed_before_write").into(),
            );
            return;
        }
        let flatten = self.state.borrow().requires_flatten(format);
        if format == FileFormat::Jpeg || flatten {
            if !self.prepare(ui) {
                return;
            }
            let quality = {
                let state = self.state.borrow();
                let Some(tab) = state.active_tab() else {
                    return;
                };
                tab.jpeg_quality
            };
            ui.set_save_quality(quality.into());
            ui.set_save_config_jpeg(format == FileFormat::Jpeg);
            ui.set_save_config_warning(
                self.text
                    .text(if format == FileFormat::Jpeg {
                        "jpeg_lossy_warning"
                    } else {
                        "save_flatten_warning"
                    })
                    .into(),
            );
            self.flow.borrow_mut().save = Some(SaveRequest { id, path });
            ui.set_save_config_visible(true);
            return;
        }
        self.write(ui, id, path, false);
    }
    fn write(&self, ui: &AppWindow, id: u32, path: PathBuf, flatten: bool) {
        if self.state.borrow().active_id() != Some(id) {
            self.error(ui, self.text.text("save_target_changed").into());
            return;
        }
        ui.set_file_busy(true);
        let result = self.state.borrow_mut().save_to(
            &path,
            convert::channel_u8(ui.get_save_quality().clamp(1, 100)),
            flatten,
        );
        ui.set_file_busy(false);
        match result {
            Ok(()) => self.saved(ui, id),
            Err(error) => self.error(
                ui,
                self.text.format(
                    "save_failed_preserved",
                    &[
                        ("path", &path.display().to_string()),
                        ("error", &crate::error_text::workspace(&self.text, &error)),
                    ],
                ),
            ),
        }
    }
    fn action(&self, ui: &AppWindow, action: FileAction) {
        if ui.get_modal_visible() {
            return;
        }
        match action {
            FileAction::Open => {
                if !self.prepare(ui) {
                    return;
                }
                ui.set_file_busy(true);
                let paths = self.dialogs.open(ui.window());
                ui.set_file_busy(false);
                if let Some(paths) = paths {
                    self.open(ui, paths)
                }
            }
            FileAction::Save => self.save(ui, false),
            FileAction::SaveAs => self.save(ui, true),
            FileAction::SaveAll => {
                let ids = self
                    .state
                    .borrow()
                    .tabs()
                    .iter()
                    .filter(|t| t.dirty())
                    .map(|t| t.id)
                    .collect();
                self.begin(ui, Goal::SaveAll, ids)
            }
            FileAction::Close => {
                let id = self.state.borrow().active_id();
                if let Some(id) = id {
                    self.begin(ui, Goal::Close, vec![id])
                }
            }
            FileAction::CloseAll => self.begin_all(ui, Goal::Close),
            FileAction::Exit => self.begin_all(ui, Goal::Exit),
            FileAction::New => ui.invoke_show_image_settings(crate::ImageDialog::NewImage),
        }
    }
}
pub(super) fn bind(
    ui: &AppWindow,
    state: SharedController,
    dialogs: Option<Rc<dyn FileDialogs>>,
    text: Localizer,
) {
    let manager = Rc::new(Manager {
        state: state.clone(),
        flow: RefCell::new(Flow::default()),
        dialogs: dialogs.unwrap_or_else(|| Rc::new(NativeDialogs { text: text.clone() })),
        text,
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_file_action(move |action| {
        if let Some(ui) = main.upgrade() {
            m.action(&ui, action)
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_open_document(move |path| {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
        {
            m.open(&ui, vec![PathBuf::from(path.as_str())])
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_save_document_as(move |path| {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
        {
            let id = m.state.borrow().active_id();
            if let Some(id) = id {
                m.save_path(&ui, id, PathBuf::from(path.as_str()))
            }
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_activate_document(move |id| {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
            && m.prepare(&ui)
        {
            let result = m.state.borrow_mut().activate(id.cast_unsigned());
            match result {
                Ok(()) => refresh_app(&ui, &m.state.borrow()),
                Err(e) => m.error(&ui, crate::error_text::workspace(&m.text, &e)),
            }
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_cycle_document(move |backward| {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
            && m.prepare(&ui)
        {
            let result = m.state.borrow_mut().cycle(backward);
            match result {
                Ok(()) => refresh_app(&ui, &m.state.borrow()),
                Err(e) => m.error(&ui, crate::error_text::workspace(&m.text, &e)),
            }
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_close_document(move |id| {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
        {
            m.begin(&ui, Goal::Close, vec![id.cast_unsigned()])
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_open_recent(move |index| {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
        {
            let path = m
                .state
                .borrow()
                .recent()
                .get(usize::try_from(index).unwrap_or(0))
                .cloned();
            if let Some(path) = path {
                m.open(&ui, vec![path])
            }
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_clear_recent(move || {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
        {
            m.state.borrow_mut().clear_recent();
            refresh_app(&ui, &m.state.borrow())
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_file_prompt_response(move |response| {
        if let Some(ui) = main.upgrade() {
            if !ui.get_file_prompt_visible() {
                return;
            }
            ui.set_file_prompt_visible(false);
            match response {
                0 => m.save(&ui, false),
                1 => {
                    let id = m.flow.borrow_mut().queue.pop_front();
                    if let Some(id) = id {
                        let result = m.state.borrow_mut().close_discard(id);
                        if let Err(e) = result {
                            m.error(&ui, crate::error_text::workspace(&m.text, &e));
                            return;
                        }
                    }
                    m.advance(&ui)
                }
                _ => {
                    m.cancel(&ui);
                    refresh_app(&ui, &m.state.borrow())
                }
            }
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_confirm_save_configuration(move |accept| {
        if let Some(ui) = main.upgrade() {
            if !ui.get_save_config_visible() {
                return;
            }
            ui.set_save_config_visible(false);
            let request = m.flow.borrow_mut().save.take();
            if accept {
                if let Some(request) = request {
                    m.write(&ui, request.id, request.path, true)
                }
            } else {
                m.cancel(&ui);
                refresh_app(&ui, &m.state.borrow())
            }
        }
    });
    let (main, m) = (ui.as_weak(), manager);
    ui.window().on_close_requested(move || {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
        {
            m.action(&ui, FileAction::Exit)
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
}
fn thumbnail(controller: &hoshi_controller::Controller) -> slint::Image {
    let preview = controller.thumbnail(40, 32);
    let mut pixels =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(preview.width, preview.height);
    pixels.make_mut_bytes().copy_from_slice(&preview.rgba);
    slint::Image::from_rgba8(pixels)
}
pub(super) fn refresh(ui: &AppWindow, state: &Workspace) {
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

fn recent_menu_title(path: &Path, escape_ampersands: bool) -> String {
    let title = path.to_string_lossy();
    if escape_ampersands {
        title.replace('&', "&&")
    } else {
        title.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_filters_prefer_the_suggested_format_and_preserve_explicit_extensions() {
        for (format, key, extension) in [
            (FileFormat::Bmp, "bmp_image", "bmp"),
            (FileFormat::Tga, "tga_image", "tga"),
            (FileFormat::Tiff, "tiff_image", "tif"),
            (FileFormat::WebP, "webp_image", "webp"),
        ] {
            let filters = save_filters(format);
            let (first, label, extensions) = filters[0];
            assert_eq!((first, label), (format, key));
            assert_eq!(
                with_default_extension("art".into(), extensions),
                Path::new("art").with_extension(extension)
            );
            assert_eq!(
                with_default_extension("art.png".into(), extensions),
                Path::new("art.png")
            );
            for ext in extensions {
                assert_eq!(
                    FileFormat::for_path(&Path::new("art").with_extension(ext)).unwrap(),
                    format
                );
            }
        }
    }

    #[test]
    fn recent_menu_title_escapes_ampersands_only_for_native_access_keys() {
        let path = Path::new("ink & paper.hoshi");
        assert_eq!(recent_menu_title(path, true), "ink && paper.hoshi");
        assert_eq!(recent_menu_title(path, false), "ink & paper.hoshi");
    }

    #[test]
    fn save_format_without_active_tab_does_not_show_configuration() {
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state) = crate::create_app().unwrap();
        let text = Localizer::new(&crate::localization::select_preferred(["en-US"]));
        let manager = Manager {
            state: state.clone(),
            flow: RefCell::new(Flow::default()),
            dialogs: Rc::new(NativeDialogs { text: text.clone() }),
            text,
        };
        let id = state.borrow().active_id().unwrap();
        let closing = state.clone();
        ui.on_clear_navigation_state(move || {
            closing.borrow_mut().close_discard(id).unwrap();
        });
        manager.save_path(&ui, id, PathBuf::from("untitled.jpg"));
        assert!(!state.borrow().has_document());
        assert!(!ui.get_save_config_visible());
        manager.save_path(&ui, id, PathBuf::from("untitled.jpg"));
        assert!(!ui.get_save_config_visible());
    }
}
