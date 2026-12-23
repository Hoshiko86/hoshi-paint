//! Palette library persistence, separate from image documents and undo history.
//!
//! Named palettes are Paint.NET-compatible text files. The session file keeps
//! unsaved edits and a saved baseline, so editing a loaded palette never silently
//! overwrites its original file. Every state change is prepared before replacing
//! the in-memory library.
mod io;

use hoshi_controller::{Color, palette::Palette};
use io::{
    absolute, atomic_write, identity, install, load_palette, parse_palette, read_bytes, read_text,
    stage_file,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STATE_FILE: &str = "palette-state.json";

/// Why a palette operation failed. Display is developer text; the adapter maps
/// each kind to catalog text (`error_text::palette`, #119).
#[derive(Debug, thiserror::Error)]
pub enum PaletteStoreError {
    /// The session settings file exists but cannot be read.
    #[error("cannot read palette settings: {0}")]
    SettingsRead(#[source] std::io::Error),
    /// The session settings file cannot be written or its folder created.
    #[error("cannot write palette settings: {0}")]
    SettingsWrite(#[source] std::io::Error),
    /// The session settings are malformed, incomplete or unserializable.
    #[error("palette settings are malformed or incomplete")]
    SettingsInvalid,
    /// The session settings use a version this build does not read.
    #[error("unsupported palette settings version")]
    SettingsVersion,
    /// A palette slot index outside 0..PALETTE_SIZE.
    #[error("palette slot out of range")]
    InvalidSlot,
    /// A saved-palette index outside the library list.
    #[error("saved palette index out of range")]
    InvalidSelection,
    /// A palette text line is not eight ARGB hexadecimal digits.
    #[error("palette line {line} is not eight ARGB hex digits")]
    InvalidColor { line: usize },
    /// No configuration root, so there is no palettes folder.
    #[error("palette storage is not configured")]
    NoStorage,
    /// A palette path cannot be stored because it is not Unicode.
    #[error("palette path is not Unicode")]
    NonUnicodePath,
    /// Palette text larger than `MAX_TEXT_BYTES`.
    #[error("palette text exceeds 1 MiB")]
    TooLarge,
    /// Palette text that is not UTF-8.
    #[error("palette text is not UTF-8")]
    NotUtf8,
    /// Save or export targeted the session settings file.
    #[error("destination is the palette settings file")]
    SettingsDestination,
    /// Save or export targeted a folder.
    #[error("destination is a folder")]
    IsFolder,
    /// Save or export targeted a read-only file.
    #[error("destination is read-only")]
    ReadOnly,
    /// Reading a palette file failed.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Writing a palette file failed.
    #[error("cannot write {}: {source}", path.display())]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The palettes folder cannot be created.
    #[error("cannot create palettes folder: {0}")]
    Folder(#[source] std::io::Error),
    /// The palettes folder cannot be listed.
    #[error("cannot list palettes folder: {0}")]
    List(#[source] std::io::Error),
    /// The working directory or another file-system query failed.
    #[error("palette file system error: {0}")]
    Io(#[from] std::io::Error),
    /// Saving failed and restoring the previous palette file failed too.
    #[error("{error}; restoring the palette file also failed: {rollback}")]
    RollbackFailed {
        error: Box<PaletteStoreError>,
        rollback: Box<PaletteStoreError>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedPalette {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct PaletteLibrary {
    root: Option<PathBuf>,
    current: Palette,
    baseline: Palette,
    /// `None` is the built-in palette, whose name the adapter localizes.
    title: Option<String>,
    selected_path: Option<PathBuf>,
    default_selected: bool,
    registered_paths: Vec<PathBuf>,
    entries: Vec<SavedPalette>,
}

impl PaletteLibrary {
    /// A library with no persistence, used when the configured one cannot open.
    pub fn in_memory() -> Self {
        Self {
            root: None,
            current: Palette::default(),
            baseline: Palette::default(),
            title: None,
            selected_path: None,
            default_selected: true,
            registered_paths: Vec::new(),
            entries: Vec::new(),
        }
    }

    pub fn open(config_root: Option<PathBuf>) -> Result<Self, PaletteStoreError> {
        let mut library = Self {
            root: config_root.map(|root| absolute(&root)).transpose()?,
            ..Self::in_memory()
        };
        if let Some(root) = &library.root {
            let path = root.join(STATE_FILE);
            match fs::metadata(&path) {
                Ok(_) => library.restore(&read_text(&path)?)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(error) => return Err(PaletteStoreError::SettingsRead(error)),
            }
        }
        library.refresh()?;
        Ok(library)
    }

    pub fn current(&self) -> &Palette {
        &self.current
    }
    /// The working palette's name; `None` for the built-in palette.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
    pub fn dirty(&self) -> bool {
        self.current != self.baseline
    }
    /// Custom palettes only; UI index zero is the built-in Default palette.
    pub fn entries(&self) -> &[SavedPalette] {
        &self.entries
    }
    pub fn selected_index(&self) -> i32 {
        if let Some(path) = &self.selected_path {
            self.entries
                .iter()
                .position(|entry| &entry.path == path)
                .and_then(|index| i32::try_from(index + 1).ok())
                .unwrap_or(-1)
        } else if self.default_selected {
            0
        } else {
            -1
        }
    }

    pub fn replace(&mut self, index: usize, color: Color) -> Result<(), PaletteStoreError> {
        let mut candidate = self.clone();
        candidate
            .current
            .replace(index, color)
            .map_err(|_| PaletteStoreError::InvalidSlot)?;
        self.accept(candidate)
    }
    pub fn reset(&mut self) -> Result<(), PaletteStoreError> {
        let mut candidate = self.clone();
        candidate.current = Palette::default();
        candidate.baseline = candidate.current.clone();
        candidate.title = None;
        candidate.selected_path = None;
        candidate.default_selected = true;
        self.accept(candidate)
    }
    pub fn select(&mut self, index: usize) -> Result<(), PaletteStoreError> {
        if index == 0 {
            return self.reset();
        }
        let entry = self
            .entries
            .get(index - 1)
            .ok_or(PaletteStoreError::InvalidSelection)?;
        let palette = load_palette(&entry.path)?;
        let mut candidate = self.clone();
        candidate.current = palette.clone();
        candidate.baseline = palette;
        candidate.title = Some(entry.name.clone());
        candidate.selected_path = Some(entry.path.clone());
        candidate.default_selected = false;
        self.accept(candidate)
    }
    /// Load into the working palette; subsequent edits never write this source.
    pub fn import(&mut self, path: &Path) -> Result<(), PaletteStoreError> {
        let palette = load_palette(path)?;
        let mut candidate = self.clone();
        candidate.current = palette;
        // An imported palette is unsaved work until explicitly saved into the
        // library. Keeping the old baseline also preserves meaningful dirty state.
        candidate.title = Some(palette_name(path));
        candidate.selected_path = None;
        candidate.default_selected = false;
        self.accept(candidate)
    }
    pub fn export(&self, path: &Path) -> Result<(), PaletteStoreError> {
        self.check_destination(path)?;
        atomic_write(path, self.current.to_paint_net().as_bytes())
    }
    pub fn save_as(&mut self, path: &Path) -> Result<(), PaletteStoreError> {
        let path = absolute(path)?;
        self.check_destination(&path)?;
        let mut candidate = self.clone();
        if !candidate.registered_paths.contains(&path) {
            candidate.registered_paths.push(path.clone());
        }
        candidate.selected_path = Some(path.clone());
        candidate.default_selected = false;
        candidate.title = Some(palette_name(&path));
        candidate.baseline = candidate.current.clone();
        candidate.refresh()?;
        // Include the new path even though its file has not been installed yet.
        if !candidate.entries.iter().any(|entry| entry.path == path) {
            candidate.entries.push(SavedPalette {
                name: palette_name(&path),
                path: path.clone(),
            });
            sort_entries(&mut candidate.entries);
        }
        // Stage both files before replacing either destination. If installing
        // session state fails, restore the named palette's prior contents.
        let state = candidate.stage_state()?;
        let previous = match fs::metadata(&path) {
            Ok(_) => Some(read_bytes(&path)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(PaletteStoreError::Read {
                    path: path.clone(),
                    source,
                });
            }
        };
        let palette = stage_file(&path, candidate.current.to_paint_net().as_bytes())?;
        install(palette, &path)?;
        if let Some((temporary, state_path)) = state
            && let Err(error) = install(temporary, &state_path)
        {
            let rollback = if let Some(bytes) = previous {
                atomic_write(&path, &bytes)
            } else {
                fs::remove_file(&path).map_err(|source| PaletteStoreError::Write {
                    path: path.clone(),
                    source,
                })
            };
            return match rollback {
                Ok(()) => Err(error),
                Err(rollback) => Err(PaletteStoreError::RollbackFailed {
                    error: Box::new(error),
                    rollback: Box::new(rollback),
                }),
            };
        }
        *self = candidate;
        Ok(())
    }
    /// Rescan the managed folder and explicitly registered external Save As files.
    /// Malformed palette contents are reported only when selected, not discarded.
    pub fn refresh(&mut self) -> Result<(), PaletteStoreError> {
        let mut paths = self.registered_paths.clone();
        if let Some(root) = &self.root {
            match fs::read_dir(root.join("palettes")) {
                Ok(directory) => {
                    for entry in directory {
                        let path = entry.map_err(PaletteStoreError::List)?.path();
                        if path.is_file()
                            && path
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
                        {
                            paths.push(absolute(&path)?);
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(error) => return Err(PaletteStoreError::List(error)),
            }
        }
        paths.sort();
        paths.dedup();
        let mut entries: Vec<_> = paths
            .into_iter()
            .filter(|path| path.is_file())
            .map(|path| SavedPalette {
                name: palette_name(&path),
                path,
            })
            .collect();
        sort_entries(&mut entries);
        self.entries = entries;
        Ok(())
    }
    pub fn folder(&self) -> Result<PathBuf, PaletteStoreError> {
        let path = self
            .root
            .as_ref()
            .ok_or(PaletteStoreError::NoStorage)?
            .join("palettes");
        fs::create_dir_all(&path).map_err(PaletteStoreError::Folder)?;
        Ok(path)
    }

    fn accept(&mut self, candidate: Self) -> Result<(), PaletteStoreError> {
        if let Some((temporary, path)) = candidate.stage_state()? {
            install(temporary, &path)?;
        }
        *self = candidate;
        Ok(())
    }
    fn stage_state(&self) -> Result<Option<(tempfile::NamedTempFile, PathBuf)>, PaletteStoreError> {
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
    fn restore(&mut self, text: &str) -> Result<(), PaletteStoreError> {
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
    fn check_destination(&self, path: &Path) -> Result<(), PaletteStoreError> {
        if let Some(root) = &self.root
            && identity(path)? == identity(&root.join(STATE_FILE))?
        {
            return Err(PaletteStoreError::SettingsDestination);
        }
        Ok(())
    }
}

fn palette_name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn sort_entries(entries: &mut [SavedPalette]) {
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.path.cmp(&b.path))
    });
    // Distinguish same-named files while retaining stable paths as identities.
    for index in 0..entries.len() {
        if entries
            .iter()
            .filter(|entry| {
                palette_name(&entry.path).eq_ignore_ascii_case(&palette_name(&entries[index].path))
            })
            .count()
            > 1
        {
            entries[index].name = format!(
                "{} ({})",
                palette_name(&entries[index].path),
                entries[index].path.display()
            );
        }
    }
}
