use crate::support::{layered, run_isolated};
use hoshi_core::{
    Color, Document, HistoryLabel, ImageTransform, MemoryReservation, PixelStore, ProjectError,
    TILE_SIZE, memory_budget, memory_usage,
};
use hoshi_desktop::{
    AppWindow, FileAction, SharedController, create_app_with_dialogs,
    documents::FileDialogs,
    files::{self, FileError, FileFormat},
    refresh_workspace,
    workspace::{Workspace, WorkspaceError},
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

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
            workspace
                .transform_image(ImageTransform::FlipHorizontal)
                .unwrap();
            let first = workspace.document().snapshot();
            workspace
                .transform_image(ImageTransform::FlipVertical)
                .unwrap();
            let second = workspace.document().snapshot();
            assert!(workspace.undo().unwrap());
            assert!(workspace.undo().unwrap());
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
            assert_eq!(workspace.document().redo_len(), 2);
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
            assert!(workspace.redo().unwrap());
            assert_eq!(workspace.document().snapshot(), first);
            assert!(workspace.redo().unwrap());
            assert_eq!(workspace.document().snapshot(), second);
        },
    );
}

#[test]
fn failed_export_needs_no_rollback_even_with_tight_memory() {
    run_isolated(
        "save_failures::failed_export_needs_no_rollback_even_with_tight_memory",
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
            // Even the layer names would exceed the space available for rollback.
            let reservation =
                MemoryReservation::new(memory_budget() - memory_usage() - 512).unwrap();
            assert!(matches!(
                workspace.save_to(&path, 95, true),
                Err(WorkspaceError::File(FileError::MemoryLimit))
            ));
            assert_eq!(workspace.document().layers().len(), 9);
            assert_eq!(workspace.document().undo_len(), undo_len);
            assert!(workspace.active_tab().unwrap().dirty());
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(entries(dir.path()), [OsString::from("existing.png")]);
            drop(reservation);
            assert!(workspace.undo().unwrap());
            assert_eq!(workspace.document().layers().len(), 8);
            assert_eq!(workspace.document().undo_len(), undo_len - 1);
        },
    );
}

#[test]
fn staging_over_budget_leaves_document_and_destination_untouched() {
    run_isolated(
        "save_failures::staging_over_budget_leaves_document_and_destination_untouched",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("existing.png");
            fs::write(&path, b"original").unwrap();
            let mut workspace = Workspace::default();
            workspace.replace_document(layered());
            let before = workspace.document().snapshot();
            let history = workspace.history_steps();
            let reservation = MemoryReservation::new(memory_budget() - memory_usage()).unwrap();
            assert!(matches!(
                workspace.save_to(&path, 95, true),
                Err(WorkspaceError::Controller(
                    hoshi_controller::ControllerError::Core(hoshi_core::Error::MemoryLimit)
                ))
            ));
            drop(reservation);
            assert_eq!(workspace.document().snapshot(), before);
            assert_eq!(workspace.history_steps(), history);
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(entries(dir.path()), [OsString::from("existing.png")]);
        },
    );
}

#[test]
fn successful_flat_exports_checkpoint_once_and_flat_resaves_keep_history() {
    let dir = tempfile::tempdir().unwrap();
    for (extension, matte) in [
        ("png", None),
        ("jpg", Some(Color::rgba(255, 255, 255, 255))),
    ] {
        let path = dir.path().join(format!("export.{extension}"));
        let mut workspace = Workspace::default();
        workspace.replace_document(layered());
        let expected = workspace.document().flattened_pixels(matte).unwrap();
        let undo_len = workspace.document().undo_len();
        workspace.save_to(&path, 95, true).unwrap();
        assert_eq!(workspace.document().layers().len(), 1);
        assert_eq!(workspace.document().layers()[0].pixels(), &expected);
        assert_eq!(workspace.document().undo_len(), undo_len + 1);
        let history = workspace.history_steps();
        assert_eq!(history.last().unwrap().label, HistoryLabel::FlattenForSave);
        assert!(!workspace.active_tab().unwrap().dirty());
        let saved = files::load(&path, "Background").unwrap();
        if extension == "png" {
            assert_eq!(saved.layers()[0].pixels(), &expected);
        } else {
            assert!(!saved.has_transparency());
        }
        workspace.save_to(&path, 95, false).unwrap();
        assert_eq!(workspace.history_steps(), history);
        assert!(!workspace.active_tab().unwrap().dirty());
    }
}

#[test]
fn failed_checkpoint_after_write_updates_path_but_leaves_tab_dirty() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("layers.hoshi");
    files::save_atomic(&project, &layered(), FileFormat::Project, 95).unwrap();
    let mut document = files::load(&project, "Background").unwrap();
    document
        .set_history_directory(dir.path().join("missing"))
        .unwrap();
    let mut workspace = Workspace::default();
    workspace.replace_document(document);
    workspace.save_to(&project, 95, false).unwrap();
    assert!(!workspace.active_tab().unwrap().dirty());
    let before = workspace.document().snapshot();
    let expected = workspace.document().flattened_pixels(None).unwrap();
    let path = dir.path().join("export.png");
    workspace.save_to(&path, 95, true).unwrap();
    assert_eq!(
        files::load(&path, "Background").unwrap().layers()[0].pixels(),
        &expected
    );
    assert_eq!(workspace.document().snapshot(), before);
    let tab = workspace.active_tab().unwrap();
    assert!(tab.dirty());
    assert_eq!(tab.path, Some(path.canonicalize().unwrap()));
    assert_eq!(
        tab.name,
        hoshi_desktop::workspace::TabName::File("export.png".into())
    );
    assert_eq!(workspace.recent().front(), tab.path.as_ref());
}

