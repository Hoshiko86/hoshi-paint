use hoshi_controller::{Controller, ControllerError, HistoryLabel, Tool};
use hoshi_core::Error;

fn shape(c: &mut Controller) {
    c.pointer_down(2.0, 3.0).unwrap();
    c.pointer_move(10.0, 12.0).unwrap();
    c.pointer_up().unwrap();
    assert!(c.document().active_shape().is_some());
}

#[test]
fn adding_commits_shape_on_old_layer_and_undo_restores_empty_document() {
    let mut c = Controller::new(16, 16).unwrap();
    shape(&mut c);
    let preview = c.composite();
    assert_eq!(c.add_layer("Ink").unwrap(), 1);
    assert_eq!(c.document().selected_layer(), 1);
    assert_eq!(c.document().layers()[0].pixels(), preview);
    assert!(c.document().layers()[1].pixels().iter().all(|p| p.a == 0));
    assert_eq!(c.document().layers()[1].name(), "Ink");
    assert_eq!(
        c.history_steps()
            .iter()
            .skip(1)
            .map(|s| s.label)
            .collect::<Vec<_>>(),
        [HistoryLabel::Rectangle, HistoryLabel::AddLayer]
    );
    c.undo().unwrap();
    assert_eq!(c.document().layers().len(), 1);
    assert_eq!(c.composite(), preview);
    c.undo().unwrap();
    assert!(c.composite().iter().all(|p| p.a == 0));
    c.redo().unwrap();
    c.redo().unwrap();
    assert_eq!(c.document().selected_layer(), 1);
    assert_eq!(c.composite(), preview);
}

#[test]
fn selecting_finishes_mid_drag_brush_stroke_on_old_layer() {
    let mut c = Controller::new(16, 16).unwrap();
    c.add_layer("Ink").unwrap();
    c.set_tool(Tool::Brush).unwrap();
    c.pointer_down(3.0, 4.0).unwrap();
    c.pointer_move(10.0, 11.0).unwrap();
    assert!(c.is_dragging());
    c.select_layer(0).unwrap();
    assert!(!c.is_dragging());
    assert_eq!(c.document().selected_layer(), 0);
    assert!(c.document().layers()[1].pixels().iter().any(|p| p.a != 0));
    assert!(c.document().layers()[0].pixels().iter().all(|p| p.a == 0));
    assert_eq!(c.document().undo_len(), 2);
    c.undo().unwrap();
    assert!(c.composite().iter().all(|p| p.a == 0));
}

#[test]
fn invalid_commands_preserve_live_shape_and_history() {
    let mut c = Controller::new(16, 16).unwrap();
    shape(&mut c);
    let before = c.document().active_shape();
    let oversized = hoshi_core::PixelStore::new(
        1,
        hoshi_core::MAX_DIMENSION + 1,
        hoshi_core::Color::TRANSPARENT,
    );
    let errors = [
        (
            c.import_layer(&oversized, "Tall"),
            ControllerError::Core(Error::InvalidDimensions),
        ),
        (
            c.import_layer(&oversized, " "),
            ControllerError::InvalidLayerName,
        ),
        (c.delete_layer(), ControllerError::Core(Error::LastLayer)),
        (
            c.select_layer(99),
            ControllerError::Core(Error::InvalidLayer),
        ),
        (
            c.set_layer_visible(99, false),
            ControllerError::Core(Error::InvalidLayer),
        ),
        (
            c.set_layer_properties(99, false, 128),
            ControllerError::Core(Error::InvalidLayer),
        ),
        (
            c.add_layer("  ").map(|_| ()),
            ControllerError::InvalidLayerName,
        ),
        (
            c.add_layer(&"絵".repeat(129)).map(|_| ()),
            ControllerError::InvalidLayerName,
        ),
        (
            c.duplicate_layer("").map(|_| ()),
            ControllerError::InvalidLayerName,
        ),
    ];
    for (actual, expected) in errors {
        assert_eq!(actual, Err(expected));
    }
    assert_eq!(c.document().active_shape(), before);
    assert_eq!(c.document().undo_len(), 0);
    c.cancel();
    for _ in 1..39 {
        c.add_layer("Ink").unwrap();
    }
    shape(&mut c);
    let before = c.document().active_shape();
    let undo = c.document().undo_len();
    assert_eq!(c.add_layer(" "), Err(ControllerError::InvalidLayerName));
    assert_eq!(
        c.duplicate_layer(" "),
        Err(ControllerError::InvalidLayerName)
    );
    assert_eq!(c.document().active_shape(), before);
    assert_eq!(c.document().undo_len(), undo);

    assert_eq!(c.add_layer("fortieth"), Ok(39));
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.document().undo_len(), undo + 2);
    assert_eq!(c.duplicate_layer("Copy"), Ok(40));
    assert_eq!(c.document().layers().len(), 41);
    assert_eq!(c.document().undo_len(), undo + 3);
}

