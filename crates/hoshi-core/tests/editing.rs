use hoshi_core::{
    BlendMode, Color, Document, Error, LayerProperties, PixelStore, Shape, ShapeKind, ShapeStyle,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

#[test]
fn quarter_turn_rotates_nonsquare_rectangle_about_its_center() {
    let mut doc = Document::new(8, 8).unwrap();
    let mut shape = rectangle(2, 3, 4, 2, RED);
    shape.rotation_degrees = 90;
    doc.begin_shape(shape).unwrap();
    let pixels = doc.composite(true);
    for y in 0..8 {
        for x in 0..8 {
            let expected = if (3..5).contains(&x) && (2..6).contains(&y) {
                RED
            } else {
                Color::TRANSPARENT
            };
            assert_eq!(pixels[y * 8 + x], expected, "pixel {x},{y}");
        }
    }
    assert_eq!(doc.undo_len(), 0);
    assert!(doc.layers()[0].pixels().iter().all(|pixel| pixel.a == 0));
}

#[test]
fn arbitrary_rotation_preview_commit_and_history_match_exactly() {
    let mut doc = Document::new(12, 12).unwrap();
    let mut shape = rectangle(3, 4, 6, 3, RED);
    shape.rotation_degrees = 37;
    doc.begin_shape(shape).unwrap();
    let preview = doc.composite(true);
    assert!(preview.contains(&RED));
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false), preview);
    assert_eq!(doc.undo_len(), 1);
    doc.undo().unwrap();
    assert!(doc.composite(false).iter().all(|pixel| pixel.a == 0));
    doc.redo().unwrap();
    assert_eq!(doc.composite(false), preview);
}

#[test]
fn rotated_shape_clips_to_canvas_and_normalizes_signed_angles() {
    let mut doc = Document::new(4, 4).unwrap();
    let mut shape = rectangle(0, 0, 4, 2, RED);
    shape.rotation_degrees = -270;
    doc.begin_shape(shape).unwrap();
    let pixels = doc.composite(true);
    for y in 0..4 {
        for x in 0..4 {
            let expected = if (1..3).contains(&x) && y < 3 {
                RED
            } else {
                Color::TRANSPARENT
            };
            assert_eq!(pixels[y * 4 + x], expected, "pixel {x},{y}");
        }
    }
    shape.rotation_degrees = 450;
    doc.adjust_shape(shape).unwrap();
    assert_eq!(doc.composite(true), pixels);
}

#[test]
fn rotation_preserves_outline_fill_and_ellipse_geometry() {
    let mut doc = Document::new(9, 9).unwrap();
    let mut shape = rectangle(2, 3, 5, 3, RED);
    shape.rotation_degrees = 90;
    shape.style = ShapeStyle::Both {
        fill: RED,
        outline: BLUE,
        width: 1.0,
    };
    doc.begin_shape(shape).unwrap();
    let pixels = doc.composite(true);
    assert_eq!(pixels.iter().filter(|&&pixel| pixel == RED).count(), 3);
    assert_eq!(pixels.iter().filter(|&&pixel| pixel == BLUE).count(), 12);
    assert_eq!(pixels[4 * 9 + 4], RED);
    shape.kind = ShapeKind::Ellipse;
    shape.style = ShapeStyle::Fill(RED);
    doc.adjust_shape(shape).unwrap();
    let ellipse = doc.composite(true);
    assert_eq!(ellipse[4 * 9 + 4], RED);
    assert_eq!(ellipse[2 * 9 + 3], Color::TRANSPARENT);
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false), ellipse);
}

