//! Native file workflow and queued Save / Don't Save / Cancel decisions.
mod dialogs;
mod save;
mod view;

pub use dialogs::FileDialogs;
use dialogs::NativeDialogs;
pub(super) use view::refresh;

use crate::{
    AppWindow, FileAction, SharedController,
    localization::Localizer,
    refresh as refresh_app,
    workspace::{Workspace, WorkspaceError},
};
use hoshi_controller::{ControllerError, MAX_LAYER_NAME_CHARS};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    collections::VecDeque,
    ops::ControlFlow,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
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
#[derive(Default)]
struct OpenBatch {
    paths: std::vec::IntoIter<PathBuf>,
    failures: Vec<String>,
}

struct Opening {
    cancel: Arc<AtomicBool>,
    pending: Option<Vec<PathBuf>>,
    batch: OpenBatch,
    original: PathBuf,
    absolute: PathBuf,
    receiver: mpsc::Receiver<Result<hoshi_core::Document, crate::files::FileError>>,
    timer: slint::Timer,
}

struct Manager {
    opening: RefCell<Option<Opening>>,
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
        ui.invoke_clear_navigation_state();
        ui.invoke_focus_canvas();
        let result = {
            let mut state = self.state.borrow_mut();
            let Some(active) = state.active_mut() else {
                return true;
            };
            // This first stroke commit shares the render cache's memory budget.
            active.release_caches();
            active
                .pointer_up()
                .and_then(|()| active.set_aspect_lock(false))
        };
        if let Err(error) = result {
            self.error(ui, crate::error_text::controller(&self.text, &error));
            return false;
        }
        true
    }
    fn choose_files(&self, ui: &AppWindow) -> Option<Vec<PathBuf>> {
        ui.set_file_busy(true);
        let paths = self.dialogs.open(ui.window());
        ui.set_file_busy(false);
        paths
    }
    fn import_file(&self, path: &Path) -> Result<(), WorkspaceError> {
        let document = crate::files::load(path, self.text.text("layer_background"))?;
        // Borrow flat pixels to preserve RGB under zero alpha and avoid a second tile set.
        let flattened;
        let pixels = match document.layers() {
            [layer] if layer.visible() && layer.opacity() == 255 && !document.has_floating() => {
                layer.pixels()
            }
            _ => {
                flattened = document
                    .flattened_pixels(None)
                    .map_err(ControllerError::from)?;
                &flattened
            }
        };
        let mut name: String = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(MAX_LAYER_NAME_CHARS)
            .collect();
        let mut state = self.state.borrow_mut();
        let active = state.active_mut().ok_or(WorkspaceError::MissingDocument)?;
        if name.trim().is_empty() {
            let number = (active.document().layers().len() + 1).to_string();
            name = self.text.format("layer_numbered", &[("number", &number)]);
        }
        active.import_layer(pixels, &name)?;
        Ok(())
    }
    fn import_from_file(&self, ui: &AppWindow) {
        if ui.get_modal_visible() || !self.state.borrow().has_document() {
            return;
        }
        let Some(paths) = self.choose_files(ui) else {
            return;
        };
        if paths.is_empty() || !self.prepare(ui) {
            return;
        }
        for path in paths {
            if let Err(error) = self.import_file(&path) {
                let detail = crate::error_text::workspace(&self.text, &error);
                self.error(ui, format!("{}: {detail}", path.display()));
                return;
            }
        }
        refresh_app(ui, &self.state.borrow());
    }
    fn open(self: &Rc<Self>, ui: &AppWindow, paths: Vec<PathBuf>) {
        if let Some(job) = self.opening.borrow_mut().as_mut() {
            if job.cancel.load(Ordering::Relaxed) {
                job.pending = Some(paths);
            }
            return;
        }
        if !self.prepare(ui) {
            return;
        }
        self.next_open(
            ui,
            OpenBatch {
                paths: paths.into_iter(),
                failures: Vec::new(),
            },
        );
    }

    fn next_open(self: &Rc<Self>, ui: &AppWindow, mut batch: OpenBatch) {
        for original in batch.paths.by_ref() {
            let check = self.state.borrow_mut().check_open(&original);
            match check {
                Ok(ControlFlow::Break(_)) => continue,
                Err(error) => batch.failures.push(self.open_error(&original, &error)),
                Ok(ControlFlow::Continue(absolute)) => {
                    self.decode(ui, batch, original, absolute);
                    return;
                }
            }
        }
        self.end_open(ui, batch);
    }

    fn decode(
        self: &Rc<Self>,
        ui: &AppWindow,
        batch: OpenBatch,
        original: PathBuf,
        absolute: PathBuf,
    ) {
        let name = original.file_name().unwrap_or_default().to_string_lossy();
        let title = self.text.format("opening_file", &[("name", &name)]);
        let (sender, receiver) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        // The worker owns its inputs while the UI retains the path for the tab.
        let path = absolute.clone();
        let layer = self.text.text("layer_background").to_owned();
        let worker_sender = sender.clone();
        if let Err(error) = std::thread::Builder::new().spawn(move || {
            let result = crate::files::load_cancellable(&path, &layer, &flag);
            let _ = worker_sender.send(result);
        }) {
            let _ = sender.send(Err(crate::files::FileError::Io(error)));
        }

        let (manager, main) = (Rc::downgrade(self), ui.as_weak());
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(30),
            move || {
                if let (Some(manager), Some(ui)) = (manager.upgrade(), main.upgrade()) {
                    manager.poll_open(&ui);
                }
            },
        );
        self.opening.replace(Some(Opening {
            cancel,
            pending: None,
            batch,
            original,
            absolute,
            receiver,
            timer,
        }));
        ui.set_opening_title(title.into());
    }

    fn poll_open(self: &Rc<Self>, ui: &AppWindow) {
        let Some(mut job) = self.opening.take() else {
            return;
        };
        match job.receiver.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                self.opening.replace(Some(job));
                return;
            }
            result if job.cancel.load(Ordering::Relaxed) => {
                job.timer.stop();
                // Release any decoded document before the next job reserves memory.
                drop(result);
                if let Some(paths) = job.pending {
                    self.open(ui, paths);
                }
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => job.batch.failures.push(format!(
                "{}: {}",
                job.original.display(),
                self.text.text("open_worker_failed")
            )),
            Ok(result) => {
                let result = result
                    .map_err(WorkspaceError::from)
                    .and_then(|doc| self.state.borrow_mut().finish_open(job.absolute, doc));
                if let Err(error) = result {
                    job.batch
                        .failures
                        .push(self.open_error(&job.original, &error));
                }
            }
        }
        job.timer.stop();
        self.next_open(ui, job.batch);
    }

    fn open_error(&self, path: &Path, error: &WorkspaceError) -> String {
        let detail = crate::error_text::workspace(&self.text, error);
        format!("{}: {detail}", path.display())
    }

    fn end_open(&self, ui: &AppWindow, batch: OpenBatch) {
        ui.set_opening_title(Default::default());
        if batch.failures.is_empty() {
            ui.invoke_focus_canvas();
            refresh_app(ui, &self.state.borrow());
        } else {
            self.error(ui, batch.failures.join("\n"));
        }
    }
    fn begin(&self, ui: &AppWindow, goal: Goal, ids: impl FnOnce(&Workspace) -> VecDeque<u32>) {
        // Capture visibility before a save prompt can hide the panels.
        let exit_layout = (goal == Goal::Exit)
            .then(|| crate::layout::capture(ui))
            .flatten();
        if !self.prepare(ui) {
            return;
        }
        *self.flow.borrow_mut() = Flow {
            goal: Some(goal),
            queue: ids(&self.state.borrow()),
            exit_layout,
            save: None,
        };
        self.advance(ui);
    }
    fn begin_all(&self, ui: &AppWindow, goal: Goal) {
        self.begin(ui, goal, |state| {
            state
                .tabs()
                .iter()
                .filter(|tab| goal != Goal::SaveAll || tab.dirty())
                .map(|tab| tab.id)
                .collect()
        });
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
                    crate::panel_hosts::hide_panels(ui);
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
    fn action(self: &Rc<Self>, ui: &AppWindow, action: FileAction) {
        if ui.get_modal_visible() {
            return;
        }
        match action {
            FileAction::Open => {
                if !self.prepare(ui) {
                    return;
                }
                if let Some(paths) = self.choose_files(ui) {
                    self.open(ui, paths)
                }
            }
            FileAction::Save => self.save(ui, false),
            FileAction::SaveAs => self.save(ui, true),
            FileAction::SaveAll => self.begin_all(ui, Goal::SaveAll),
            FileAction::Close => {
                let id = self.state.borrow().active_id();
                if let Some(id) = id {
                    self.begin(ui, Goal::Close, |_| VecDeque::from([id]))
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
        opening: RefCell::default(),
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
    ui.on_import_from_file(move || {
        if let Some(ui) = main.upgrade() {
            m.import_from_file(&ui)
        }
    });
    let (main, m) = (ui.as_weak(), manager.clone());
    ui.on_cancel_open(move || {
        let Some(ui) = main.upgrade() else {
            return;
        };
        let batch = {
            let mut opening = m.opening.borrow_mut();
            let Some(job) = opening.as_mut() else {
                return;
            };
            job.cancel.store(true, Ordering::Relaxed);
            std::mem::take(&mut job.batch)
        };
        m.end_open(&ui, batch);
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
            m.begin(&ui, Goal::Close, |_| VecDeque::from([id.cast_unsigned()]))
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

#[cfg(test)]
mod tests {
    use super::dialogs::{save_filters, with_default_extension};
    use super::view::recent_menu_title;
    use super::*;
    use crate::files::FileFormat;
    use std::path::Path;

    #[test]
    fn import_preserves_transparent_rgb_and_names_blank_stems_in_the_selected_locale() {
        i_slint_backend_testing::init_no_event_loop();
        let (_ui, state) = crate::create_app().unwrap();
        let text = Localizer::new(&crate::localization::select_preferred(["es-ES"]));
        let manager = Manager {
            state,
            flow: RefCell::new(Flow::default()),
            opening: RefCell::default(),
            dialogs: Rc::new(NativeDialogs { text: text.clone() }),
            text,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("   .png");
        image::RgbaImage::from_pixel(1, 1, image::Rgba([12, 34, 56, 0]))
            .save(&path)
            .unwrap();

        manager.import_file(&path).unwrap();

        let state = manager.state.borrow();
        let document = state.active().unwrap().document();
        let layer = &document.layers()[document.selected_layer()];
        assert_eq!(layer.name(), "Capa 2");
        assert_eq!(
            layer.pixels().get(0, 0),
            hoshi_core::Color::rgba(12, 34, 56, 0)
        );
    }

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
            opening: RefCell::default(),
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