#[test]
fn no_ops_preserve_live_shape_and_history() {
    let mut c = Controller::new(16, 16).unwrap();
    shape(&mut c);
    let before = c.document().active_shape();
    c.move_layer_up().unwrap();
    c.move_layer_down().unwrap();
    c.select_layer(0).unwrap();
    c.set_layer_visible(0, true).unwrap();
    c.set_layer_properties(0, true, 255).unwrap();
    assert_eq!(c.document().active_shape(), before);
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn reordering_visibility_properties_and_deletion_each_undo_and_redo_once() {
    let mut c = Controller::new(16, 16).unwrap();
    c.add_layer("Ink").unwrap();
    c.move_layer_down().unwrap();
    assert_eq!(c.document().selected_layer(), 0);
    assert_eq!(c.document().layers()[0].name(), "Ink");
    assert_eq!(c.document().undo_len(), 2);
    c.undo().unwrap();
    assert_eq!(c.document().selected_layer(), 1);
    c.redo().unwrap();
    assert_eq!(c.document().selected_layer(), 0);
    c.move_layer_up().unwrap();
    assert_eq!(c.document().selected_layer(), 1);
    c.undo().unwrap();
    assert_eq!(c.document().selected_layer(), 0);
    c.redo().unwrap();
    assert_eq!(c.document().selected_layer(), 1);
    c.set_layer_visible(0, false).unwrap();
    assert_eq!(c.document().selected_layer(), 1);
    assert!(!c.document().layers()[0].visible());
    assert_eq!(c.document().undo_len(), 4);
    c.undo().unwrap();
    assert!(c.document().layers()[0].visible());
    c.redo().unwrap();
    assert!(!c.document().layers()[0].visible());
    c.set_layer_properties(1, false, 128).unwrap();
    assert_eq!(c.document().undo_len(), 5);
    assert_eq!(
        c.history_steps().last().unwrap().label,
        HistoryLabel::LayerProperties
    );
    c.undo().unwrap();
    assert!(c.document().layers()[1].visible());
    assert_eq!(c.document().layers()[1].opacity(), 255);
    c.redo().unwrap();
    assert!(!c.document().layers()[1].visible());
    assert_eq!(c.document().layers()[1].opacity(), 128);
    c.delete_layer().unwrap();
    assert_eq!(c.document().layers().len(), 1);
    assert_eq!(c.document().undo_len(), 6);
    c.undo().unwrap();
    assert_eq!(c.document().layers()[1].name(), "Ink");
    c.redo().unwrap();
    assert_eq!(c.document().layers().len(), 1);
}

#[test]
fn changing_layer_commands_commit_live_shape_before_their_own_history_entry() {
    type Command = fn(&mut Controller) -> Result<(), ControllerError>;
    for (command, label, selected) in [
        (
            Controller::delete_layer as Command,
            HistoryLabel::DeleteLayer,
            1,
        ),
        (Controller::move_layer_down, HistoryLabel::ReorderLayer, 1),
        (Controller::move_layer_up, HistoryLabel::ReorderLayer, 0),
        (
            |c| c.set_layer_visible(0, false),
            HistoryLabel::LayerProperties,
            1,
        ),
        (
            |c| c.set_layer_properties(0, false, 128),
            HistoryLabel::LayerProperties,
            1,
        ),
    ] {
        let mut c = Controller::new(16, 16).unwrap();
        c.add_layer("Ink").unwrap();
        c.select_layer(selected).unwrap();
        shape(&mut c);
        command(&mut c).unwrap();
        assert!(c.document().active_shape().is_none());
        assert_eq!(c.document().undo_len(), 3);
        assert_eq!(c.history_steps()[2].label, HistoryLabel::Rectangle);
        assert_eq!(c.history_steps()[3].label, label);
    }
}

#[test]
fn add_inserts_directly_above_the_selected_layer() {
    let mut c = Controller::new(16, 16).unwrap();
    c.add_layer("Middle").unwrap();
    c.add_layer("Top").unwrap();
    c.select_layer(1).unwrap();
    assert_eq!(c.add_layer("New").unwrap(), 2);
    assert_eq!(c.document().selected_layer(), 2);
    assert_eq!(c.document().layers()[2].name(), "New");
    assert_eq!(c.document().layers()[3].name(), "Top");
    c.undo().unwrap();
    assert_eq!(c.document().selected_layer(), 1);
    assert_eq!(c.document().layers().len(), 3);
    assert_eq!(c.document().layers()[2].name(), "Top");
}

#[test]
fn duplicate_inserts_a_named_copy_above_the_original_and_selects_it() {
    let mut c = Controller::new(16, 16).unwrap();
    c.add_layer("Middle").unwrap();
    shape(&mut c);
    c.set_layer_properties(1, false, 128).unwrap();
    c.add_layer("Top").unwrap();
    c.select_layer(1).unwrap();
    let undo = c.document().undo_len();
    assert_eq!(c.duplicate_layer("Copy").unwrap(), 2);
    let layers = c.document().layers();
    assert_eq!(c.document().selected_layer(), 2);
    assert_eq!(layers[2].name(), "Copy");
    assert_eq!(layers[2].pixels(), layers[1].pixels());
    assert!(!layers[2].visible());
    assert_eq!(layers[2].opacity(), 128);
    assert_eq!(layers[3].name(), "Top");
    assert_eq!(c.document().undo_len(), undo + 1);
    assert_eq!(
        c.history_steps().last().unwrap().label,
        HistoryLabel::DuplicateLayer
    );
    c.undo().unwrap();
    assert_eq!(c.document().selected_layer(), 1);
    assert_eq!(c.document().layers().len(), 3);
}

#[test]
fn duplicate_commits_the_live_shape_before_copying_the_top_layer() {
    let mut c = Controller::new(16, 16).unwrap();
    shape(&mut c);
    let preview = c.composite();
    assert_eq!(c.duplicate_layer("Copy").unwrap(), 1);
    assert_eq!(c.document().undo_len(), 2);
    assert_eq!(c.document().layers()[0].pixels(), preview);
    assert_eq!(c.document().layers()[1].pixels(), preview);
}

#[test]
fn layer_extremes_select_and_move_with_expected_history() {
    let mut c = Controller::new(16, 16).unwrap();
    c.add_layer("Ink").unwrap();
    c.add_layer("Notes").unwrap();
    let position = c.document().history_position();
    c.select_bottom_layer().unwrap();
    assert_eq!(c.document().selected_layer(), 0);
    c.move_layer_to_bottom().unwrap();
    c.select_top_layer().unwrap();
    assert_eq!(c.document().selected_layer(), 2);
    c.move_layer_to_top().unwrap();
    assert_eq!(c.document().history_position(), position);

    c.select_layer(1).unwrap();
    shape(&mut c);
    c.move_layer_to_top().unwrap();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.document().selected_layer(), 2);
    assert_eq!(c.document().layers()[2].name(), "Ink");
    c.move_layer_to_bottom().unwrap();
    assert_eq!(c.document().selected_layer(), 0);
    assert_eq!(c.document().layers()[0].name(), "Ink");
    assert_eq!(
        c.history_steps()
            .iter()
            .skip(position + 1)
            .map(|s| s.label)
            .collect::<Vec<_>>(),
        [
            HistoryLabel::Rectangle,
            HistoryLabel::ReorderLayer,
            HistoryLabel::ReorderLayer
        ]
    );
}