fn rectangle(x: i32, y: i32, width: u32, height: u32, color: Color) -> Shape {
    Shape {
        kind: ShapeKind::Rectangle,
        x,
        y,
        width,
        height,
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
fn dimensions_are_validated_before_allocation() {
    for (w, h) in [(0, 1), (1, 0), (u32::MAX, u32::MAX), (262145, 1)] {
        assert!(matches!(Document::new(w, h), Err(Error::InvalidDimensions)));
    }
    assert!(Document::new(1024, 1024).is_ok());
}

#[test]
fn adjust_preview_cancel_preserve_document_and_history() {
    let mut doc = Document::new(4, 4).unwrap();
    doc.begin_shape(rectangle(0, 0, 2, 2, RED)).unwrap();
    assert_eq!(doc.composite(true)[0], RED);
    assert!(doc.composite(false).iter().all(|p| p.a == 0));
    doc.adjust_shape(rectangle(2, 2, 2, 2, BLUE)).unwrap();
    assert_eq!(doc.composite(true)[0], Color::TRANSPARENT);
    assert_eq!(doc.composite(true)[10], BLUE);
    assert_eq!(doc.undo_len(), 0);
    assert!(doc.layers()[0].pixels().iter().all(|p| p.a == 0));
    doc.cancel_shape();
    assert!(doc.composite(true).iter().all(|p| p.a == 0));
    assert_eq!(doc.undo_len(), 0);
}

#[test]
fn commit_is_one_action_with_exact_undo_redo() {
    let mut doc = Document::new(4, 4).unwrap();
    doc.begin_shape(rectangle(-1, -1, 3, 3, RED)).unwrap();
    let preview = doc.composite(true);
    assert!(doc.commit_shape().unwrap());
    assert_eq!(doc.composite(false), preview);
    assert_eq!(preview.iter().filter(|&&p| p == RED).count(), 4);
    assert_eq!(doc.undo_len(), 1);
    assert!(doc.undo().unwrap());
    assert!(doc.composite(false).iter().all(|p| p.a == 0));
    assert!(doc.redo().unwrap());
    assert_eq!(doc.composite(false), preview);
    assert!(!doc.redo().unwrap());
}

#[test]
fn new_mutation_invalidates_redo_but_noop_does_not() {
    let mut doc = Document::new(2, 2).unwrap();
    doc.begin_shape(rectangle(0, 0, 1, 1, RED)).unwrap();
    doc.commit_shape().unwrap();
    doc.undo().unwrap();
    doc.begin_shape(rectangle(i32::MAX, i32::MIN, 2, 2, RED))
        .unwrap();
    assert!(!doc.commit_shape().unwrap());
    assert_eq!(doc.redo_len(), 1);
    doc.begin_shape(rectangle(1, 1, 1, 1, BLUE)).unwrap();
    doc.commit_shape().unwrap();
    assert_eq!(doc.redo_len(), 0);
}

#[test]
fn outline_and_fill_have_distinct_pixels() {
    let mut doc = Document::new(5, 5).unwrap();
    let mut shape = rectangle(0, 0, 5, 5, RED);
    shape.style = ShapeStyle::Both {
        fill: RED,
        outline: BLUE,
        width: 1.0,
    };
    doc.begin_shape(shape).unwrap();
    let pixels = doc.composite(true);
    assert_eq!(pixels.iter().filter(|&&p| p == BLUE).count(), 16);
    assert_eq!(pixels.iter().filter(|&&p| p == RED).count(), 9);
    shape.style = ShapeStyle::Outline {
        color: BLUE,
        width: 1.0,
    };
    doc.adjust_shape(shape).unwrap();
    assert_eq!(doc.composite(true)[12], Color::TRANSPARENT);
}

#[test]
fn ellipse_excludes_corners_and_includes_center() {
    let mut doc = Document::new(5, 5).unwrap();
    let mut shape = rectangle(0, 0, 5, 5, RED);
    shape.kind = ShapeKind::Ellipse;
    doc.begin_shape(shape).unwrap();
    let preview = doc.composite(true);
    for i in [0, 4, 20, 24] {
        assert_eq!(preview[i], Color::TRANSPARENT);
    }
    assert_eq!(preview[12], RED);
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false), preview);
}

