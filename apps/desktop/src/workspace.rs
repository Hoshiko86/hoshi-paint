//! Independent tab state, shared drawing settings, and save points.
use crate::files::{self, FileError, FileFormat};
use crate::localization::{self, Localizer};
use hoshi_controller::{Color, ColorState, Controller, ControllerError, ToolSettings};
use hoshi_core::{Document, DocumentSnapshot, PixelStore, ShapeKind};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::{Path, PathBuf},
};
/// Catalog key for the default name of a new document's layer.
const BACKGROUND_LAYER: &str = "layer_background";
/// Workspace (tab and save-flow) failures, keeping the kind and source.
/// `Display` is developer text; user copy comes from `crate::error_text`.
#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    /// A controller edit failed while switching, adding or closing tabs.
    #[error("controller: {0}")]
    Controller(#[from] ControllerError),
    /// Opening, resolving or writing a file failed.
    #[error("file: {0}")]
    File(#[from] FileError),
    /// The tab id is not open any more.
    #[error("document not open")]
    MissingDocument,
    /// Adding a tab would exceed `MAX_DOCUMENTS`.
    #[error("document limit reached")]
    DocumentLimit,
    /// Opening a file would exceed `MAX_DOCUMENTS`.
    #[error("document limit reached on open")]
    OpenLimit,
    /// Save was requested with no tab open.
    #[error("no document to save")]
    NoDocument,
    /// The save target is already open in a different tab.
    #[error("path open in another tab")]
    PathOpenInAnotherTab,
    /// The format needs flattening and the user has not confirmed it.
    #[error("flatten not confirmed")]
    FlattenRequired,
    /// JPEG cannot store a density above 65535 pixels per inch.
    #[error("jpeg density too high")]
    JpegDensityTooHigh,
    /// JPEG cannot store more than 65535 pixels per side.
    #[error("jpeg dimensions too large")]
    JpegDimensionsTooLarge,
}
#[derive(Clone, Copy)]
struct Shared {
    settings: ToolSettings,
    colors: ColorState,
    shape_kind: ShapeKind,
    corner_radius: f64,
}
impl Shared {
    fn from_controller(controller: &Controller) -> Self {
        Self {
            settings: controller.settings(),
            colors: controller.colors(),
            shape_kind: controller.shape_kind(),
            corner_radius: controller.corner_radius(),
        }
    }

    fn apply(&self, target: &mut Controller) -> Result<(), ControllerError> {
        target.set_settings(self.settings)?;
        target.set_colors(self.colors)?;
        target.set_shape_kind(self.shape_kind)?;
        target.set_corner_radius(self.corner_radius)
    }
}
pub const MAX_DOCUMENTS: usize = 32;
/// A tab's name. Untitled names are numbered here and worded by the adapter's
/// catalogs (#119); saved documents show their file name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabName {
    Untitled(u32),
    File(String),
}

pub struct DocumentTab {
    pub id: u32,
    pub controller: Controller,
    pub path: Option<PathBuf>,
    pub name: TabName,
    pub jpeg_quality: u8,
    saved: DocumentSnapshot,
    cache: RefCell<(DocumentSnapshot, bool)>,
    generation: Cell<u32>,
}
impl DocumentTab {
    fn new(id: u32, controller: Controller, path: Option<PathBuf>, name: TabName) -> Self {
        let saved = controller.document().snapshot();
        Self {
            id,
            controller,
            path,
            name,
            jpeg_quality: 95,
            cache: RefCell::new((saved.clone(), false)),
            saved,
            generation: Cell::new(0),
        }
    }
    pub fn dirty(&self) -> bool {
        let document = self.controller.document();
        let mut cache = self.cache.borrow_mut();
        if !cache.0.same_storage_as(document) {
            let snapshot = document.snapshot();
            cache.1 = snapshot != self.saved;
            cache.0 = snapshot;
            self.generation.set(self.generation.get().wrapping_add(1));
        }
        cache.1 || document.active_shape().is_some() || document.has_effect_preview()
    }
    pub fn generation(&self) -> u32 {
        self.dirty();
        self.generation.get()
    }
    fn mark_saved(&mut self) {
        self.saved = self.controller.document().snapshot();
        *self.cache.borrow_mut() = (self.saved.clone(), false);
        self.generation.set(self.generation.get().wrapping_add(1));
    }
}
pub struct Workspace {
    tabs: Vec<DocumentTab>,
    active: usize,
    next_id: u32,
    untitled: u32,
    shared: Shared,
    recent: VecDeque<PathBuf>,
    recent_store: Option<PathBuf>,
    /// The window's locale, so refreshes can word tab names and statuses.
    text: Localizer,
}
impl Default for Workspace {
    fn default() -> Self {
        let text = Localizer::new(&localization::system_selection());
        let mut c = Controller::default();
        // The first tab's layer is named in the user's language, like New.
        if let Ok(document) = Document::new(512, 512) {
            c.replace_document(document.with_layer_name(text.text(BACKGROUND_LAYER)));
        }
        Self {
            shared: Shared::from_controller(&c),
            tabs: vec![DocumentTab::new(1, c, None, TabName::Untitled(1))],
            active: 0,
            next_id: 2,
            untitled: 1,
            recent: VecDeque::new(),
            recent_store: None,
            text,
        }
    }
}
#[cfg(feature = "test-support")]
impl std::ops::Deref for Workspace {
    type Target = Controller;