#[test]
fn merge_down_is_a_noop_at_bottom_and_commits_a_live_shape_above_it() {
    let mut c = Controller::new(16, 16).unwrap();
    shape(&mut c);
    assert!(!c.can_merge_layer_down());
    assert!(!c.merge_layer_down().unwrap());
    assert!(c.document().active_shape().is_some());
    assert_eq!(c.document().history_position(), 0);

    c.add_layer("Ink").unwrap();
    shape(&mut c);
    let composite = c.composite();
    let position = c.document().history_position();
    assert!(c.can_merge_layer_down());
    assert!(c.merge_layer_down().unwrap());
    assert_eq!(c.document().layers().len(), 1);
    assert_eq!(c.composite(), composite);
    assert_eq!(
        c.history_steps()
            .iter()
            .skip(position + 1)
            .map(|s| s.label)
            .collect::<Vec<_>>(),
        [HistoryLabel::Rectangle, HistoryLabel::MergeLayerDown]
    );
}

#[test]
fn indexed_moves_select_the_source_and_record_one_step_each() {
    let mut c = Controller::new(16, 16).unwrap();
    c.rename_layer("Base").unwrap();
    c.add_layer("Ink").unwrap();
    c.add_layer("Notes").unwrap();
    let before = c.document().undo_len();
    for (from, to, order, steps) in [
        (0, 2, ["Ink", "Notes", "Base"], 1),
        (2, 0, ["Base", "Ink", "Notes"], 2),
    ] {
        c.select_layer(1).unwrap();
        c.move_layer(from, to).unwrap();
        assert_eq!(c.document().selected_layer(), to);
        assert_eq!(c.document().undo_len(), before + steps);
        assert!(c.document().layers().iter().map(|l| l.name()).eq(order));
    }
}

