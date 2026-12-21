use hoshi_core::{
    Color, Document, DocumentSnapshot, Error, MAX_LAYERS, ProjectError, Shape, ShapeKind,
    ShapeStyle,
};

#[derive(Debug, PartialEq)]
struct DocumentState {
    snapshot: DocumentSnapshot,
    active_shape: Option<Shape>,
    history_position: usize,
    history_len: usize,
    undo_len: usize,
    redo_len: usize,
}

impl DocumentState {
    fn capture(document: &Document) -> Self {
        Self {
            snapshot: document.snapshot(),
            active_shape: document.active_shape(),
            history_position: document.history_position(),
            history_len: document.history_len(),
            undo_len: document.undo_len(),
            redo_len: document.redo_len(),
        }
    }
}

fn rectangle(width: u32, height: u32) -> Shape {
    Shape {
        kind: ShapeKind::Rectangle,
        x: 1,
        y: 1,
        width,
        height,
        corner_radius: 0.0,
        rotation_degrees: 0,
        flip_horizontal: false,
        flip_vertical: false,
        rendering: Default::default(),
        style: ShapeStyle::Fill(Color::rgba(240, 40, 80, 255)),
    }
}

fn assert_unchanged<T: std::fmt::Debug + PartialEq>(
    document: &Document,
    before: DocumentState,
    result: Result<T, Error>,
    expected: Error,
) {
    assert_eq!(result, Err(expected));
    assert_eq!(DocumentState::capture(document), before);
}

#[test]
fn invalid_layer_names_leave_the_document_and_history_unchanged() {
    let mut document = Document::new(8, 8).unwrap();
    document.add_layer("Top").unwrap();
    let before = DocumentState::capture(&document);
    let layer_count = document.layers().len();

    for name in [
        String::new(),
        " \t\n\u{3000}".to_owned(),
        "x".repeat(1025),
        format!("{}星", "x".repeat(1022)),
    ] {
        assert_eq!(document.add_layer(&name), Err(Error::InvalidLayerName));
        assert_eq!(DocumentState::capture(&document), before);
        assert_eq!(document.layers().len(), layer_count);

        assert_eq!(
            document.duplicate_layer(0, &name),
            Err(Error::InvalidLayerName)
        );
        assert_eq!(DocumentState::capture(&document), before);
        assert_eq!(document.layers().len(), layer_count);

        assert_eq!(
            document.rename_layer(0, &name),
            Err(Error::InvalidLayerName)
        );
        assert_eq!(DocumentState::capture(&document), before);
        assert_eq!(document.layers().len(), layer_count);
    }
}

#[test]
fn layer_names_at_the_byte_limit_round_trip() {
    let mut document = Document::new(8, 8).unwrap();
    let name = "é".repeat(512);
    document.rename_layer(0, &name).unwrap();
    let layer = document.add_layer(&name).unwrap();
    document.duplicate_layer(layer, &name).unwrap();

    let reopened = Document::decode_project(&document.encode_project().unwrap()).unwrap();
    assert_eq!(reopened.snapshot(), document.snapshot());
    assert!(reopened.layers().iter().all(|layer| layer.name() == name));
}

#[test]
fn invalid_layer_operations_are_atomic() {
    let mut document = Document::new(8, 8).unwrap();
    let invalid = document.layers().len();

    let before = DocumentState::capture(&document);
    let result = document.select_layer(invalid);
    assert_unchanged(&document, before, result, Error::InvalidLayer);

    let before = DocumentState::capture(&document);
    let result = document.delete_layer(invalid);
    assert_unchanged(&document, before, result, Error::InvalidLayer);

    let before = DocumentState::capture(&document);
    let result = document.rename_layer(invalid, "unreachable");
    assert_unchanged(&document, before, result, Error::InvalidLayer);

    let before = DocumentState::capture(&document);
    let result = document.set_layer_properties(invalid, false, 0);
    assert_unchanged(&document, before, result, Error::InvalidLayer);

    let before = DocumentState::capture(&document);
    let result = document.move_layer(0, invalid);
    assert_unchanged(&document, before, result, Error::InvalidLayer);
}

#[test]
fn active_preview_rejects_layer_and_history_operations_atomically() {
    let mut document = Document::new(8, 8).unwrap();
    document.begin_shape(rectangle(4, 4)).unwrap();

    let before = DocumentState::capture(&document);
    let result = document.add_layer("blocked");
    assert_unchanged(&document, before, result, Error::ActiveShape);

    let before = DocumentState::capture(&document);
    let result = document.rename_layer(0, "blocked");
    assert_unchanged(&document, before, result, Error::ActiveShape);

    let before = DocumentState::capture(&document);
    let result = document.go_to_history_step(0);
    assert_unchanged(&document, before, result, Error::ActiveShape);

    let before = DocumentState::capture(&document);
    let result = document.redo();
    assert_unchanged(&document, before, result, Error::ActiveShape);
}

