//! Streaming desktop codecs and atomic replacement; no encoded-file byte ceiling.
mod decode;
mod icc;
mod save;

pub use decode::load;
pub(crate) use decode::load_cancellable;
use hoshi_core::{Document, MemoryReservation};
pub use save::save_atomic;
use std::path::{Path, PathBuf};

const MIB: u64 = 1024 * 1024;
/// File-operation failures. `Display` is developer text for logs; user copy
/// comes from the locale catalogs (`crate::error_text`).
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The operating system rejected a read, write, rename or metadata call.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// The `image` crate failed to detect, decode or encode a raster file.
    #[error("image codec: {0}")]
    Image(#[from] image::ImageError),
    /// The PNG decoder rejected the stream.
    #[error("png decode: {0}")]
    PngDecode(#[from] png::DecodingError),
    /// The PNG encoder failed while writing.
    #[error("png encode: {0}")]
    PngEncode(#[from] png::EncodingError),
    /// A buffer reservation would exceed the shared image memory budget.
    #[error("memory budget exceeded")]
    MemoryLimit,
    /// Decoded width or height is outside `1..=MAX_DIMENSION`.
    #[error("image dimensions out of range")]
    InvalidDimensions,
    /// Reading a `.hoshi` project failed.
    #[error("invalid project: {0}")]
    InvalidProject(#[source] hoshi_core::ProjectError),
    /// Writing a `.hoshi` project failed.
    #[error("project write: {0}")]
    Project(#[from] hoshi_core::ProjectError),
    /// Decoded raster pixels were rejected by the core document.
    #[error("invalid image: {0:?}")]
    InvalidImage(#[source] hoshi_core::Error),
    /// Decoded PNG pixels were rejected by the core document.
    #[error("invalid png: {0:?}")]
    InvalidPng(#[source] hoshi_core::Error),
    /// The save target has a `.pdn` extension.
    #[error("pdn save unsupported")]
    PdnUnsupported,
    /// The save target's extension has no encoder.
    #[error("unsupported save extension")]
    UnsupportedFormat,
    /// The path to open or save has no existing parent folder.
    #[error("missing parent folder")]
    MissingParent,
    /// The path to save has no file name.
    #[error("missing file name")]
    MissingFilename,
    /// The path to open is a directory or another non-regular file.
    #[error("not a regular file")]
    NotARegularFile,
    /// The file to open has a `.pdn` extension.
    #[error("pdn open unsupported")]
    PdnImportUnsupported,
    /// The raster decoder reports more than 8 bits per channel.
    #[error("unsupported channel depth")]
    UnsupportedChannelDepth,
    /// A raster file (not PNG) embeds an unsupported ICC profile.
    #[error("embedded icc profile")]
    UnsupportedIccProfile,
    /// A PNG embeds an unsupported ICC profile.
    #[error("embedded png icc profile")]
    UnsupportedPngIccProfile,
    /// A PNG uses 16-bit channels.
    #[error("16-bit png")]
    Unsupported16Bit,
    /// The expanded PNG output is not 8-bit.
    #[error("unsupported png bit depth")]
    UnsupportedPngDepth,
    /// The PNG ended before its last row.
    #[error("png rows truncated")]
    TruncatedPngRows,
    /// A PNG row's length does not match the header width.
    #[error("png row length mismatch")]
    InvalidPngRowDimensions,
    /// The PNG produced no pixel data.
    #[error("png has no pixels")]
    MissingPngPixels,
    /// The PNG color type is not RGB(A) or grayscale(+alpha).
    #[error("unsupported png color type")]
    UnsupportedPngColorType,
    /// Save was requested while a shape is still editable.
    #[error("active shape")]
    ActiveShape,
    /// JPEG cannot store the document's resolution.
    #[error("jpeg density too high")]
    JpegDensityTooHigh,
    /// JPEG cannot store the document's width or height.
    #[error("jpeg dimensions too large")]
    JpegDimensionsTooLarge,
    /// BMP cannot store the document's RGBA8 image at this size.
    #[error("bmp dimensions too large")]
    BmpDimensionsTooLarge,
    /// TGA cannot store the document's RGBA8 image at this size.
    #[error("tga dimensions too large")]
    TgaDimensionsTooLarge,
    /// TIFF cannot store the document's RGBA8 image at this size.
    #[error("tiff dimensions too large")]
    TiffDimensionsTooLarge,
    /// WEBP cannot store the document's RGBA8 image at this size.
    #[error("webp dimensions too large")]
    WebPDimensionsTooLarge,
    /// JPEG save was attempted before flattening transparency.
    #[error("jpeg transparency not flattened")]
    JpegTransparency,
    /// The save path has no parent folder.
    #[error("missing save folder")]
    MissingSaveParent,
    /// The existing destination file is read-only.
    #[error("read-only destination")]
    ReadOnlyDestination,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    Project,
    Png,
    Jpeg,
    /// 32-bit bitmap with alpha.
    Bmp,
    /// True-color Targa with alpha.
    Tga,
    /// Classic TIFF with uncompressed RGBA strips.
    Tiff,
    /// Lossless WebP with alpha.
    WebP,
}
impl FileFormat {
    pub fn for_path(path: &Path) -> Result<Self, FileError> {
        match path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "hoshi" => Ok(Self::Project),
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" | "jpe" | "jfif" => Ok(Self::Jpeg),
            "bmp" | "dib" => Ok(Self::Bmp),
            "tga" => Ok(Self::Tga),
            "tif" | "tiff" => Ok(Self::Tiff),
            "webp" => Ok(Self::WebP),
            "pdn" => Err(FileError::PdnUnsupported),
            _ => Err(FileError::UnsupportedFormat),
        }
    }

    /// Reject unrepresentable RGBA exports before flattening or creating a file.
    pub(crate) fn check_rgba_size(self, width: u32, height: u32) -> Result<(), FileError> {
        let side = width.max(height);
        let bytes = u64::from(width) * u64::from(height) * 4;
        let limit = u64::from(u32::MAX);
        match self {
            // The BMP decoder caps each side at 65535. Include both file and V4 headers.
            Self::Bmp if side > u32::from(u16::MAX) || bytes + 14 + 108 > limit => {
                Err(FileError::BmpDimensionsTooLarge)
            }
            Self::Tga if side > u32::from(u16::MAX) => Err(FileError::TgaDimensionsTooLarge),
            // Classic TIFF has 32-bit offsets. Allow for the header and directory
            // plus an offset and byte count per strip (at least 1 MB except the last).
            Self::Tiff if bytes + 256 + 8 * bytes.div_ceil(1_000_000) > limit => {
                Err(FileError::TiffDimensionsTooLarge)
            }
            Self::WebP if side > 16_383 => Err(FileError::WebPDimensionsTooLarge),
            _ => Ok(()),
        }
    }
}
pub fn absolute_path(path: &Path) -> Result<PathBuf, FileError> {
    if path.exists() {
        return Ok(path.canonicalize()?);
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let parent = absolute
        .parent()
        .ok_or(FileError::MissingParent)?
        .canonicalize()?;
    Ok(parent.join(absolute.file_name().ok_or(FileError::MissingFilename)?))
}
fn reserve(bytes: u64) -> Result<MemoryReservation, FileError> {
    MemoryReservation::new(bytes).map_err(|_| FileError::MemoryLimit)
}
fn dimensions(width: u32, height: u32) -> Result<(), FileError> {
    Document::validate_image_size(width, height).map_err(|_| FileError::InvalidDimensions)
}

#[cfg(test)]
mod tests {
    use super::save::sync_parent;
    use super::*;
    use std::fs;

    #[test]
    fn cancelled_load_stops_before_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.png");
        image::RgbaImage::new(1, 1).save(&path).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(true);
        assert!(matches!(
            load_cancellable(&path, "layer", &cancel),
            Err(FileError::Io(error)) if error.kind() == std::io::ErrorKind::Other
        ));
    }

    #[test]
    fn save_atomic_preserves_destination_with_live_gradient_or_line() {
        use hoshi_controller::{Controller, Tool};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.png");
        fs::write(&path, b"original").unwrap();
        for tool in [Tool::Gradient, Tool::LineCurve] {
            let mut controller = Controller::new(64, 32).unwrap();
            controller.set_tool(tool).unwrap();
            controller.pointer_down(4., 16.).unwrap();
            controller.pointer_move(60., 16.).unwrap();
            controller.pointer_up().unwrap();

            assert!(matches!(
                save_atomic(&path, controller.document(), FileFormat::Png, 95),
                Err(FileError::ActiveShape)
            ));
            assert_eq!(fs::read(&path).unwrap(), b"original");
        }
    }

    #[test]
    fn save_atomic_preserves_destination_with_effect_preview() {
        use hoshi_core::effects::{Effect, adjustments, defaults};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.png");
        fs::write(&path, b"original").unwrap();
        let mut document = Document::new(1, 1).unwrap();
        let invert = &adjustments()[3];
        document
            .begin_effect(invert, defaults(invert.schema()))
            .unwrap();

        assert!(matches!(
            save_atomic(&path, &document, FileFormat::Png, 95),
            Err(FileError::InvalidImage(hoshi_core::Error::ActiveEffect))
        ));
        assert_eq!(fs::read(path).unwrap(), b"original");
    }

    #[test]
    fn sync_parent_accepts_directory_and_empty_parent() {
        let directory = tempfile::tempdir().unwrap();
        sync_parent(directory.path()).unwrap();
        sync_parent(Path::new("")).unwrap();
    }
}
