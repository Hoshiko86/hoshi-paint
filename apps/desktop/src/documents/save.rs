use super::{Goal, Manager, SaveRequest};
use crate::{AppWindow, files::FileFormat, refresh as refresh_app};
use hoshi_controller::convert;
use slint::ComponentHandle;
use std::path::{Path, PathBuf};

impl Manager {
    fn saved(&self, ui: &AppWindow, id: u32, path: &Path) {
        let goal = self.flow.borrow().goal;
        if let Some(goal) = goal {
            self.flow.borrow_mut().queue.pop_front();
            if goal != Goal::SaveAll {
                // A flat file can be written even if the flatten checkpoint fails.
                if self
                    .state
                    .borrow()
                    .tabs()
                    .iter()
                    .any(|tab| tab.id == id && tab.dirty())
                {
                    self.error(
                        ui,
                        self.text.format(
                            "save_flattened_still_open",
                            &[("path", &path.display().to_string())],
                        ),
                    );
                    return;
                }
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
    pub(super) fn save(&self, ui: &AppWindow, force_as: bool) {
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
        if !self.prepare(ui) {
            return;
        }
        let path = if !force_as && existing.is_some() {
            existing
        } else {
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
    pub(super) fn save_path(&self, ui: &AppWindow, id: u32, path: PathBuf) {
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
    pub(super) fn write(&self, ui: &AppWindow, id: u32, path: PathBuf, flatten: bool) {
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
            Ok(()) => self.saved(ui, id, &path),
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
}