#[test]
fn indexed_moves_validate_before_committing_live_edits() {
    let mut c = Controller::new(16, 16).unwrap();
    c.add_layer("Ink").unwrap();
    shape(&mut c);
    let before = c.document().undo_len();
    let live = c.document().active_shape();
    for (from, to) in [(2, 0), (0, 2), (2, 2)] {
        assert!(c.move_layer(from, to).is_err());
    }
    c.move_layer(0, 0).unwrap();
    assert_eq!(c.document().active_shape(), live);
    assert_eq!(c.document().undo_len(), before);
    assert_eq!(c.document().selected_layer(), 1);
    c.move_layer(0, 1).unwrap();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.document().undo_len(), before + 2);
    assert_eq!(c.history_steps()[before + 1].label, HistoryLabel::Rectangle);
    assert_eq!(
        c.history_steps()[before + 2].label,
        HistoryLabel::ReorderLayer
    );
}

#[test]
fn import_commits_live_shape_and_resizes_cached_composite() {
    use hoshi_controller::{Color, PreviewImage};
    use hoshi_core::PixelStore;

    let mut c = Controller::new(16, 16).unwrap();
    c.cached_document_into::<PreviewImage>();
    shape(&mut c);
    let preview = c.composite();
    let mut pixels = PixelStore::new(20, 24, Color::TRANSPARENT);
    pixels.set(19, 23, Color::rgba(1, 2, 3, 255)).unwrap();
    c.import_layer(&pixels, "Photo").unwrap();
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.history_steps()[1].label, HistoryLabel::Rectangle);
    assert_eq!(c.history_steps()[2].label, HistoryLabel::ImportFromFile);
    let cached = c.cached_document_into::<PreviewImage>();
    assert_eq!((cached.width, cached.height), (20, 24));
    assert_eq!(cached.rgba, c.thumbnail(20, 24).rgba);
    c.undo().unwrap();
    assert_eq!(c.composite(), preview);
}

#[test]
fn failed_import_preserves_floating_pixels_and_redo() {
    use hoshi_core::{Color, PixelStore};

    let mut c = Controller::new(160, 20_001).unwrap();
    let ink = Color::rgba(20, 60, 90, 255);
    c.paste(&PixelStore::new(40, 40, ink)).unwrap();
    c.pointer_down(12., 12.).unwrap();
    c.pointer_move(62., 42.).unwrap();
    c.pointer_up().unwrap();
    assert!(c.undo().unwrap());
    assert_eq!(c.document().floating_bounds(), Some((0, 0, 40, 40)));

    // Padding this uniform image by one row exceeds the default memory budget.
    let pixels = PixelStore::new(20_000, 20_000, ink);
    assert_eq!(
        c.import_layer(&pixels, "Photo"),
        Err(ControllerError::Core(Error::MemoryLimit))
    );
    assert_eq!(c.document().floating_bounds(), Some((0, 0, 40, 40)));
    assert!(c.redo().unwrap());
    assert_eq!(c.document().floating_bounds(), Some((50, 30, 40, 40)));
}

#[test]
fn import_with_idle_selection_tool_leaves_selection_changes_to_core() {
    use hoshi_core::{Color, PixelStore};

    for width in [8, 20] {
        let mut c = Controller::new(16, 16).unwrap();
        c.set_tool(Tool::RectangleSelect).unwrap();
        c.select_all().unwrap();
        let selection = c.selection_bounds();
        let before = c.document().undo_len();
        let pixels = PixelStore::new(width, 8, Color::TRANSPARENT);
        c.import_layer(&pixels, "Photo").unwrap();
        assert_eq!(
            c.selection_bounds(),
            if width <= 16 { selection } else { None }
        );
        assert_eq!(c.document().undo_len(), before + 1);
        assert!(c.undo().unwrap());
        assert_eq!(c.selection_bounds(), selection);
    }
}

#[test]
fn growing_import_reclaims_cached_composite_under_memory_pressure() {
    use hoshi_controller::PreviewImage;
    use hoshi_core::{Color, PixelStore, TILE_SIZE, configure_memory_budget, memory_usage};

    // Isolate the process-wide budget from other tests.
    if std::env::var_os("HOSHI_IMPORT_CHILD").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("HOSHI_IMPORT_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let mut c = Controller::new(TILE_SIZE, TILE_SIZE).unwrap();
    let ink = Color::rgba(20, 60, 90, 255);
    c.new_image(TILE_SIZE, TILE_SIZE, 96., ink).unwrap();
    let before = memory_usage();
    c.cached_document_into::<PreviewImage>();
    let cached = memory_usage() - before;
    assert!(cached > 0);
    // Allow one padded tile plus raw and compressed history buffers, with
    // half a tile of headroom. Keeping the cached tile would exceed this.
    configure_memory_budget(before + 3 * cached + cached / 2).unwrap();
    let pixels = PixelStore::new(TILE_SIZE + 1, TILE_SIZE, Color::TRANSPARENT);
    c.import_layer(&pixels, "Photo").unwrap();
    assert_eq!(c.document().width(), TILE_SIZE + 1);
    assert_eq!(c.document().composite_pixel(0, 0, false), ink);
}