#[test]
fn source_over_opacity_visibility_and_order_match_preview() {
    let mut doc = Document::new(1, 1).unwrap();
    doc.begin_shape(rectangle(0, 0, 1, 1, BLUE)).unwrap();
    doc.commit_shape().unwrap();
    let top = doc.add_layer("Ink").unwrap();
    doc.set_layer_properties(top, true, 128).unwrap();
    doc.begin_shape(rectangle(0, 0, 1, 1, RED)).unwrap();
    let preview = doc.composite(true);
    assert_eq!(preview, vec![Color::rgba(128, 0, 127, 255)]);
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false), preview);
    doc.set_layer_properties(top, false, 128).unwrap();
    assert_eq!(doc.composite(false), vec![BLUE]);
    doc.undo().unwrap();
    assert_eq!(doc.composite(false), preview);
    doc.move_layer(top, 0).unwrap();
    assert_eq!(doc.selected_layer(), 0);
    assert_eq!(doc.composite(false), vec![BLUE]);
    doc.undo().unwrap();
    assert_eq!(doc.layers()[1].name(), "Ink");
}

#[test]
fn active_shape_is_committed_before_undo_or_layer_switch() {
    let mut doc = Document::new(2, 2).unwrap();
    doc.add_layer("top").unwrap();
    doc.begin_shape(rectangle(0, 0, 1, 1, RED)).unwrap();
    assert_eq!(doc.redo(), Err(Error::ActiveShape));
    doc.select_layer(0).unwrap();
    assert!(doc.active_shape().is_none());
    assert_eq!(doc.layers()[1].pixels()[0], RED);
    doc.undo().unwrap();
    assert_eq!(doc.layers()[1].pixels()[0], Color::TRANSPARENT);
    doc.begin_shape(rectangle(0, 0, 1, 1, BLUE)).unwrap();
    doc.undo().unwrap();
    assert!(doc.active_shape().is_none());
    assert!(doc.composite(false).iter().all(|p| p.a == 0));
}

#[test]
fn invalid_operations_do_not_change_state() {
    let mut doc = Document::new(2, 2).unwrap();
    assert_eq!(doc.delete_layer(0), Err(Error::LastLayer));
    assert_eq!(doc.select_layer(4), Err(Error::InvalidLayer));
    assert_eq!(
        doc.begin_shape(rectangle(0, 0, 0, 1, RED)),
        Err(Error::InvalidShape)
    );
    doc.begin_shape(rectangle(0, 0, 1, 1, RED)).unwrap();
    assert_eq!(
        doc.adjust_shape(rectangle(0, 0, 1, 0, RED)),
        Err(Error::InvalidShape)
    );
    assert_eq!(doc.rename_layer(0, "oops"), Err(Error::ActiveShape));
    assert_eq!(doc.layers()[0].name(), "Background");
    assert_eq!(doc.active_shape(), Some(rectangle(0, 0, 1, 1, RED)));
    assert_eq!(doc.undo_len(), 0);
}

#[test]
fn transparent_shapes_do_not_create_history() {
    let mut doc = Document::new(2, 2).unwrap();
    doc.begin_shape(rectangle(0, 0, 2, 2, Color::TRANSPARENT))
        .unwrap();
    assert!(!doc.commit_shape().unwrap());
    assert_eq!(doc.undo_len(), 0);
}

#[test]
fn layer_actions_and_selection_roundtrip_through_history() {
    let mut doc = Document::new(1, 1).unwrap();
    doc.add_layer("second").unwrap();
    doc.rename_layer(1, "renamed").unwrap();
    doc.add_layer("third").unwrap();
    doc.delete_layer(0).unwrap();
    assert_eq!(doc.selected_layer(), 1);
    assert_eq!(doc.layers()[0].name(), "renamed");
    doc.undo().unwrap();
    assert_eq!(doc.selected_layer(), 2);
    assert_eq!(doc.layers().len(), 3);
    doc.redo().unwrap();
    assert_eq!(doc.layers().len(), 2);
    assert_eq!(doc.layers()[1].name(), "third");
}

