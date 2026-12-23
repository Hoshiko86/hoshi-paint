use crate::{files::FileFormat, localization::Localizer};
use std::path::{Path, PathBuf};

pub trait FileDialogs {
    fn open(&self, owner: &slint::Window) -> Option<Vec<PathBuf>>;
    fn save(&self, owner: &slint::Window, suggested: &Path) -> Option<PathBuf>;
}
pub(super) struct NativeDialogs {
    pub(super) text: Localizer,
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

pub(super) fn save_filters(preferred: FileFormat) -> [SaveFilter; 7] {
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

pub(super) fn with_default_extension(mut path: PathBuf, extensions: &[&str]) -> PathBuf {
    if path.extension().is_none()
        && let Some(extension) = extensions.first()
    {
        path.set_extension(extension);
    }
    path
}