#[test]
fn shape_and_history_validation_fail_without_side_effects() {
    let mut document = Document::new(8, 8).unwrap();

    let before = DocumentState::capture(&document);
    let result = document.adjust_shape(rectangle(2, 2));
    assert_unchanged(&document, before, result, Error::NoActiveShape);

    let before = DocumentState::capture(&document);
    let result = document.begin_shape(rectangle(0, 2));
    assert_unchanged(&document, before, result, Error::InvalidShape);

    let before = DocumentState::capture(&document);
    let result = document.go_to_history_step(1);
    assert_unchanged(&document, before, result, Error::InvalidHistoryStep);

    let before = DocumentState::capture(&document);
    let result = document.delete_layer(0);
    assert_unchanged(&document, before, result, Error::LastLayer);
}

#[test]
fn invalid_layer_at_forty_layers_preserves_document_and_history() {
    let mut document = Document::new(1, 1).unwrap();
    for index in 1..39 {
        document.add_layer(format!("Layer {index}")).unwrap();
    }
    assert_eq!(document.add_layer("fortieth"), Ok(39));
    let before = DocumentState::capture(&document);
    let result = document.rename_layer(40, "invalid");
    assert_unchanged(&document, before, result, Error::InvalidLayer);
}

#[test]
fn project_reader_rejects_layer_counts_above_the_sanity_bound() {
    let document = Document::new(1, 1).unwrap();
    let mut bytes = document.encode_project().unwrap();
    let layer_count = u32::try_from(MAX_LAYERS + 1).unwrap();
    // The count follows the magic, version, dimensions, resolution, and selected index.
    bytes[28..32].copy_from_slice(&layer_count.to_le_bytes());
    let checksum_start = bytes.len() - 4;
    let checksum = crc32fast::hash(&bytes[..checksum_start]);
    bytes[checksum_start..].copy_from_slice(&checksum.to_le_bytes());
    assert!(matches!(
        Document::decode_project(&bytes),
        Err(ProjectError::InvalidDocument)
    ));
}

#[test]
fn history_archive_failure_rolls_back_the_edit() {
    let mut document = Document::new(2, 2).unwrap();
    let missing =
        std::env::temp_dir().join(format!("hoshi-missing-history-{}", std::process::id()));
    document.set_history_directory(&missing).unwrap();
    let before = DocumentState::capture(&document);
    let result = document.rename_layer(0, "must roll back");
    assert_unchanged(&document, before, result, Error::HistoryIo);
}

#[test]
fn history_directory_cannot_change_after_an_edit() {
    let mut document = Document::new(2, 2).unwrap();
    document.rename_layer(0, "Edited").unwrap();
    let before = DocumentState::capture(&document);
    let result = document.set_history_directory(std::env::temp_dir());
    assert_unchanged(&document, before, result, Error::InvalidHistoryStep);
}

#[test]
fn public_error_messages_and_history_metadata_are_observable() {
    // Core Display is developer text; user copy lives in adapter catalogs.
    assert_eq!(Error::HistoryIo.to_string(), "history store I/O failed");
    assert_eq!(
        Error::HistoryCorrupt.to_string(),
        "history record is corrupt or missing"
    );
    assert_eq!(Error::MemoryLimit.to_string(), "memory budget exceeded");
    assert_eq!(Error::InvalidLayer.to_string(), "InvalidLayer");

    let mut document = Document::new(2, 2).unwrap();
    assert_eq!(document.history_structure_generation(), 0);
    assert!(!document.history_cleanup_pending());
    assert_eq!(document.history_storage_bytes(), 0);
    assert_eq!(
        document.composite_pixel(u32::MAX, u32::MAX, false),
        Color::TRANSPARENT
    );

    document.rename_layer(0, "First").unwrap();
    document.rename_layer(0, "Second").unwrap();
    document.undo().unwrap();
    let generation = document.history_structure_generation();
    document.rename_layer(0, "Branched").unwrap();
    assert_eq!(document.history_structure_generation(), generation + 1);
    assert!(!document.history_cleanup_pending());
    assert!(document.history_storage_bytes() > 0);
}

#[test]
fn beginning_a_new_shape_commits_the_existing_preview_once() {
    let mut document = Document::new(8, 8).unwrap();
    document.begin_shape(rectangle(2, 2)).unwrap();
    let replacement = Shape {
        x: 4,
        y: 4,
        ..rectangle(2, 2)
    };
    document.begin_shape(replacement).unwrap();
    assert_eq!(document.active_shape(), Some(replacement));
    assert_eq!(document.undo_len(), 1);
}

#[test]
fn transparency_fast_paths_cover_empty_and_opaque_active_documents() {
    let mut document = Document::new(8, 8).unwrap();
    assert!(document.has_transparency_fast());

    let mut opaque = rectangle(8, 8);
    opaque.x = 0;
    opaque.y = 0;
    opaque.style = ShapeStyle::Outline {
        color: Color::rgba(20, 40, 60, 255),
        width: 4.0,
    };
    document.begin_shape(opaque).unwrap();
    assert!(!document.has_transparency_fast());
}