#[test]
fn history_retains_all_actions_without_a_fixed_step_cap() {
    let mut doc = Document::new(1, 1).unwrap();
    for i in 0..30 {
        doc.rename_layer(0, format!("layer {i}")).unwrap();
    }
    assert_eq!(doc.undo_len(), 30);
    for _ in 0..30 {
        assert!(doc.undo().unwrap());
    }
    assert!(!doc.undo().unwrap());
    for _ in 0..30 {
        assert!(doc.redo().unwrap());
    }
    assert_eq!(doc.layers()[0].name(), "layer 29");
}

#[test]
fn forty_layers_support_rename_undo_redo_and_replacement() {
    let mut doc = Document::new(1, 1).unwrap();
    for index in 1..39 {
        doc.add_layer(format!("Layer {index}")).unwrap();
    }
    assert_eq!(doc.add_layer("fortieth"), Ok(39));
    doc.rename_layer(39, "renamed").unwrap();
    doc.undo().unwrap();
    let selected = doc.selected_layer();
    let undo = doc.undo_len();
    assert_eq!(doc.rename_layer(40, "invalid"), Err(Error::InvalidLayer));
    assert_eq!(doc.layers().len(), 40);
    assert_eq!(doc.selected_layer(), selected);
    assert_eq!(doc.undo_len(), undo);
    assert_eq!(doc.redo_len(), 1);
    doc.redo().unwrap();
    assert_eq!(doc.layers()[39].name(), "renamed");

    doc.delete_layer(0).unwrap();
    assert_eq!(doc.add_layer("replacement"), Ok(39));
}

#[test]
fn low_opacity_preserves_color_precision_before_final_rounding() {
    let mut doc = Document::new(1, 1).unwrap();
    doc.begin_shape(rectangle(0, 0, 1, 1, Color::rgba(0, 0, 255, 1)))
        .unwrap();
    doc.commit_shape().unwrap();
    let top = doc.add_layer("Low opacity").unwrap();
    doc.set_layer_properties(top, true, 23).unwrap();
    doc.begin_shape(rectangle(0, 0, 1, 1, Color::rgba(255, 0, 0, 1)))
        .unwrap();

    // Source-over with effective source alpha 23/65025, not rounded to zero.
    let expected = vec![Color::rgba(21, 0, 234, 1)];
    assert_eq!(doc.composite(true), expected);
    doc.commit_shape().unwrap();
    assert_eq!(doc.composite(false), expected);
    doc.undo().unwrap();
    assert_eq!(doc.composite(false), vec![Color::rgba(0, 0, 255, 1)]);
    doc.redo().unwrap();
    assert_eq!(doc.composite(false), expected);
}

#[test]
fn moving_any_layer_preserves_selected_layer_identity() {
    for selected in 0..4 {
        for from in 0..4 {
            for to in 0..4 {
                let mut doc = Document::new(1, 1).unwrap();
                for index in 1..4 {
                    doc.add_layer(format!("Layer {index}")).unwrap();
                }
                doc.select_layer(selected).unwrap();
                let selected_name = doc.layers()[selected].name().to_owned();
                doc.move_layer(from, to).unwrap();
                assert_eq!(doc.layers()[doc.selected_layer()].name(), selected_name);
                if from != to {
                    doc.undo().unwrap();
                    assert_eq!(doc.selected_layer(), selected);
                    doc.redo().unwrap();
                    assert_eq!(doc.layers()[doc.selected_layer()].name(), selected_name);
                }
            }
        }
    }
}

fn merge_fixture() -> Document {
    let mut doc = Document::new(8, 8).unwrap().with_layer_name("Base");
    doc.begin_shape(rectangle(0, 0, 4, 4, RED)).unwrap();
    doc.commit_shape().unwrap();
    doc.add_layer("Ink").unwrap();
    doc.begin_shape(rectangle(2, 2, 4, 4, BLUE)).unwrap();
    doc.commit_shape().unwrap();
    doc
}

