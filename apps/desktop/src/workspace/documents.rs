use super::{BACKGROUND_LAYER, DocumentTab, MAX_DOCUMENTS, TabName, Workspace, WorkspaceError};
use crate::files::{self, FileFormat};
use hoshi_controller::{Color, Controller, ControllerError};
use hoshi_core::{Document, PixelStore};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

impl DocumentTab {
    fn save_flat(
        &mut self,
        path: &Path,
        format: FileFormat,
        quality: u8,
    ) -> Result<(), WorkspaceError> {
        let background = (format == FileFormat::Jpeg).then_some(Color::rgba(255, 255, 255, 255));
        let document = self.controller.document();
        // PixelStore reserves the staged tiles against the shared memory budget.
        let pixels = document
            .flattened_pixels(background)
            .map_err(ControllerError::from)?;
        // Share the staged tiles with the checkpoint after the write succeeds.
        let checkpoint_pixels = pixels.clone();
        let staged = Document::from_pixels(
            document.width(),
            document.height(),
            document.resolution(),
            pixels,
        )
        .map_err(ControllerError::from)?;
        files::save_atomic(path, &staged, format, quality)?;

        // A flatten checkpoint discards redo, so only attempt it after replacement.
        if self
            .controller
            .flatten_for_export_with(checkpoint_pixels)
            .is_ok()
        {
            self.mark_saved();
        } else {
            // The file is saved, but even a previously clean tab now differs from it.
            self.saved = staged.snapshot();
            *self.cache.get_mut() = (self.saved.clone(), false);
        }
        Ok(())
    }
}

impl Workspace {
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
        match self.check_open(path)? {
            ControlFlow::Break(id) => Ok(id),
            ControlFlow::Continue(path) => {
                let document = files::load(&path, self.text.text(BACKGROUND_LAYER))?;
                self.finish_open(path, document)
            }
        }
    }

    /// Activates an existing tab or returns the absolute path ready for decoding.
    pub(crate) fn check_open(
        &mut self,
        path: &Path,
    ) -> Result<ControlFlow<u32, PathBuf>, WorkspaceError> {
        let path = files::absolute_path(path)?;
        if let Some(id) = self
            .tabs
            .iter()
            .find(|t| t.path.as_ref() == Some(&path))
            .map(|t| t.id)
        {
            self.activate(id)?;
            return Ok(ControlFlow::Break(id));
        }
        if self.tabs.len() >= MAX_DOCUMENTS {
            return Err(WorkspaceError::OpenLimit);
        }
        // Decoding and committing pending edits share the render budget.
        // If loading fails, the active tab rebuilds its cache on the next render.
        self.release_active_caches();
        Ok(ControlFlow::Continue(path))
    }

    /// Adds a decoded document and records its checked path only on success.
    pub(crate) fn finish_open(
        &mut self,
        path: PathBuf,
        document: Document,
    ) -> Result<u32, WorkspaceError> {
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
            tab.save_flat(&path, format, quality)?;
        } else {
            files::save_atomic(&path, tab.controller.document(), format, quality)?;
            tab.mark_saved();
        }
        tab.path = Some(path.clone());
        tab.name = TabName::File(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        );
        tab.jpeg_quality = quality.clamp(1, 100);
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
