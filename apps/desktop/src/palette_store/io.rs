use super::PaletteStoreError;
use hoshi_controller::palette::{Palette, PaletteError};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_TEXT_BYTES: u64 = 1024 * 1024;

pub(super) fn absolute(path: &Path) -> Result<PathBuf, PaletteStoreError> {
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    if let Some(parent) = full.parent()
        && let Ok(parent) = fs::canonicalize(parent)
        && let Some(name) = full.file_name()
    {
        return Ok(parent.join(name));
    }
    let mut normalized = PathBuf::new();
    for component in full.components() {
        match component {
            std::path::Component::CurDir => (),
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    Ok(normalized)
}
pub(super) fn identity(path: &Path) -> Result<PathBuf, PaletteStoreError> {
    match fs::canonicalize(path) {
        Ok(path) => Ok(path),
        Err(_) => absolute(path),
    }
}
pub(super) fn parse_palette(text: &str) -> Result<Palette, PaletteStoreError> {
    Palette::parse_paint_net(text).map_err(|error| match error {
        PaletteError::InvalidColor { line } => PaletteStoreError::InvalidColor { line },
        PaletteError::InvalidIndex { .. } => PaletteStoreError::InvalidSlot,
    })
}
pub(super) fn load_palette(path: &Path) -> Result<Palette, PaletteStoreError> {
    parse_palette(&read_text(path)?)
}
pub(super) fn read_bytes(path: &Path) -> Result<Vec<u8>, PaletteStoreError> {
    let read = |source| PaletteStoreError::Read {
        path: path.to_path_buf(),
        source,
    };
    let file = fs::File::open(path).map_err(read)?;
    let mut bytes = Vec::new();
    file.take(MAX_TEXT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(read)?;
    if bytes.len() as u64 > MAX_TEXT_BYTES {
        return Err(PaletteStoreError::TooLarge);
    }
    Ok(bytes)
}
pub(super) fn read_text(path: &Path) -> Result<String, PaletteStoreError> {
    String::from_utf8(read_bytes(path)?).map_err(|_| PaletteStoreError::NotUtf8)
}
pub(super) fn stage_file(
    path: &Path,
    bytes: &[u8],
) -> Result<tempfile::NamedTempFile, PaletteStoreError> {
    let write = |source| PaletteStoreError::Write {
        path: path.to_path_buf(),
        source,
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let permissions = match fs::metadata(path) {
        Ok(metadata) => {
            if metadata.is_dir() {
                return Err(PaletteStoreError::IsFolder);
            }
            if metadata.permissions().readonly() {
                return Err(PaletteStoreError::ReadOnly);
            }
            Some(metadata.permissions())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(write(error)),
    };
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(write)?;
    temporary.write_all(bytes).map_err(write)?;
    if let Some(permissions) = permissions {
        temporary
            .as_file()
            .set_permissions(permissions)
            .map_err(write)?;
    }
    temporary.as_file().sync_all().map_err(write)?;
    Ok(temporary)
}
pub(super) fn install(
    temporary: tempfile::NamedTempFile,
    path: &Path,
) -> Result<(), PaletteStoreError> {
    temporary
        .persist(path)
        .map_err(|e| PaletteStoreError::Write {
            path: path.to_path_buf(),
            source: e.error,
        })?;
    Ok(())
}
pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), PaletteStoreError> {
    install(stage_file(path, bytes)?, path)
}
