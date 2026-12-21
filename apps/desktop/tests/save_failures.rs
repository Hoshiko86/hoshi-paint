use crate::support::{layered, run_isolated};
use hoshi_core::{
    Color, Document, MemoryReservation, PixelStore, ProjectError, memory_budget, memory_usage,
};
use hoshi_desktop::{
    files::{self, FileError, FileFormat},
    workspace::{Workspace, WorkspaceError},
};
use std::{ffi::OsString, fs, path::Path};

fn entries(dir: &Path) -> Vec<OsString> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    names
}

#[test]
fn png_save_failing_after_the_temp_file_keeps_destination_tab_and_history() {
    run_isolated(
        "save_failures::png_save_failing_after_the_temp_file_keeps_destination_tab_and_history",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("existing.png");
            fs::write(&path, b"original").unwrap();
            let mut workspace = Workspace::default();
            workspace.rename_layer("One").unwrap();
            workspace.rename_layer("Two").unwrap();
            workspace.undo().unwrap();
            let reservation = MemoryReservation::new(memory_budget() - memory_usage()).unwrap();
            assert!(matches!(
                workspace.save_to(&path, 95, false),
                Err(WorkspaceError::File(FileError::MemoryLimit))
            ));
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(entries(dir.path()), [OsString::from("existing.png")]);
            assert!(workspace.active_tab().unwrap().dirty());
            assert_eq!(workspace.document().undo_len(), 1);
            assert_eq!(workspace.document().redo_len(), 1);
            assert_eq!(workspace.document().layers()[0].name(), "One");
            drop(reservation);
            workspace.save_to(&path, 95, false).unwrap();
            assert!(!workspace.active_tab().unwrap().dirty());
            assert_eq!(
                files::load(&path, "Background").unwrap().layers()[0].pixels(),
                workspace.document().layers()[0].pixels()
            );
        },
    );
}

#[test]
fn flatten_save_failing_after_the_temp_file_restores_layers_and_history() {
    run_isolated(
        "save_failures::flatten_save_failing_after_the_temp_file_restores_layers_and_history",
        || {
            let dir = tempfile::tempdir().unwrap();
            let project = dir.path().join("layers.hoshi");
            files::save_atomic(&project, &layered(), FileFormat::Project, 95).unwrap();
            let mut workspace = Workspace::default();
            workspace.open_path(&project).unwrap();
            workspace.rename_layer("Unsaved").unwrap();
            let composite = workspace.document().composite(false);
            let undo_len = workspace.document().undo_len();
            assert_eq!(workspace.document().layers().len(), 3);
            let path = dir.path().join("existing.png");
            fs::write(&path, b"original").unwrap();
            let reservation =
                MemoryReservation::new(memory_budget() - memory_usage() - 512 * 1024).unwrap();
            let result = workspace.save_to(&path, 95, true);
            assert!(
                matches!(result, Err(WorkspaceError::File(FileError::MemoryLimit))),
                "expected post-temp PNG memory failure, got {result:?}"
            );
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(
                entries(dir.path()),
                [
                    OsString::from("existing.png"),
                    OsString::from("layers.hoshi")
                ]
            );
            assert_eq!(workspace.document().composite(false), composite);
            assert_eq!(workspace.document().undo_len(), undo_len);
            assert_eq!(workspace.document().redo_len(), 1);
            assert!(workspace.active_tab().unwrap().dirty());
            drop(reservation);
            let layers = workspace.document().layers();
            assert_eq!(layers.len(), 3);
            assert_eq!(
                layers
                    .iter()
                    .map(|layer| (layer.visible(), layer.opacity()))
                    .collect::<Vec<_>>(),
                [(true, 255), (true, 128), (false, 255)]
            );
        },
    );
}

#[test]
fn failed_flatten_rollback_preserves_save_error_and_allows_later_undo() {
    run_isolated(
        "save_failures::failed_flatten_rollback_preserves_save_error_and_allows_later_undo",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("existing.png");
            fs::write(&path, b"original").unwrap();
            let mut workspace = Workspace::default();
            workspace.new_image(8, 8, 96., Color::TRANSPARENT).unwrap();
            workspace.rename_layer("Unsaved").unwrap();
            for _ in 0..8 {
                workspace.add_layer(&"x".repeat(100)).unwrap();
            }
            let undo_len = workspace.document().undo_len();
            // The flattened history record fits, but the original layer names alone
            // exceed the space available to restore the previous record.
            let reservation =
                MemoryReservation::new(memory_budget() - memory_usage() - 512).unwrap();
            assert!(matches!(
                workspace.save_to(&path, 95, true),
                Err(WorkspaceError::File(FileError::MemoryLimit))
            ));
            assert_eq!(workspace.document().layers().len(), 1);
            assert_eq!(workspace.document().undo_len(), undo_len + 1);
            assert!(workspace.active_tab().unwrap().dirty());
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(entries(dir.path()), [OsString::from("existing.png")]);
            drop(reservation);
            workspace.undo().unwrap();
            assert_eq!(workspace.document().layers().len(), 9);
            assert_eq!(workspace.document().undo_len(), undo_len);
        },
    );
}

