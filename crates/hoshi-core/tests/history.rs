use hoshi_core::{
    BlendMode, Color, Document, Error, HistoryLabel, LayerProperties, Shape, ShapeKind, ShapeStyle,
};

fn rectangle(color: Color) -> Shape {
    Shape {
        kind: ShapeKind::Rectangle,
        x: 0,
        y: 0,
        width: 2,
        height: 2,
        corner_radius: 0.0,
        rotation_degrees: 0,
        flip_horizontal: false,
        flip_vertical: false,
        rendering: hoshi_core::RenderOptions {
            antialias: false,
            ..Default::default()
        },
        style: ShapeStyle::Fill(color),
    }
}

#[test]
fn chronological_history_tracks_current_redo_and_navigation() {
    let mut doc = Document::new(4, 4).unwrap();
    doc.add_layer("Ink").unwrap();
    doc.rename_layer(1, "Sketch").unwrap();
    doc.set_layer_properties(1, false, 128).unwrap();
    let labels = || {
        doc.history_steps()
            .into_iter()
            .map(|step| step.label)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(),
        [
            HistoryLabel::OldestAvailableState,
            HistoryLabel::AddLayer,
            HistoryLabel::RenameLayer,
            HistoryLabel::LayerProperties
        ]
    );
    assert_eq!(doc.history_position(), 3);
    assert!(doc.history_steps()[3].is_current);
    doc.undo().unwrap();
    let steps = doc.history_steps();
    assert!(steps[2].is_current && steps[3].is_redo);
    assert!(!steps[1].is_redo);
    assert!(doc.go_to_history_step(1).unwrap());
    assert_eq!(doc.layers()[1].name(), "Ink");
    assert!(doc.layers()[1].visible());
    assert_eq!(doc.redo_len(), 2);
    assert!(doc.go_to_history_step(3).unwrap());
    assert_eq!(doc.layers()[1].name(), "Sketch");
    assert!(!doc.layers()[1].visible());
    assert_eq!(doc.layers()[1].opacity(), 128);
    assert!(!doc.go_to_history_step(3).unwrap());
    assert_eq!(doc.go_to_history_step(4), Err(Error::InvalidHistoryStep));
    assert_eq!(doc.history_position(), 3);
}

#[test]
fn all_history_remains_available_and_branch_discards_only_redo() {
    let mut doc = Document::new(1, 1).unwrap();
    for index in 0..25 {
        doc.rename_layer(0, format!("Layer {index}")).unwrap();
    }
    assert_eq!(doc.history_steps().len(), 26);
    assert_eq!(doc.history_position(), 25);
    assert_eq!(
        doc.history_steps()[0].label,
        HistoryLabel::OldestAvailableState
    );
    doc.go_to_history_step(0).unwrap();
    assert_eq!(doc.layers()[0].name(), "Background");
    assert!(doc.history_steps()[0].is_current);
    assert!(doc.history_steps()[1..].iter().all(|step| step.is_redo));
    doc.go_to_history_step(25).unwrap();
    assert_eq!(doc.layers()[0].name(), "Layer 24");
    doc.go_to_history_step(10).unwrap();
    doc.rename_layer(0, "Branch").unwrap();
    assert_eq!(doc.redo_len(), 0);
    assert_eq!(doc.history_steps().len(), 12);
    assert_eq!(
        doc.history_steps().last().unwrap().label,
        HistoryLabel::RenameLayer
    );
    assert!(doc.history_steps().last().unwrap().is_current);
    assert_eq!(doc.go_to_history_step(12), Err(Error::InvalidHistoryStep));
}

#[test]
fn previews_noops_and_toolbar_undo_keep_existing_history_contract() {
    let mut doc = Document::new(4, 4).unwrap();
    doc.rename_layer(0, "Background").unwrap();
    doc.begin_shape(rectangle(Color::TRANSPARENT)).unwrap();
    assert!(!doc.commit_shape().unwrap());
    assert_eq!(doc.history_steps().len(), 1);
    let shape = rectangle(Color::rgba(255, 0, 0, 255));
    doc.begin_shape(shape).unwrap();
    assert_eq!(doc.go_to_history_step(0), Err(Error::ActiveShape));
    assert_eq!(doc.active_shape(), Some(shape));
    assert_eq!(doc.history_steps().len(), 1);
    assert!(
        doc.undo().unwrap(),
        "toolbar Undo still commits then undoes the preview"
    );
    assert_eq!((doc.undo_len(), doc.redo_len()), (0, 1));
    assert_eq!(doc.history_steps()[1].label, HistoryLabel::Rectangle);
    assert!(doc.history_steps()[1].is_redo);
    doc.go_to_history_step(1).unwrap();
    assert_eq!(doc.composite(false)[0], Color::rgba(255, 0, 0, 255));
}