#[test]
fn merge_down_matches_composite_and_round_trips_history() {
    use hoshi_core::HistoryLabel;

    for (opacity, selected) in [(255, 0), (128, 1)] {
        let mut doc = merge_fixture();
        doc.set_layer_properties(1, true, opacity).unwrap();
        doc.select_layer(selected).unwrap();
        let before = doc.snapshot();
        let composite = doc.composite(false);
        let position = doc.history_position();
        doc.merge_layer_down(1).unwrap();
        assert_eq!(doc.layers().len(), 1);
        assert_eq!(doc.selected_layer(), 0);
        assert_eq!(doc.composite(false), composite);
        assert_eq!(doc.history_position(), position + 1);
        assert_eq!(
            doc.history_step(position + 1).unwrap().label,
            HistoryLabel::MergeLayerDown
        );

        let merged = doc.snapshot();
        assert!(doc.undo().unwrap());
        assert_eq!(doc.snapshot(), before);
        assert_eq!(doc.selected_layer(), selected);
        assert!(doc.redo().unwrap());
        assert_eq!(doc.snapshot(), merged);
    }
}

#[test]
fn merge_down_keeps_lower_properties_and_ignores_hidden_upper_pixels() {
    for visible in [true, false] {
        let mut doc = merge_fixture();
        doc.set_layer_properties(0, false, 128).unwrap();
        doc.set_layer_properties(1, visible, 128).unwrap();
        let before = doc.snapshot();
        let position = doc.history_position();
        for invalid in [0, 2] {
            assert_eq!(doc.merge_layer_down(invalid), Err(Error::InvalidLayer));
            assert_eq!(doc.snapshot(), before);
            assert_eq!(doc.history_position(), position);
        }
        let lower_pixels = doc.layers()[0].pixels().to_vec();
        doc.merge_layer_down(1).unwrap();
        let lower = &doc.layers()[0];
        assert_eq!(doc.layers().len(), 1);
        assert_eq!(lower.name(), "Base");
        assert!(!lower.visible());
        assert_eq!(lower.opacity(), 128);
        if visible {
            assert_eq!(lower.pixels().get(2, 2), Color::rgba(127, 0, 128, 255));
        } else {
            assert_eq!(lower.pixels().to_vec(), lower_pixels);
        }
    }
}

#[test]
fn merge_down_finishes_floating_pixels_on_either_layer() {
    use hoshi_core::HistoryLabel;

    for layer in [0, 1] {
        let mut doc = merge_fixture();
        doc.select_layer(layer).unwrap();
        doc.select_all().unwrap();
        doc.move_pixels(1., 0., false).unwrap();
        let before = doc.snapshot();
        let composite = doc.composite(false);
        let position = doc.history_position();
        doc.merge_layer_down(1).unwrap();
        assert!(!doc.has_floating());
        assert_eq!(doc.composite(false), composite);
        assert_eq!(doc.history_position(), position + 2);
        assert_eq!(
            doc.history_step(position + 1).unwrap().label,
            HistoryLabel::FinishPixels
        );
        assert_eq!(
            doc.history_step(position + 2).unwrap().label,
            HistoryLabel::MergeLayerDown
        );
        assert!(doc.undo().unwrap());
        assert!(!doc.has_floating());
        assert_eq!(doc.layers().len(), 2);
        assert!(doc.undo().unwrap());
        assert_eq!(doc.snapshot(), before);
    }
}

#[test]
fn merge_down_budget_failure_preserves_floating_pixels_and_redo() {
    use hoshi_core::{MemoryReservation, memory_budget, memory_usage};

    const CHILD: &str = "HOSHI_MERGE_DOWN_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "editing::merge_down_budget_failure_preserves_floating_pixels_and_redo",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        return;
    }

    let mut doc = merge_fixture();
    doc.select_all().unwrap();
    // An identity floating edit needs no new tile when staged for finishing.
    doc.move_pixels(0., 0., true).unwrap();
    assert!(doc.has_floating());
    doc.finish_pixels().unwrap();
    doc.undo().unwrap();
    let before = doc.snapshot();
    let history = doc.history_steps();
    let generation = doc.history_generation();
    let reservation = MemoryReservation::new(memory_budget() - memory_usage()).unwrap();
    assert_eq!(doc.merge_layer_down(1), Err(Error::MemoryLimit));
    drop(reservation);
    assert_eq!(doc.snapshot(), before);
    assert!(before.same_storage_as(&doc));
    assert_eq!(doc.history_steps(), history);
    assert_eq!(doc.history_generation(), generation);
    assert!(doc.redo().unwrap());
}