#[test]
fn read_only_destination_is_reported_and_left_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let document = Document::new_with_background(8, 8, 96., Color::rgba(32, 61, 97, 255)).unwrap();
    let mut expected = Vec::new();
    for (extension, format) in [
        ("hoshi", FileFormat::Project),
        ("png", FileFormat::Png),
        ("jpg", FileFormat::Jpeg),
        ("bmp", FileFormat::Bmp),
        ("tga", FileFormat::Tga),
        ("tiff", FileFormat::Tiff),
        ("webp", FileFormat::WebP),
    ] {
        let path = dir.path().join(format!("existing.{extension}"));
        fs::write(&path, b"original").unwrap();
        let original = fs::metadata(&path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&path, readonly).unwrap();
        let result = files::save_atomic(&path, &document, format, 95);
        fs::set_permissions(&path, original).unwrap();
        assert!(matches!(result, Err(FileError::ReadOnlyDestination)));
        assert_eq!(fs::read(&path).unwrap(), b"original");
        expected.push(path.file_name().unwrap().to_os_string());
        expected.sort();
        assert_eq!(entries(dir.path()), expected);
    }
    let path = dir.path().join("existing.png");
    let mut workspace = Workspace::default();
    workspace.rename_layer("One").unwrap();
    workspace.rename_layer("Two").unwrap();
    workspace.undo().unwrap();
    let history = (
        workspace.document().undo_len(),
        workspace.document().redo_len(),
    );
    let original = fs::metadata(&path).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    let result = workspace.save_to(&path, 95, false);
    fs::set_permissions(&path, original).unwrap();
    assert!(matches!(
        result,
        Err(WorkspaceError::File(FileError::ReadOnlyDestination))
    ));
    assert!(workspace.active_tab().unwrap().dirty());
    assert_eq!(
        (
            workspace.document().undo_len(),
            workspace.document().redo_len()
        ),
        history
    );
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert_eq!(entries(dir.path()), expected);
}

// Windows ignores the read-only attribute on folders, so this case is Unix-only.
#[cfg(unix)]
#[test]
fn read_only_folder_fails_before_replacing_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("readonly");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("a.png");
    fs::write(&path, b"original").unwrap();
    let document = Document::new(8, 8).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let probe = folder.join("probe");
    if fs::File::create(&probe).is_ok() {
        fs::remove_file(probe).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!(
            "skipped read-only folder assertion: probe succeeded (root or permission bypass)"
        );
        return;
    }
    let result = files::save_atomic(&path, &document, FileFormat::Png, 95);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(result, Err(FileError::Io(error)) if error.kind() == std::io::ErrorKind::PermissionDenied)
    );
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert_eq!(entries(&folder), [OsString::from("a.png")]);
}

#[test]
fn project_read_over_the_memory_budget_fails_cleanly() {
    run_isolated(
        "save_failures::project_read_over_the_memory_budget_fails_cleanly",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("image.hoshi");
            let pixels = (0..512 * 512)
                .map(|i| Color::rgba((i % 251) as u8, ((i / 512) % 253) as u8, 83, 255))
                .collect();
            let document = Document::from_pixels(
                512,
                512,
                96.,
                PixelStore::from_vec(512, 512, pixels).unwrap(),
            )
            .unwrap();
            files::save_atomic(&path, &document, FileFormat::Project, 95).unwrap();
            let usage = memory_usage();
            let reservation = MemoryReservation::new(memory_budget() - usage).unwrap();
            assert!(matches!(
                files::load(&path, "Background"),
                Err(FileError::InvalidProject(ProjectError::MemoryLimit))
            ));
            drop(reservation);
            assert_eq!(memory_usage(), usage);
            assert_eq!(
                files::load(&path, "Background").unwrap().snapshot(),
                document.snapshot()
            );
        },
    );
}

#[test]
fn oversized_exports_fail_before_flattening_or_creating_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.webp");
    let mut workspace = Workspace::default();
    workspace
        .new_image(1, 16_384, 96., Color::TRANSPARENT)
        .unwrap();
    workspace.add_layer("Second").unwrap();
    assert!(matches!(
        workspace.save_to(&path, 95, true),
        Err(WorkspaceError::File(FileError::WebPDimensionsTooLarge))
    ));
    assert_eq!(workspace.document().layers().len(), 2);
    let wide = Document::new(65_536, 1).unwrap();
    assert!(matches!(
        files::save_atomic(&path, &wide, FileFormat::WebP, 95),
        Err(FileError::WebPDimensionsTooLarge)
    ));
    assert!(matches!(
        files::save_atomic(&path.with_extension("tga"), &wide, FileFormat::Tga, 95),
        Err(FileError::TgaDimensionsTooLarge)
    ));
    let large = Document::new(32_768, 32_768).unwrap();
    assert!(matches!(
        files::save_atomic(&path.with_extension("bmp"), &large, FileFormat::Bmp, 95),
        Err(FileError::BmpDimensionsTooLarge)
    ));
    assert!(matches!(
        files::save_atomic(&path.with_extension("tif"), &large, FileFormat::Tiff, 95),
        Err(FileError::TiffDimensionsTooLarge)
    ));
    assert!(entries(dir.path()).is_empty());
}