#[test]
fn paste_selection_label_survives_disk_history_navigation() {
    use hoshi_core::{SelectionArea, SelectionMode};
    let mut doc = Document::new(8, 8).unwrap();
    doc.select_all().unwrap();
    let contours = doc.selection_contours();
    doc.deselect_all().unwrap();
    let bytes = doc.history_storage_bytes();
    doc.select(SelectionArea::Polygons(&contours), SelectionMode::Replace)
        .unwrap();
    assert!(doc.history_storage_bytes() > bytes);
    assert!(doc.undo().unwrap());
    assert!(!doc.has_selection());
    assert!(doc.redo().unwrap());
    assert_eq!(doc.selection_contours(), contours);
    assert_eq!(
        doc.history_step(doc.history_position()).unwrap().label,
        HistoryLabel::PasteSelection
    );
}

#[test]
fn import_label_survives_disk_history_navigation() {
    let mut doc = Document::new(1, 1).unwrap();
    let pixels = hoshi_core::PixelStore::new(2, 3, Color::rgba(1, 2, 3, 255));
    doc.import_layer(&pixels, "Photo").unwrap();
    assert!(doc.history_storage_bytes() > 0);
    assert!(doc.undo().unwrap());
    assert!(doc.redo().unwrap());
    assert_eq!(doc.layers()[1].pixels(), &pixels);
    assert_eq!(
        doc.history_step(doc.history_position()).unwrap().label,
        HistoryLabel::ImportFromFile
    );
}

#[test]
fn clone_stamp_label_survives_disk_history_navigation() {
    use hoshi_core::{BrushTip, Pressure, StrokeBlend, StrokeStyle, geometry::Point};
    let mut doc = Document::new_with_background(2, 2, 96., Color::rgba(1, 2, 3, 255)).unwrap();
    doc.add_layer("Top").unwrap();
    let before = doc.layers()[1].pixels().clone();
    let bytes = doc.history_storage_bytes();
    let style = StrokeStyle {
        tip: BrushTip::DEFAULT,
        blend: StrokeBlend::Erase,
    };
    doc.begin_clone_stroke(style, Point::new(1., 1.), Pressure::FULL, 0, (0, 0))
        .unwrap();
    assert!(doc.commit_stroke().unwrap());
    let after = doc.layers()[1].pixels().clone();
    assert_ne!(before, after);
    assert!(doc.history_storage_bytes() > bytes);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.layers()[1].pixels(), &before);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.layers()[1].pixels(), &after);
    assert_eq!(
        doc.history_step(doc.history_position()).unwrap().label,
        HistoryLabel::CloneStamp
    );
}

#[test]
fn adjustment_history_codes_round_trip() {
    for (code, label) in [
        (51, HistoryLabel::Posterize),
        (52, HistoryLabel::Sepia),
        (53, HistoryLabel::GaussianBlur),
        (54, HistoryLabel::HueSaturation),
        (55, HistoryLabel::Emboss),
        (56, HistoryLabel::Relief),
        (57, HistoryLabel::Pixelate),
        (58, HistoryLabel::Levels),
        (59, HistoryLabel::AddNoise),
        (60, HistoryLabel::MotionBlur),
        (61, HistoryLabel::Median),
        (62, HistoryLabel::Outline),
        (63, HistoryLabel::ReduceNoise),
        (64, HistoryLabel::Sharpen),
        (65, HistoryLabel::MoveSelection),
        (79, HistoryLabel::Curves),
        (80, HistoryLabel::ZoomBlur),
        (81, HistoryLabel::RadialBlur),
        (82, HistoryLabel::SquareBlur),
        (83, HistoryLabel::Fragment),
        (84, HistoryLabel::SurfaceBlur),
        (85, HistoryLabel::SketchBlur),
        (86, HistoryLabel::BokehBlur),
        (87, HistoryLabel::AutoLevel),
        (92, HistoryLabel::Gradient),
        (93, HistoryLabel::Exposure),
        (94, HistoryLabel::TemperatureTint),
        (95, HistoryLabel::HighlightsShadows),
    ] {
        assert_eq!(HistoryLabel::ALL[code], label);
        let position = HistoryLabel::ALL.iter().position(|&item| item == label);
        assert_eq!(position, Some(code));
    }
}

#[test]
fn blend_mode_changes_are_one_undoable_layer_property_edit() {
    let mut doc = Document::new(1, 1).unwrap();
    let original = doc.layers()[0].properties();
    assert_eq!(original.blend_mode, BlendMode::Normal);
    let multiply = LayerProperties {
        blend_mode: BlendMode::Multiply,
        ..original
    };
    doc.apply_layer_properties(0, multiply).unwrap();
    assert_eq!(doc.layers()[0].properties(), multiply);
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(doc.history_steps()[1].label, HistoryLabel::LayerProperties);
    doc.apply_layer_properties(0, multiply).unwrap();
    assert_eq!(doc.undo_len(), 1);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.layers()[0].properties(), original);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.layers()[0].properties(), multiply);

    doc.set_layer_properties(0, false, 128).unwrap();
    assert_eq!(
        doc.layers()[0].properties(),
        LayerProperties {
            visible: false,
            opacity: 128,
            ..multiply
        }
    );
    let steps = doc.history_steps();
    assert_eq!(
        doc.apply_layer_properties(1, original),
        Err(Error::InvalidLayer)
    );
    assert_eq!(doc.history_steps(), steps);
}