#[test]
fn import_inserts_at_top_left_above_selected_layer_without_shrinking() {
    let mut doc = Document::new(3, 2).unwrap();
    doc.add_layer("Top").unwrap();
    doc.select_layer(0).unwrap();
    doc.select_all().unwrap();
    let mut pixels = PixelStore::new(2, 1, RED);
    pixels.set(1, 0, BLUE).unwrap();
    doc.import_layer(&pixels, "Photo").unwrap();
    assert_eq!((doc.width(), doc.height()), (3, 2));
    assert!(doc.has_selection());
    assert_eq!(doc.selected_layer(), 1);
    assert_eq!(doc.layers()[2].name(), "Top");
    let layer = &doc.layers()[1];
    assert_eq!(layer.name(), "Photo");
    assert!(layer.visible());
    assert_eq!(layer.opacity(), 255);
    let clear = Color::TRANSPARENT;
    assert_eq!(layer.pixels(), vec![RED, BLUE, clear, clear, clear, clear]);
}

#[test]
fn import_grows_only_required_axis_and_undo_restores_layers_and_selection() {
    let mut doc = Document::new_with_background(2, 2, 96., RED).unwrap();
    doc.add_layer("Ink").unwrap();
    doc.begin_shape(rectangle(1, 1, 1, 1, BLUE)).unwrap();
    doc.commit_shape().unwrap();
    doc.select_all().unwrap();
    let before = doc.snapshot();
    let position = doc.history_position();
    doc.import_layer(&PixelStore::new(3, 1, BLUE), "Photo")
        .unwrap();
    assert_eq!((doc.width(), doc.height()), (3, 2));
    assert!(!doc.has_selection());
    assert_eq!(doc.selected_layer(), 2);
    let clear = Color::TRANSPARENT;
    assert_eq!(
        doc.layers()[0].pixels(),
        vec![RED, RED, clear, RED, RED, clear]
    );
    assert_eq!(
        doc.layers()[1].pixels(),
        vec![clear, clear, clear, clear, BLUE, clear]
    );
    assert_eq!(
        doc.layers()[2].pixels(),
        vec![BLUE, BLUE, BLUE, clear, clear, clear]
    );
    assert_eq!(doc.history_position(), position + 1);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.snapshot(), before);
    assert_eq!(doc.selected_layer(), 1);
    assert!(doc.has_selection());
}

#[test]
fn failed_import_preserves_floating_pixels_and_redo() {
    use hoshi_core::MAX_DIMENSION;

    let mut doc = Document::new(2, 2).unwrap();
    doc.paste_pixels(&PixelStore::new(1, 1, RED), (0, 0))
        .unwrap();
    doc.finish_pixels().unwrap();
    doc.undo().unwrap();
    let before = doc.snapshot();
    let history = doc.history_steps();
    for (w, h, name, error) in [
        (3, 3, " ", Error::InvalidLayerName),
        (0, 1, "Empty", Error::InvalidDimensions),
        (1, MAX_DIMENSION + 1, "Tall", Error::InvalidDimensions),
    ] {
        let pixels = PixelStore::new(w, h, BLUE);
        assert_eq!(doc.import_layer(&pixels, name), Err(error));
        assert!(before.same_storage_as(&doc));
        assert_eq!(doc.selected_layer(), 0);
        assert_eq!(doc.history_steps(), history);
    }
}