    #[allow(clippy::expect_used, reason = "test-support only")]
    fn deref(&self) -> &Controller {
        self.active()
            .expect("test-support Deref requires an open tab")
    }
}

#[cfg(feature = "test-support")]
impl std::ops::DerefMut for Workspace {
    #[allow(clippy::expect_used, reason = "test-support only")]
    fn deref_mut(&mut self) -> &mut Controller {
        self.active_mut()
            .expect("test-support Deref requires an open tab")
    }
}
impl Workspace {
    /// The locale used to word tab names, titles and statuses.
    pub(crate) fn text(&self) -> &Localizer {
        &self.text
    }
    pub(crate) fn set_text(&mut self, text: Localizer) {
        self.text = text;
    }
    /// A tab's name in the window's locale.
    pub fn tab_name(&self, name: &TabName) -> String {
        match name {
            TabName::File(name) => name.clone(),
            TabName::Untitled(1) => self.text.text("untitled").into(),
            TabName::Untitled(number) => self
                .text
                .format("untitled_numbered", &[("number", &number.to_string())]),
        }
    }
    pub fn with_recent_store(path: Option<PathBuf>) -> Self {
        use std::io::Read;
        let mut workspace = Self {
            recent_store: path,
            ..Self::default()
        };
        if let Some(path) = &workspace.recent_store
            && let Ok(file) = std::fs::File::open(path)
        {
            let mut bytes = Vec::new();
            if file.take(256 * 1024 + 1).read_to_end(&mut bytes).is_ok()
                && bytes.len() <= 256 * 1024
                && let Ok(paths) = serde_json::from_slice::<Vec<String>>(&bytes)
            {
                for path in paths
                    .into_iter()
                    .take(10)
                    .filter(|p| p.len() <= 32768)
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                {
                    if !workspace.recent.contains(&path) {
                        workspace.recent.push_back(path)
                    }
                }
            }
        }
        workspace
    }
    fn persist_recent(&self) {
        use std::io::Write;
        let Some(path) = &self.recent_store else {
            return;
        };
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let parent = path.parent().ok_or("recent-files path has no parent")?;
            std::fs::create_dir_all(parent)?;
            let paths: Vec<_> = self.recent.iter().filter_map(|p| p.to_str()).collect();
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            serde_json::to_writer(&mut file, &paths)?;
            file.flush()?;
            file.as_file().sync_all()?;
            file.persist(path)?;
            Ok(())
        })();
        if result.is_err() {
            eprintln!("Recent files could not be persisted; the image save is unaffected.")
        }
    }
    pub fn tabs(&self) -> &[DocumentTab] {
        &self.tabs
    }
    pub fn active_tab(&self) -> Option<&DocumentTab> {
        self.tabs.get(self.active)
    }
    /// The explicit read access to the current document controller, or `None` with no tab.
    pub fn active(&self) -> Option<&Controller> {
        self.active_tab().map(|tab| &tab.controller)
    }

    /// The explicit write access to the current document controller, or `None` with no tab.
    pub fn active_mut(&mut self) -> Option<&mut Controller> {
        self.tabs
            .get_mut(self.active)
            .map(|tab| &mut tab.controller)
    }

    pub fn active_id(&self) -> Option<u32> {
        self.active_tab().map(|t| t.id)
    }
    pub fn has_document(&self) -> bool {
        !self.tabs.is_empty()
    }
    pub fn recent(&self) -> &VecDeque<PathBuf> {
        &self.recent
    }
    pub fn clear_recent(&mut self) {
        self.recent.clear();
        self.persist_recent()
    }
    pub fn any_dirty(&self) -> bool {
        self.tabs.iter().any(DocumentTab::dirty)
    }
    /// Returns live tool settings when a tab is open, or the stored workspace settings.
    pub fn settings(&self) -> ToolSettings {
        self.active_tab()
            .map_or(self.shared.settings, |tab| tab.controller.settings())
    }

    /// Returns live colors when a tab is open, or the stored workspace colors.
    pub fn colors(&self) -> ColorState {
        self.active_tab()
            .map_or(self.shared.colors, |tab| tab.controller.colors())
    }

    /// Returns Secondary for the New dialog, including when all tabs are closed.
    pub fn secondary_color(&self) -> Color {
        self.colors().secondary
    }

    /// Returns the active tab's shape kind or the stored workspace choice.
    pub fn shape_kind(&self) -> ShapeKind {
        self.active_tab()
            .map_or(self.shared.shape_kind, |tab| tab.controller.shape_kind())
    }

    /// Returns the active tab's corner radius or the stored workspace value in pixels.
    pub fn corner_radius(&self) -> f64 {
        self.active_tab().map_or(self.shared.corner_radius, |tab| {
            tab.controller.corner_radius()
        })
    }

    /// Returns the shared shape mode even when there is no active tab.
    pub(crate) fn shape_mode(&self) -> hoshi_controller::ShapeMode {
        self.settings().shape.mode
    }

    /// Applies one settings-only edit, using a scratch controller when no tab is open.
    /// The edit must leave settings intact on error and must not edit the document.
    pub fn edit_tool(
        &mut self,
        edit: impl FnOnce(&mut Controller) -> Result<(), ControllerError>,
    ) -> Result<(), WorkspaceError> {
        self.shared = if let Some(tab) = self.tabs.get_mut(self.active) {
            edit(&mut tab.controller)?;
            Shared::from_controller(&tab.controller)
        } else {
            let mut scratch = Controller::default();
            self.shared.apply(&mut scratch)?;
            edit(&mut scratch)?;
            Shared::from_controller(&scratch)
        };
        Ok(())
    }

    /// Stores validated tool settings after the active tab accepts them.
    pub fn set_settings(&mut self, settings: ToolSettings) -> Result<(), WorkspaceError> {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_settings(settings)?;
        }
        self.shared.settings = settings;
        Ok(())
    }

    /// Stores colors and selection after the active tab accepts them.
    pub fn set_colors(&mut self, colors: ColorState) -> Result<(), WorkspaceError> {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_colors(colors)?;
        }
        self.shared.colors = colors;
        Ok(())
    }

    /// Stores the shape kind after the active tab accepts it.
    pub fn set_shape_kind(&mut self, kind: ShapeKind) -> Result<(), WorkspaceError> {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_shape_kind(kind)?;
        }
        self.shared.shape_kind = kind;
        Ok(())
    }

    /// Rejects out-of-range edits before the controller can cap the radius.
    pub fn set_corner_radius(&mut self, radius: f64) -> Result<(), WorkspaceError> {
        if !(0.0..=1000.0).contains(&radius) {
            return Err(ControllerError::InvalidInput.into());
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_corner_radius(radius)?;
        }
        self.shared.corner_radius = radius;
        Ok(())
    }

    fn shared_settings(&self) -> Shared {
        self.active_tab()
            .map_or(self.shared, |tab| Shared::from_controller(&tab.controller))
    }

    fn finish(&mut self) -> Result<(), ControllerError> {
        if let Some(controller) = self.active_mut() {
            controller.pointer_up()?;
            controller.commit()?;
        }
        Ok(())
    }
    fn release_active_caches(&mut self) {
        if let Some(controller) = self.active_mut() {
            controller.release_caches();
        }
    }

    pub fn activate(&mut self, id: u32) -> Result<(), WorkspaceError> {
        let index = self
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or(WorkspaceError::MissingDocument)?;
        if index == self.active {
            return Ok(());
        }
        self.release_active_caches();
        self.finish()?;
        self.shared = self.shared_settings();
        self.shared.apply(&mut self.tabs[index].controller)?;
        self.active = index;
        Ok(())
    }
    pub fn cycle(&mut self, backward: bool) -> Result<(), WorkspaceError> {
        if self.tabs.is_empty() {
            return Ok(());
        }
        let index = if backward {
            (self.active + self.tabs.len() - 1) % self.tabs.len()
        } else {
            (self.active + 1) % self.tabs.len()
        };
        self.activate(self.tabs[index].id)
    }
    pub fn new_image(
        &mut self,
        width: u32,
        height: u32,
        resolution: f64,
        background: Color,
    ) -> Result<(), ControllerError> {
        if self.tabs.len() >= MAX_DOCUMENTS || self.next_id >= i32::MAX as u32 {
            return Err(ControllerError::InvalidInput);
        }
        let document = Document::new_with_background(width, height, resolution, background)
            .map_err(ControllerError::from)?
            .with_layer_name(self.text.text(BACKGROUND_LAYER));
        self.release_active_caches();
        self.add(document, None)
            .map_err(|_| ControllerError::InvalidInput)?;
        Ok(())
    }

    /// Opens the pixels in an untitled tab and discards it if paste or commit fails.
    pub fn new_image_from_pixels(&mut self, pixels: &PixelStore) -> Result<(), ControllerError> {
        let previous = self.active;
        // Match the New Image dialog's default resolution.
        self.new_image(pixels.width(), pixels.height(), 96.0, Color::TRANSPARENT)?;
        let result = self
            .active_mut()
            .ok_or(ControllerError::InvalidInput)
            .and_then(|active| {
                active.paste(pixels)?;
                active.commit().map(drop)
            });
        if result.is_err() {
            // new_image appended this tab. Restore the exact previous tab without
            // propagating the paste tool to it through close_discard.
            self.tabs.pop();
            self.active = previous;
            self.next_id -= 1;
            self.untitled -= 1;
        }
        result
    }

    fn add(&mut self, document: Document, path: Option<PathBuf>) -> Result<u32, WorkspaceError> {
        if self.tabs.len() >= MAX_DOCUMENTS || self.next_id >= i32::MAX as u32 {
            return Err(WorkspaceError::DocumentLimit);
        }
        self.finish()?;
        self.shared = self.shared_settings();
        let mut c = Controller::default();
        self.shared.apply(&mut c)?;
        c.replace_document(document);
        let name = if let Some(path) = &path {
            TabName::File(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            )
        } else {
            self.untitled += 1;
            TabName::Untitled(self.untitled)
        };
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(DocumentTab::new(id, c, path, name));
        self.active = self.tabs.len() - 1;
        Ok(id)
    }
    pub fn open_path(&mut self, path: &Path) -> Result<u32, WorkspaceError> {
        let path = files::absolute_path(path)?;
        if let Some(id) = self
            .tabs
            .iter()
            .find(|t| t.path.as_ref() == Some(&path))
            .map(|t| t.id)
        {
            self.activate(id)?;
            return Ok(id);
        }
        if self.tabs.len() >= MAX_DOCUMENTS {
            return Err(WorkspaceError::OpenLimit);
        }
        // Decoding and committing pending edits share the render budget.
        // If loading fails, the active tab rebuilds its cache on the next render.
        self.release_active_caches();
        let document = files::load(&path, self.text.text(BACKGROUND_LAYER))?;
        let id = self.add(document, Some(path.clone()))?;
        self.remember(path);
        Ok(id)
    }
    fn remember(&mut self, path: PathBuf) {
        self.recent.retain(|p| p != &path);
        self.recent.push_front(path);
        self.recent.truncate(10);
        self.persist_recent();
    }
    pub fn requires_flatten(&self, format: FileFormat) -> bool {
        if format == FileFormat::Project {
            return false;
        }
        let Some(controller) = self.active() else {
            return false;
        };
        let d = controller.document();
        d.layers().len() > 1
            || !d.layers()[0].visible()
            || d.layers()[0].opacity() != 255
            || (format == FileFormat::Jpeg && d.has_transparency())
    }
    pub fn save_to(
        &mut self,
        path: &Path,
        quality: u8,
        allow_flatten: bool,
    ) -> Result<(), WorkspaceError> {
        let controller = self.active().ok_or(WorkspaceError::NoDocument)?;
        controller.check_save_preview()?;
        let document = controller.document();
        let path = files::absolute_path(path)?;
        let format = FileFormat::for_path(&path)?;
        if self
            .tabs
            .iter()
            .enumerate()
            .any(|(i, t)| i != self.active && t.path.as_ref() == Some(&path))
        {
            return Err(WorkspaceError::PathOpenInAnotherTab);
        }
        if self.requires_flatten(format) && !allow_flatten {
            return Err(WorkspaceError::FlattenRequired);
        }
        format.check_rgba_size(document.width(), document.height())?;
        if format == FileFormat::Jpeg && document.resolution().round() > 65535. {
            return Err(WorkspaceError::JpegDensityTooHigh);
        }
        if format == FileFormat::Jpeg && (document.width() > 65535 || document.height() > 65535) {
            return Err(WorkspaceError::JpegDimensionsTooLarge);
        }
        self.finish()?;
        let flatten = self.requires_flatten(format);
        let tab = self
            .tabs
            .get_mut(self.active)
            .ok_or(WorkspaceError::NoDocument)?;
        if flatten {
            let background =
                (format == FileFormat::Jpeg).then_some(Color::rgba(255, 255, 255, 255));
            tab.controller.flatten_for_export(background)?;
        }
        if let Err(error) = files::save_atomic(&path, tab.controller.document(), format, quality) {
            if flatten {
                // If rollback fails, leave the flatten undoable and report the save error.
                let _ = tab.controller.undo();
            }
            return Err(error.into());
        }
        tab.path = Some(path.clone());
        tab.name = TabName::File(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        );
        tab.jpeg_quality = quality.clamp(1, 100);
        tab.mark_saved();
        self.remember(path);
        Ok(())
    }
    pub fn close_discard(&mut self, id: u32) -> Result<(), WorkspaceError> {
        let index = self
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or(WorkspaceError::MissingDocument)?;
        if index == self.active {
            let shared = self.shared_settings();
            let next = if index + 1 < self.tabs.len() {
                self.tabs.get_mut(index + 1)
            } else {
                index
                    .checked_sub(1)
                    .and_then(|previous| self.tabs.get_mut(previous))
            };
            if let Some(tab) = next {
                shared.apply(&mut tab.controller)?;
            }
            self.release_active_caches();
            self.shared = shared;
            self.tabs.remove(index);
            self.active = index.min(self.tabs.len().saturating_sub(1));
        } else {
            self.tabs.remove(index);
            if index < self.active {
                self.active -= 1
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod locale_tests {
    use super::{TabName, Workspace};
    use crate::localization::{Localizer, select_preferred};

    #[test]
    fn untitled_tab_names_follow_the_selected_locale() {
        let mut workspace = Workspace::default();
        workspace.set_text(Localizer::new(&select_preferred(["es-ES"])));
        assert_eq!(workspace.tab_name(&TabName::Untitled(1)), "Sin título");
        assert_eq!(workspace.tab_name(&TabName::Untitled(3)), "Sin título 3");
        assert_eq!(workspace.tab_name(&TabName::File("a.png".into())), "a.png");
        workspace.set_text(Localizer::new(&select_preferred(["en-US"])));
        assert_eq!(workspace.tab_name(&TabName::Untitled(2)), "Untitled 2");
    }

    #[test]
    fn new_and_opened_images_name_their_layer_in_the_selected_locale() {
        let mut workspace = Workspace::default();
        workspace.set_text(Localizer::new(&select_preferred(["es-ES"])));
        workspace
            .new_image(4, 4, 96., hoshi_core::Color::TRANSPARENT)
            .unwrap();
        assert_eq!(
            workspace.active().unwrap().document().layers()[0].name(),
            "Fondo"
        );
        let dir = std::env::temp_dir().join(format!("hoshi-layer-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("flat.png");
        image::RgbaImage::new(2, 2).save(&png).unwrap();
        workspace.open_path(&png).unwrap();
        assert_eq!(
            workspace.active().unwrap().document().layers()[0].name(),
            "Fondo"
        );
        workspace.set_text(Localizer::new(&select_preferred(["en-US"])));
        workspace
            .new_image(4, 4, 96., hoshi_core::Color::TRANSPARENT)
            .unwrap();
        assert_eq!(
            workspace.active().unwrap().document().layers()[0].name(),
            "Background"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::Workspace;
    use hoshi_controller::{ColorSlot, ColorState, PreviewImage, SampleSize};
    use hoshi_core::{Color, FillPattern, Hardness, ShapeKind, Spacing, memory_usage};

    // Isolate the process-wide memory budget from parallel tests.
    fn run_in_child(test: &str) -> bool {
        if std::env::var_os("HOSHI_TAB_CACHE_CHILD").is_some() {
            return false;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg(format!("workspace::tests::{test}"))
            .env("HOSHI_TAB_CACHE_CHILD", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "isolated test `{test}` failed:\n{stdout}\n{stderr}"
        );
        assert!(
            stdout.lines().any(|line| line.trim() == "running 1 test"),
            "expected exactly one test for `{test}`:\n{stdout}"
        );
        true
    }

    #[test]
    fn failed_image_paste_restores_the_active_tab_even_when_it_was_not_last() {
        if run_in_child("failed_image_paste_restores_the_active_tab_even_when_it_was_not_last") {
            return;
        }
        let mut workspace = Workspace::default();
        let first = workspace.active_id().unwrap();
        workspace.new_image(1, 1, 96., Color::TRANSPARENT).unwrap();
        workspace.activate(first).unwrap();
        let pixels = hoshi_core::PixelStore::new(512, 512, Color::rgba(1, 2, 3, 255));
        // A blank tab needs no pixel tiles, but pasting the image does.
        let reservation =
            hoshi_core::MemoryReservation::new(hoshi_core::memory_budget() - memory_usage())
                .unwrap();
        let result = workspace.new_image_from_pixels(&pixels);
        drop(reservation);
        assert!(result.is_err());
        assert_eq!(workspace.tabs().len(), 2);
        assert_eq!(workspace.active_id(), Some(first));
    }

    #[test]
    fn save_refuses_effect_preview_and_keeps_tab_dirty() {
        use super::{ControllerError, WorkspaceError};
        use hoshi_core::effects::{Effect, adjustments, defaults};
        use hoshi_core::{Document, Error, PixelStore};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.png");
        let mut workspace = Workspace::default();
        let red_image = || {
            let pixels = PixelStore::new(1, 1, Color::rgba(255, 0, 0, 255));
            Document::from_pixels(1, 1, 96., pixels).unwrap()
        };
        workspace
            .active_mut()
            .unwrap()
            .replace_document(red_image());
        let saved = dir.path().join("saved.png");
        workspace.save_to(&saved, 95, true).unwrap();
        assert!(!workspace.active_tab().unwrap().dirty());

        let mut document = red_image();
        let invert = &adjustments()[3];
        document
            .begin_effect(invert, defaults(invert.schema()))
            .unwrap();
        workspace.active_mut().unwrap().replace_document(document);

        assert!(matches!(
            workspace.save_to(&path, 95, true),
            Err(WorkspaceError::Controller(ControllerError::Core(
                Error::ActiveEffect
            )))
        ));
        assert!(!path.exists());
        let tab = workspace.active_tab().unwrap();
        assert!(tab.dirty());
        assert!(tab.controller.document().has_effect_preview());
        assert_eq!(
            tab.path.as_deref(),
            Some(saved.canonicalize().unwrap().as_path())
        );
    }

    #[test]
    fn opening_releases_cache_before_loading() {
        use super::{FileError, FileFormat, files};
        use hoshi_core::{Document, PixelStore, ProjectError, configure_memory_budget};

        if run_in_child("opening_releases_cache_before_loading") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.hoshi");
        let pixels = (0..512 * 512)
            .map(|i| Color::rgba((i % 251) as u8, 20, 30, 255))
            .collect();
        let store = PixelStore::from_vec(512, 512, pixels).unwrap();
        let document = Document::from_pixels(512, 512, 96., store).unwrap();
        files::save_atomic(&path, &document, FileFormat::Project, 95).unwrap();
        drop(document);

        // Leave 128 KiB beyond the 1 MiB project, less than the rendered cache.
        configure_memory_budget(1152 * 1024).unwrap();
        let mut workspace = Workspace::default();
        workspace
            .active()
            .unwrap()
            .cached_document_into::<PreviewImage>();
        assert!(matches!(
            files::load(&path, "Background"),
            Err(FileError::InvalidProject(ProjectError::MemoryLimit))
        ));
        let id = workspace.open_path(&path).unwrap();
        assert_eq!(workspace.active_id(), Some(id));
        assert_eq!(workspace.tabs().len(), 2);
    }

    #[test]
    fn failed_open_preserves_the_active_tab_and_its_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.hoshi");
        std::fs::write(&path, b"invalid").unwrap();
        let mut workspace = Workspace::default();
        workspace
            .new_image(32, 32, 96., Color::rgba(10, 20, 30, 255))
            .unwrap();
        let id = workspace.active_id();
        let render = |w: &Workspace| w.active().unwrap().cached_document_into::<PreviewImage>();
        let before = render(&workspace);
        assert!(workspace.open_path(&path).is_err());
        assert_eq!(workspace.active_id(), id);
        assert_eq!(workspace.tabs().len(), 2);
        assert_eq!(render(&workspace).rgba, before.rgba);
    }

    fn start_stroke(workspace: &mut Workspace) {
        let controller = workspace.active_mut().unwrap();
        controller.set_tool(hoshi_controller::Tool::Brush).unwrap();
        controller.pointer_down(4.5, 8.5).unwrap();
        controller.pointer_move(20.5, 8.5).unwrap();
        assert!(controller.document().has_active_stroke());
    }

    #[test]
    fn direct_save_releases_cache_before_committing_stroke() {
        if run_in_child("direct_save_releases_cache_before_committing_stroke") {
            return;
        }
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state) = crate::create_app().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("direct.hoshi");
        {
            let mut workspace = state.borrow_mut();
            workspace
                .new_image(512, 512, 96., Color::TRANSPARENT)
                .unwrap();
            workspace.save_to(&path, 95, false).unwrap();
            start_stroke(&mut workspace);
            let before = memory_usage();
            workspace
                .active()
                .unwrap()
                .cached_document_into::<PreviewImage>();
            assert!(memory_usage() > before);
        }
        let reservation =
            hoshi_core::MemoryReservation::new(hoshi_core::memory_budget() - memory_usage())
                .unwrap();
        ui.invoke_file_action(crate::FileAction::Save);
        drop(reservation);

        assert!(ui.get_file_error().is_empty(), "{}", ui.get_file_error());
        let workspace = state.borrow();
        assert!(!workspace.active_tab().unwrap().dirty());
        assert_eq!(workspace.active().unwrap().document().undo_len(), 1);
        let saved = super::files::load(&path, "Background").unwrap();
        assert_ne!(saved.sampler(false).pixel(10, 8), Color::TRANSPARENT);
    }

    #[test]
    fn save_all_includes_a_clean_tab_with_an_active_stroke() {
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state) = crate::create_app().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.hoshi");
        let second = dir.path().join("second.hoshi");
        {
            let mut workspace = state.borrow_mut();
            let paint_saved_tab = |workspace: &mut Workspace, path: &std::path::Path| {
                workspace
                    .new_image(64, 64, 96., Color::TRANSPARENT)
                    .unwrap();
                workspace.save_to(path, 95, false).unwrap();
                assert!(!workspace.active_tab().unwrap().dirty());
                start_stroke(workspace);
            };
            paint_saved_tab(&mut workspace, &first);
            workspace.active_mut().unwrap().pointer_up().unwrap();
            assert!(workspace.active_tab().unwrap().dirty());
            paint_saved_tab(&mut workspace, &second);
        }
        ui.invoke_file_action(crate::FileAction::SaveAll);

        assert!(ui.get_file_error().is_empty(), "{}", ui.get_file_error());
        assert!(!state.borrow().any_dirty());
        for path in [first, second] {
            let saved = super::files::load(&path, "Background").unwrap();
            assert_ne!(saved.sampler(false).pixel(10, 8), Color::TRANSPARENT);
        }
    }

    #[test]
    fn failed_prepare_preserves_shift_constrained_pixel_drag_for_retry() {
        use hoshi_controller::{HandleKind, ResizeHandle, Tool};

        if run_in_child("failed_prepare_preserves_shift_constrained_pixel_drag_for_retry") {
            return;
        }
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state) = crate::create_app().unwrap();
        let preview = {
            let mut workspace = state.borrow_mut();
            workspace
                .new_image(160, 120, 96., Color::rgba(10, 20, 30, 255))
                .unwrap();
            let controller = workspace.active_mut().unwrap();
            controller.select_all().unwrap();
            controller.set_tool(Tool::MovePixels).unwrap();
            let corner = controller
                .handle_positions()
                .into_iter()
                .find(|h| h.kind == HandleKind::Resize(ResizeHandle::BottomRight))
                .unwrap();
            controller.set_aspect_lock(true).unwrap();
            controller.pointer_down(corner.x, corner.y).unwrap();
            controller
                .pointer_move(corner.x - 80., corner.y - 12.)
                .unwrap();
            controller.release_caches();
            controller.handle_positions()
        };
        let reservation =
            hoshi_core::MemoryReservation::new(hoshi_core::memory_budget() - memory_usage())
                .unwrap();
        ui.invoke_open_document("missing.hoshi".into());
        drop(reservation);

        let mut workspace = state.borrow_mut();
        assert_eq!(
            ui.get_file_error(),
            workspace.text().text("error_memory_limit")
        );
        let controller = workspace.active_mut().unwrap();
        assert!(controller.aspect_lock());
        assert_eq!(controller.handle_positions(), preview);
        controller.pointer_up().unwrap();
        assert!(controller.has_floating());
        assert_eq!(controller.handle_positions(), preview);
    }

    #[test]
    fn tab_callback_releases_cache_before_committing_stroke() {
        if run_in_child("tab_callback_releases_cache_before_committing_stroke") {
            return;
        }
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state) = crate::create_app().unwrap();
        let first = state.borrow().active_id().unwrap();
        {
            let mut workspace = state.borrow_mut();
            workspace
                .new_image(512, 512, 96., Color::TRANSPARENT)
                .unwrap();
            start_stroke(&mut workspace);
            let controller = workspace.active().unwrap();
            let before = memory_usage();
            controller.cached_document_into::<PreviewImage>();
            assert!(memory_usage() > before);
        }
        let reservation =
            hoshi_core::MemoryReservation::new(hoshi_core::memory_budget() - memory_usage())
                .unwrap();
        ui.invoke_activate_document(first.cast_signed());
        drop(reservation);

        let workspace = state.borrow();
        assert!(ui.get_file_error().is_empty());
        assert_eq!(workspace.active_id(), Some(first));
        let painted = &workspace.tabs()[1];
        assert!(painted.dirty());
        assert_eq!(painted.controller.document().undo_len(), 1);
        assert!(!painted.controller.document().has_active_stroke());
    }

    #[test]
    fn open_callback_reports_stroke_failure_before_loading() {
        if run_in_child("open_callback_reports_stroke_failure_before_loading") {
            return;
        }
        i_slint_backend_testing::init_no_event_loop();
        let (ui, state) = crate::create_app().unwrap();
        let first = state.borrow().active_id();
        start_stroke(&mut state.borrow_mut());
        state.borrow_mut().active_mut().unwrap().release_caches();
        let reservation =
            hoshi_core::MemoryReservation::new(hoshi_core::memory_budget() - memory_usage())
                .unwrap();
        ui.invoke_open_document("missing.hoshi".into());
        drop(reservation);

        let workspace = state.borrow();
        assert_eq!(
            ui.get_file_error(),
            workspace.text().text("error_memory_limit")
        );
        assert_eq!(workspace.active_id(), first);
        assert!(!workspace.any_dirty());
        assert_eq!(workspace.active().unwrap().document().undo_len(), 0);
    }

    #[test]
    fn switching_tabs_releases_background_cache() {
        if run_in_child("switching_tabs_releases_background_cache") {
            return;
        }
        let mut workspace = Workspace::default();
        let first = workspace.active_id().unwrap();
        workspace
            .new_image(32, 32, 96., Color::rgba(10, 20, 30, 255))
            .unwrap();
        let second = workspace.active_id().unwrap();
        let render = |w: &Workspace| w.active().unwrap().cached_document_into::<PreviewImage>();
        let baseline = memory_usage();
        let before = render(&workspace);
        assert!(memory_usage() > baseline);
        workspace.activate(first).unwrap();
        assert_eq!(memory_usage(), baseline);
        workspace.activate(second).unwrap();
        assert_eq!(render(&workspace).rgba, before.rgba);
    }

    #[test]
    fn active_accessors_follow_tab_switches_and_last_close() {
        let mut workspace = Workspace::default();
        let first = workspace.active_id().unwrap();
        workspace.new_image(4, 4, 96., Color::TRANSPARENT).unwrap();
        let second = workspace.active_id().unwrap();
        workspace
            .active_mut()
            .unwrap()
            .rename_layer("second")
            .unwrap();
        assert_eq!(
            workspace.active().unwrap().document().layers()[0].name(),
            "second"
        );

        workspace.activate(first).unwrap();
        assert_eq!(workspace.active().unwrap().document().width(), 512);
        workspace.close_discard(first).unwrap();
        assert_eq!(workspace.active().unwrap().document().width(), 4);
        workspace.close_discard(second).unwrap();
        assert!(workspace.active().is_none());
        assert!(workspace.active_mut().is_none());
    }

    #[test]
    fn tool_edits_update_the_active_tab_and_shared_settings() {
        let mut workspace = Workspace::default();
        workspace.edit_tool(|c| c.set_brush_hardness(40)).unwrap();
        let settings = workspace.settings();
        assert_eq!(settings.brush.hardness.get(), 40);
        assert_eq!(
            workspace.active_tab().unwrap().controller.settings(),
            settings
        );
        assert_eq!(workspace.shared.settings, settings);

        assert!(workspace.edit_tool(|c| c.set_brush_hardness(101)).is_err());
        assert_eq!(
            workspace.active_tab().unwrap().controller.settings(),
            settings
        );
        assert_eq!(workspace.shared.settings, settings);
    }

    #[test]
    fn tool_edits_without_tabs_are_inherited() {
        let mut workspace = Workspace::default();
        let id = workspace.active_id().unwrap();
        workspace.close_discard(id).unwrap();
        workspace.edit_tool(|c| c.set_brush_hardness(40)).unwrap();
        let settings = workspace.settings();
        assert_eq!(settings.brush.hardness.get(), 40);
        assert!(workspace.edit_tool(|c| c.set_brush_hardness(101)).is_err());
        assert_eq!(workspace.settings(), settings);
        assert!(workspace.active().is_none());

        workspace.new_image(4, 4, 96., Color::TRANSPARENT).unwrap();
        assert_eq!(
            workspace.active_tab().unwrap().controller.settings(),
            settings
        );
    }

    #[test]
    fn active_controller_writes_are_visible_and_pass_to_new_tabs() {
        let mut workspace = Workspace::default();
        let mut settings = workspace.settings();
        settings.brush.hardness = Hardness::new(40).unwrap();
        workspace.set_settings(settings).unwrap();
        assert_eq!(
            workspace.active_tab().unwrap().controller.settings(),
            settings
        );
        assert_eq!(workspace.settings(), settings);

        workspace
            .active_mut()
            .unwrap()
            .set_brush_hardness(55)
            .unwrap();
        assert_eq!(workspace.settings().brush.hardness.get(), 55);
        assert!(
            workspace
                .active_mut()
                .unwrap()
                .set_brush_hardness(101)
                .is_err()
        );
        assert_eq!(workspace.settings().brush.hardness.get(), 55);
        assert_eq!(workspace.shared.settings, settings);
        workspace.new_image(4, 4, 96., Color::TRANSPARENT).unwrap();
        let tab = workspace.active_tab().unwrap();
        assert_eq!(tab.controller.settings().brush.hardness.get(), 55);
        assert_eq!(workspace.settings().brush.hardness.get(), 55);
    }

    #[test]
    fn no_tab_settings_are_stored() {
        let mut workspace = Workspace::default();
        let id = workspace.active_id().unwrap();
        let defaults = workspace.shared_settings();
        let mut settings = defaults.settings;
        settings.brush.hardness = Hardness::new(40).unwrap();
        let colors = ColorState {
            primary: Color::rgba(12, 34, 56, 255),
            ..defaults.colors
        };
        workspace.set_colors(colors).unwrap();
        workspace.set_shape_kind(ShapeKind::Ellipse).unwrap();
        workspace.close_discard(id).unwrap();
        workspace.set_settings(settings).unwrap();
        assert_eq!(workspace.settings(), settings);
        assert_eq!(workspace.colors(), colors);
        assert_eq!(workspace.shape_kind(), ShapeKind::Ellipse);

        assert!(workspace.active().is_none());
        workspace.new_image(4, 4, 96., Color::TRANSPARENT).unwrap();
        assert_eq!(
            workspace.active_tab().unwrap().controller.settings(),
            settings
        );
        assert_eq!(workspace.active_tab().unwrap().controller.colors(), colors);
        assert_eq!(workspace.shape_kind(), ShapeKind::Ellipse);
    }

    #[test]
    fn complete_drawing_settings_follow_the_active_tab_and_survive_no_tabs() {
        let mut workspace = Workspace::default();
        let first = workspace.active_id().unwrap();
        let mut settings = workspace.settings();
        settings.brush.hardness = Hardness::new(40).unwrap();
        settings.brush.spacing = Spacing::new(300).unwrap();
        settings.brush.fill = FillPattern::Horizontal;
        settings.brush.smoothing = true;
        settings.picker.size = SampleSize::Square5;
        let colors = ColorState {
            primary: Color::rgba(255, 0, 0, 255),
            secondary: Color::rgba(0, 0, 255, 255),
            slot: ColorSlot::Secondary,
        };
        workspace.set_settings(settings).unwrap();
        workspace.set_colors(colors).unwrap();
        workspace.set_shape_kind(ShapeKind::Ellipse).unwrap();

        let assert_shared = |workspace: &Workspace| {
            assert_eq!(workspace.settings(), settings);
            assert_eq!(workspace.colors(), colors);
            assert_eq!(workspace.shape_kind(), ShapeKind::Ellipse);
        };

        workspace.new_image(4, 4, 96., Color::TRANSPARENT).unwrap();
        let second = workspace.active_id().unwrap();
        assert_ne!(first, second);
        assert_shared(&workspace);
        workspace.activate(first).unwrap();
        assert_eq!(workspace.active_id(), Some(first));
        assert_shared(&workspace);
        workspace.close_discard(first).unwrap();
        assert_eq!(workspace.active_id(), Some(second));
        assert_shared(&workspace);
        workspace.close_discard(second).unwrap();
        assert!(!workspace.has_document());
        workspace.new_image(4, 4, 96., Color::TRANSPARENT).unwrap();
        assert_shared(&workspace);
    }
}
