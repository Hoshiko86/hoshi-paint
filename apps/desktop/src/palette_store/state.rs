use super::{
    PaletteLibrary, PaletteStoreError,
    io::{install, parse_palette, stage_file},
};
use hoshi_controller::palette::Palette;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

pub(super) const STATE_FILE: &str = "palette-state.json";

impl PaletteLibrary {
    pub(super) fn accept(&mut self, candidate: Self) -> Result<(), PaletteStoreError> {
        if let Some((temporary, path)) = candidate.stage_state()? {
            install(temporary, &path)?;
        }
        *self = candidate;
        Ok(())
    }
    pub(super) fn stage_state(
        &self,
    ) -> Result<Option<(tempfile::NamedTempFile, PathBuf)>, PaletteStoreError> {
        let Some(root) = &self.root else {
            return Ok(None);
        };
        fs::create_dir_all(root).map_err(PaletteStoreError::SettingsWrite)?;
        // Path serialization can fail for non-Unicode filenames. Keep that
        // fallible step outside json!, whose convenience conversion can panic.
        let selected_path = serde_json::to_value(&self.selected_path)
            .map_err(|_| PaletteStoreError::NonUnicodePath)?;
        let registered_paths = serde_json::to_value(&self.registered_paths)
            .map_err(|_| PaletteStoreError::NonUnicodePath)?;
        let state = json!({
            "version": 1,
            "current": self.current.to_paint_net(),
            "baseline": self.baseline.to_paint_net(),
            "title": self.title,
            "selected_path": selected_path,
            "default_selected": self.default_selected,
            "registered_paths": registered_paths,
        });
        let bytes =
            serde_json::to_vec_pretty(&state).map_err(|_| PaletteStoreError::SettingsInvalid)?;
        let path = root.join(STATE_FILE);
        Ok(Some((stage_file(&path, &bytes)?, path)))
    }
    pub(super) fn restore(&mut self, text: &str) -> Result<(), PaletteStoreError> {
        let state: Value =
            serde_json::from_str(text).map_err(|_| PaletteStoreError::SettingsInvalid)?;
        if state.get("version").and_then(Value::as_u64) != Some(1) {
            return Err(PaletteStoreError::SettingsVersion);
        }
        let palette = |name| -> Result<Palette, PaletteStoreError> {
            let text = state
                .get(name)
                .and_then(Value::as_str)
                .ok_or(PaletteStoreError::SettingsInvalid)?;
            parse_palette(text)
        };
        let current = palette("current")?;
        let baseline = palette("baseline")?;
        // Older files stored the built-in palette's English name; the built-in
        // palette is identified by `default_selected`, not its title.
        let title = state
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let selected_path: Option<PathBuf> = serde_json::from_value(
            state
                .get("selected_path")
                .cloned()
                .ok_or(PaletteStoreError::SettingsInvalid)?,
        )
        .map_err(|_| PaletteStoreError::SettingsInvalid)?;
        let registered_paths: Vec<PathBuf> = serde_json::from_value(
            state
                .get("registered_paths")
                .cloned()
                .ok_or(PaletteStoreError::SettingsInvalid)?,
        )
        .map_err(|_| PaletteStoreError::SettingsInvalid)?;
        self.default_selected = state
            .get("default_selected")
            .and_then(Value::as_bool)
            .ok_or(PaletteStoreError::SettingsInvalid)?;
        if !self.default_selected && title.is_none() {
            return Err(PaletteStoreError::SettingsInvalid);
        }
        self.current = current;
        self.baseline = baseline;
        self.title = if self.default_selected { None } else { title };
        self.selected_path = selected_path;
        self.registered_paths = registered_paths;
        Ok(())
    }
}