#[test]
fn import_at_layer_limit_preserves_document_and_history() {
    use hoshi_core::MAX_LAYERS;

    // Repeat a single V3 layer record without creating thousands of undo entries.
    let project = Document::new(1, 1).unwrap().encode_project().unwrap();
    let mut bytes = project[..28].to_vec();
    bytes.extend_from_slice(&u32::try_from(MAX_LAYERS).unwrap().to_le_bytes());
    bytes.extend_from_slice(&project[32..39]);
    bytes.extend_from_slice(&project[39..project.len() - 4].repeat(MAX_LAYERS));
    bytes.extend_from_slice(&crc32fast::hash(&bytes).to_le_bytes());
    let mut doc = Document::decode_project(&bytes).unwrap();
    let before = doc.snapshot();
    let history = doc.history_steps();
    assert_eq!(
        doc.import_layer(&PixelStore::new(2, 2, BLUE), "Photo"),
        Err(Error::LayerLimit)
    );
    assert!(before.same_storage_as(&doc));
    assert_eq!(doc.selected_layer(), 0);
    assert_eq!(doc.history_steps(), history);
}

#[test]
fn import_growth_over_budget_leaves_uniform_layer_untouched() {
    let mut doc = Document::new_with_background(20_000, 20_000, 96., RED).unwrap();
    let before = doc.snapshot();
    let history = doc.history_steps();
    let pixels = PixelStore::new(20_001, 1, BLUE);
    assert_eq!(doc.import_layer(&pixels, "Wide"), Err(Error::MemoryLimit));
    assert!(before.same_storage_as(&doc));
    assert_eq!(doc.history_steps(), history);
}

#[test]
fn import_finishes_floating_pixels_before_inserting_the_layer() {
    let mut doc = Document::new(2, 2).unwrap();
    let pixels = PixelStore::new(1, 1, RED);
    doc.paste_pixels(&pixels, (1, 1)).unwrap();
    doc.import_layer(&pixels, "Photo").unwrap();
    assert!(!doc.has_floating());
    assert_eq!(doc.layers()[0].pixels().get(1, 1), RED);
    assert!(doc.undo().unwrap());
    assert!(!doc.has_floating());
    assert_eq!(doc.layers().len(), 1);
    assert!(doc.undo().unwrap());
    assert!(doc.has_floating());
}

#[test]
fn only_duplicate_inherits_the_source_blend_mode() {
    let mut doc = Document::new(1, 1).unwrap();
    doc.apply_layer_properties(
        0,
        LayerProperties {
            blend_mode: BlendMode::Multiply,
            ..doc.layers()[0].properties()
        },
    )
    .unwrap();
    let copy = doc.duplicate_layer(0, "Copy").unwrap();
    assert_eq!(doc.layers()[copy].blend_mode(), BlendMode::Multiply);
    let added = doc.add_layer("Blank").unwrap();
    assert_eq!(doc.layers()[added].blend_mode(), BlendMode::Normal);
    doc.select_layer(copy).unwrap();
    doc.import_layer(&PixelStore::new(1, 1, BLUE), "Imported")
        .unwrap();
    assert_eq!(
        doc.layers()[doc.selected_layer()].blend_mode(),
        BlendMode::Normal
    );
}

#[test]
fn stored_screen_mode_leaves_composite_tile_unchanged() {
    let mut doc = Document::from_rgba(1, 1, 96., vec![RED]).unwrap();
    doc.import_layer(&PixelStore::new(1, 1, BLUE), "Ink")
        .unwrap();
    let mut before = [Color::TRANSPARENT];
    doc.composite_tile(0, 0, &mut before).unwrap();
    assert_eq!(before, [BLUE]);
    doc.apply_layer_properties(
        1,
        LayerProperties {
            blend_mode: BlendMode::Screen,
            ..doc.layers()[1].properties()
        },
    )
    .unwrap();
    let mut after = [Color::TRANSPARENT];
    doc.composite_tile(0, 0, &mut after).unwrap();
    assert_eq!(after, before);
}