struct PngDialog(PathBuf);

impl FileDialogs for PngDialog {
    fn open(&self, _: &slint::Window) -> Option<Vec<PathBuf>> {
        None
    }

    fn save(&self, _: &slint::Window, _: &Path) -> Option<PathBuf> {
        Some(self.0.clone())
    }
}

fn large_layered_document() -> Document {
    // Touch every tile so each flattened copy needs 4 MiB.
    let mut pixels = PixelStore::new(1024, 1024, Color::TRANSPARENT);
    for y in (0..1024).step_by(TILE_SIZE as usize) {
        for x in (0..1024).step_by(TILE_SIZE as usize) {
            pixels.set(x, y, Color::rgba(10, 20, 30, 255)).unwrap();
        }
    }
    let mut document = Document::from_pixels(1024, 1024, 96., pixels).unwrap();
    document.add_layer("Second").unwrap();
    document
}

fn reserve_all_but_one_composite_and_png_scratch() -> MemoryReservation {
    MemoryReservation::new(memory_budget() - memory_usage() - 6 * 1024 * 1024).unwrap()
}

#[test]
fn flat_export_reuses_staged_tiles_with_room_for_one_composite() {
    run_isolated(
        "save_failures::flat_export_reuses_staged_tiles_with_room_for_one_composite",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("export.png");
            let mut workspace = Workspace::default();
            workspace.replace_document(large_layered_document());
            let reservation = reserve_all_but_one_composite_and_png_scratch();
            workspace.save_to(&path, 95, true).unwrap();
            drop(reservation);
            let saved = files::load(&path, "Background").unwrap();
            assert_eq!(workspace.document().layers().len(), 1);
            assert_eq!(
                workspace.document().layers()[0].pixels(),
                saved.layers()[0].pixels()
            );
            assert!(!workspace.active_tab().unwrap().dirty());
        },
    );
}

fn layered_app(path: &Path, document: Document) -> (AppWindow, SharedController) {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, state) = create_app_with_dialogs(Rc::new(PngDialog(path.into()))).unwrap();
    state.borrow_mut().replace_document(document);
    refresh_workspace(&ui, &state);
    (ui, state)
}

fn failing_checkpoint_app(path: &Path) -> (AppWindow, SharedController) {
    // Reload without history so the first checkpoint needs the missing directory.
    let bytes = large_layered_document().encode_project().unwrap();
    let mut document = Document::decode_project(&bytes).unwrap();
    document
        .set_history_directory(path.with_extension("missing"))
        .unwrap();
    layered_app(path, document)
}

fn prompt_for_flat_save(ui: &AppWindow, action: FileAction) {
    ui.invoke_file_action(action);
    assert!(ui.get_file_prompt_visible());
    ui.invoke_file_prompt_response(0);
    assert!(ui.get_save_config_visible());
}

fn fail_flatten_after_write(ui: &AppWindow, path: &Path) {
    let reservation = reserve_all_but_one_composite_and_png_scratch();
    ui.invoke_confirm_save_configuration(true);
    drop(reservation);
    assert!(path.is_file(), "{}", ui.get_file_error());
    assert!(
        ui.get_file_error()
            .contains(path.to_string_lossy().as_ref())
    );
    assert!(!ui.get_file_prompt_visible());
}

#[test]
fn close_keeps_layers_when_flatten_fails_after_write() {
    run_isolated(
        "save_failures::close_keeps_layers_when_flatten_fails_after_write",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("close.png");
            let (ui, state) = failing_checkpoint_app(&path);
            let before = state.borrow().document().snapshot();
            prompt_for_flat_save(&ui, FileAction::Close);
            fail_flatten_after_write(&ui, &path);
            let workspace = state.borrow();
            assert!(workspace.active_tab().unwrap().dirty());
            assert_eq!(workspace.document().snapshot(), before);
        },
    );
}

#[test]
fn exit_stops_before_second_tab_when_flatten_fails_after_write() {
    run_isolated(
        "save_failures::exit_stops_before_second_tab_when_flatten_fails_after_write",
        || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("exit.png");
            let (ui, state) = failing_checkpoint_app(&path);
            let first = state.borrow().active_id();
            state
                .borrow_mut()
                .new_image(8, 8, 96., Color::TRANSPARENT)
                .unwrap();
            state.borrow_mut().rename_layer("Unsaved").unwrap();
            let second = state.borrow().document().snapshot();
            refresh_workspace(&ui, &state);
            prompt_for_flat_save(&ui, FileAction::Exit);
            fail_flatten_after_write(&ui, &path);
            let workspace = state.borrow();
            assert_eq!(workspace.active_id(), first);
            assert_eq!(workspace.tabs().len(), 2);
            assert!(workspace.tabs().iter().all(|tab| tab.dirty()));
            let tab = &workspace.tabs()[1];
            assert!(tab.path.is_none());
            assert_eq!(tab.controller.document().snapshot(), second);
        },
    );
}

#[test]
fn close_removes_tab_after_successful_flat_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("close.png");
    let (ui, state) = layered_app(&path, large_layered_document());
    prompt_for_flat_save(&ui, FileAction::Close);
    ui.invoke_confirm_save_configuration(true);
    assert!(path.is_file());
    assert!(ui.get_file_error().is_empty());
    assert!(state.borrow().tabs().is_empty());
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
