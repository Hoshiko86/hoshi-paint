use hoshi_core::geometry::{Affine, Point};
use hoshi_core::{
    BrushTip, Color, Document, Error, HistoryLabel, ImageTransform, MAX_LAYERS, PixelStore,
    Resampling, SelectionArea, SelectionMode, StrokeBlend, StrokeStyle, configure_memory_budget,
    memory_usage,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);
const CLEAR: Color = Color::TRANSPARENT;

fn fixture(selected: bool) -> Document {
    let mut pixels = PixelStore::new(20, 16, CLEAR);
    pixels.set(2, 3, RED).unwrap();
    pixels.set(3, 3, BLUE).unwrap();
    let mut doc = Document::from_pixels(20, 16, 96., pixels).unwrap();
    if selected {
        doc.select(
            SelectionArea::Rectangle {
                x: 2.,
                y: 3.,
                width: 2.,
                height: 1.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
    }
    doc
}

fn label(doc: &Document) -> HistoryLabel {
    doc.history_step(doc.history_position()).unwrap().label
}

#[test]
fn lifting_moves_the_selection_and_leaves_stored_pixels_until_finish() {
    let mut doc = fixture(true);
    assert!(!doc.finish_pixels().unwrap());
    let before = doc.undo_len();
    doc.move_pixels(10., 5., false).unwrap();
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(label(&doc), HistoryLabel::MovePixels);
    assert_eq!(doc.composite_pixel(2, 3, false), CLEAR);
    assert_eq!(doc.composite_pixel(12, 8, false), RED);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
    assert_eq!(doc.selection_bounds(), Some((12, 8, 14, 9)));
    assert_eq!(doc.floating_bounds(), Some((12, 8, 2, 1)));
    assert!(doc.finish_pixels().unwrap());
    assert!(!doc.has_floating());
    assert_eq!(doc.undo_len(), before + 2);
    assert_eq!(label(&doc), HistoryLabel::FinishPixels);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), CLEAR);
    assert_eq!(doc.layers()[0].pixels().get(12, 8), RED);
}

#[test]
fn moving_and_finishing_round_trip_through_disk_history() {
    let mut doc = fixture(true);
    let before = doc.history_position();
    doc.move_pixels(4., 0., false).unwrap();
    let first = doc.try_composite(false).unwrap();
    doc.move_pixels(13., 0., true).unwrap();
    let second = doc.try_composite(false).unwrap();
    assert_eq!(doc.floating_bounds(), Some((19, 3, 2, 1)));
    assert_eq!(doc.composite_pixel(19, 3, false), RED);
    assert_eq!(doc.composite_pixel(2, 3, false), CLEAR);
    doc.finish_pixels().unwrap();
    assert_eq!(doc.try_composite(false).unwrap(), second);
    for index in 0..12 {
        doc.rename_layer(0, format!("layer {index}")).unwrap();
    }
    let last = doc.history_position();
    doc.go_to_history_step(before + 2).unwrap();
    assert!(doc.has_floating());
    assert_eq!(doc.try_composite(false).unwrap(), second);
    assert_eq!(doc.selection_bounds(), Some((19, 3, 20, 4)));
    assert!(doc.undo().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), first);
    assert!(doc.undo().unwrap());
    assert!(!doc.has_floating());
    assert!(doc.redo().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), first);
    doc.go_to_history_step(last).unwrap();
    assert!(!doc.has_floating());
    assert_eq!(doc.layers()[0].pixels().get(19, 3), RED);
}

#[test]
fn zero_offset_copy_preserves_semitransparent_pixels() {
    let translucent = Color::rgba(200, 100, 50, 128);
    let mut doc = Document::new_with_background(3, 3, 96., translucent).unwrap();
    doc.begin_pixel_drag(true).unwrap();
    assert_eq!(doc.composite_pixel(1, 1, true), translucent);
    doc.end_pixel_drag().unwrap();
    assert_eq!(doc.composite_pixel(1, 1, false), translucent);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(1, 1), translucent);
}

#[test]
fn whole_layer_copy_keeps_original_and_uses_fractional_sampling() {
    let mut doc = fixture(false);
    doc.move_pixels(5.5, 0., true).unwrap();
    assert_eq!(doc.floating_bounds(), Some((5, 0, 21, 16)));
    assert_eq!(doc.composite_pixel(2, 3, false), RED);
    assert_eq!(
        doc.composite_pixel(7, 3, false),
        Color::rgba(255, 0, 0, 128)
    );
    assert_eq!(
        doc.composite_pixel(8, 3, false),
        Color::rgba(128, 0, 128, 255)
    );
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
}

fn stroke(doc: &mut Document) -> Result<(), Error> {
    let style = StrokeStyle {
        tip: BrushTip::DEFAULT,
        blend: StrokeBlend::Paint(RED),
    };
    doc.begin_stroke(style, Point::new(12.5, 8.5))?;
    doc.commit_stroke()?;
    Ok(())
}

#[test]
fn brush_layer_and_image_commands_finish_floating_pixels_first() {
    type Edit = fn(&mut Document) -> Result<(), Error>;
    let edits: [(Edit, HistoryLabel); 3] = [
        (stroke, HistoryLabel::Brush),
        (|doc| doc.add_layer("top").map(drop), HistoryLabel::AddLayer),
        (
            |doc| doc.transform_image(ImageTransform::Rotate180),
            HistoryLabel::Rotate180,
        ),
    ];
    for (edit, expected) in edits {
        let mut doc = fixture(true);
        doc.move_pixels(10., 5., false).unwrap();
        let position = doc.history_position();
        edit(&mut doc).unwrap();
        assert!(!doc.has_floating());
        assert_eq!(
            doc.history_step(position + 1).unwrap().label,
            HistoryLabel::FinishPixels
        );
        assert_eq!(label(&doc), expected);
    }
}

#[test]
fn failed_finish_leaves_pixels_selection_and_history_unchanged() {
    const CHILD: &str = "HOSHI_FLOATING_FINISH_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "floating::failed_finish_leaves_pixels_selection_and_history_unchanged",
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
    let mut doc = fixture(true);
    doc.move_pixels(10., 5., false).unwrap();
    let before = doc.try_composite(false).unwrap();
    let bounds = doc.selection_bounds();
    let position = doc.history_position();
    let budget = hoshi_core::memory_budget();
    configure_memory_budget(memory_usage()).unwrap();
    let result = doc.rename_layer(0, "must not run");
    let paste = doc.paste_pixels(&PixelStore::new(1, 1, RED), (0, 0));
    configure_memory_budget(budget).unwrap();
    assert_eq!(paste, Err(Error::MemoryLimit));
    assert_eq!(result, Err(Error::MemoryLimit));
    assert!(doc.has_floating());
    assert_eq!(doc.try_composite(false).unwrap(), before);
    assert_eq!(doc.selection_bounds(), bounds);
    assert_eq!(doc.history_position(), position);
    assert_eq!(doc.layers()[0].name(), "Background");
}

#[test]
fn live_drag_previews_cancels_and_commits_once() {
    let mut doc = fixture(true);
    let position = doc.history_position();
    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag(4., 0.).unwrap();
    assert_eq!(doc.composite_pixel(6, 3, true), RED);
    assert_eq!(doc.composite_pixel(6, 3, false), CLEAR);
    assert_eq!(doc.history_position(), position);
    assert_eq!(doc.move_pixels(3., 0., false), Err(Error::ActivePixelDrag));
    assert_eq!(doc.finish_pixels(), Err(Error::ActivePixelDrag));
    doc.cancel_pixel_drag();
    assert_eq!(doc.composite_pixel(2, 3, true), RED);
    assert!(!doc.has_floating());
    doc.begin_pixel_drag(true).unwrap();
    doc.update_pixel_drag(6., 0.).unwrap();
    doc.update_pixel_drag(8., 0.).unwrap();
    doc.end_pixel_drag().unwrap();
    assert_eq!(doc.history_position(), position + 1);
    assert_eq!(doc.composite_pixel(10, 3, false), RED);
    assert_eq!(doc.composite_pixel(2, 3, false), RED);
}

#[test]
fn save_serializes_the_finished_pixels_without_modifying_the_document() {
    let mut doc = fixture(true);
    doc.move_pixels(-1.5, -2., false).unwrap();
    let position = doc.history_position();
    let bounds = doc.floating_bounds();
    let loaded = Document::decode_project(&doc.encode_project().unwrap()).unwrap();
    assert!(!loaded.has_floating());
    assert!(!loaded.has_selection());
    assert!(doc.has_floating());
    assert_eq!(doc.floating_bounds(), bounds);
    assert_eq!(doc.history_position(), position);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
    let flattened = doc.flattened_pixels(None).unwrap();
    let composite = doc.try_composite(false).unwrap();
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.snapshot(), loaded.snapshot());
    assert_eq!(flattened.try_to_vec().unwrap(), composite);
}

#[test]
fn an_interior_cut_reports_transparency_for_export_with_opaque_corners() {
    let mut doc = Document::new_with_background(20, 16, 96., RED).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 2.,
            y: 3.,
            width: 2.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    assert!(!doc.has_transparency());
    doc.move_pixels(10., 5., false).unwrap();
    assert!(doc.has_transparency());
    assert_eq!(doc.composite_pixel(0, 0, false), RED);
    let flattened = doc.flattened_pixels(None).unwrap();
    assert_eq!(flattened.get(2, 3), CLEAR);
    assert_eq!(flattened.get(12, 8), RED);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels(), &flattened);
}

#[test]
fn cut_can_move_off_canvas_and_return_with_the_lifted_pixels_intact() {
    let mut doc = fixture(false);
    doc.move_pixels(-23., 0., false).unwrap();
    assert_eq!(doc.floating_bounds(), Some((-23, 0, 20, 16)));
    assert!(!doc.has_selection());
    assert_eq!(doc.composite_pixel(2, 3, false), CLEAR);
    doc.move_pixels(26., 1., false).unwrap();
    assert_eq!(
        doc.move_pixels(f64::NAN, 0., false),
        Err(Error::InvalidShape)
    );
    assert_eq!(doc.composite_pixel(5, 4, false), RED);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(5, 4), RED);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), CLEAR);
}

#[test]
fn nearest_scale_expands_each_source_pixel_and_cuts_the_origin() {
    let mut doc = fixture(true);
    doc.set_pixel_resampling(Resampling::Nearest);
    let scale = Affine::scale_about(Point::new(3., 3.5), 2., 2.).then(&Affine::translate(5., 4.5));
    doc.transform_pixels(scale, false).unwrap();
    assert_eq!(doc.floating_bounds(), Some((6, 7, 4, 2)));
    for y in 7..9 {
        for (x, expected) in (6..10).zip([RED, RED, BLUE, BLUE]) {
            assert_eq!(doc.composite_pixel(x, y, false), expected);
        }
    }
    assert_eq!(doc.composite_pixel(2, 3, false), CLEAR);
    assert_eq!(doc.composite_pixel(3, 3, false), CLEAR);
    let preview = doc.try_composite(false).unwrap();
    doc.finish_pixels().unwrap();
    assert_eq!(doc.try_composite(false).unwrap(), preview);
}

#[test]
fn nearest_quarter_turns_use_original_pixels() {
    let mut doc = fixture(true);
    let original = doc.try_composite(false).unwrap();
    doc.set_pixel_resampling(Resampling::Nearest);
    let quarter = Affine::rotate_about(Point::new(3., 3.), 90.);
    doc.transform_pixels(quarter, false).unwrap();
    assert_eq!(doc.floating_bounds(), Some((2, 2, 1, 2)));
    assert_eq!(doc.composite_pixel(2, 2, false), RED);
    assert_eq!(doc.composite_pixel(2, 3, false), BLUE);
    assert_eq!(doc.composite_pixel(3, 3, false), CLEAR);
    for _ in 0..3 {
        doc.transform_pixels(quarter, false).unwrap();
    }
    doc.finish_pixels().unwrap();
    assert_eq!(doc.try_composite(false).unwrap(), original);
}

#[test]
fn bicubic_rotation_is_clipped_and_finishes_like_the_preview() {
    let pivot = Point::new(3., 3.5);
    let rotate = Affine::rotate_about(pivot, 30.);
    let mut doc = fixture(true);
    doc.transform_pixels(rotate, true).unwrap();
    let (left, top, right, bottom) = doc.selection_bounds().unwrap();
    let original = fixture(true);
    for y in 0..doc.height() {
        for x in 0..doc.width() {
            if !(left..right).contains(&x) || !(top..bottom).contains(&y) {
                assert_eq!(
                    doc.composite_pixel(x, y, false),
                    original.composite_pixel(x, y, false)
                );
            }
        }
    }
    let preview = doc.try_composite(false).unwrap();
    assert_ne!(preview, original.try_composite(false).unwrap());
    doc.finish_pixels().unwrap();
    assert_eq!(doc.try_composite(false).unwrap(), preview);

    let mut doc = fixture(true);
    doc.transform_pixels(rotate, false).unwrap();
    doc.transform_pixels(Affine::rotate_about(pivot, -30.), false)
        .unwrap();
    for (actual, expected) in doc
        .try_composite(false)
        .unwrap()
        .into_iter()
        .zip(original.try_composite(false).unwrap())
    {
        assert!(actual.r.abs_diff(expected.r) <= 1);
        assert!(actual.g.abs_diff(expected.g) <= 1);
        assert!(actual.b.abs_diff(expected.b) <= 1);
        assert!(actual.a.abs_diff(expected.a) <= 1);
    }
}

#[test]
fn affine_drag_commits_once_and_restores_from_disk_history() {
    let mut doc = fixture(true);
    let before = doc.history_position();
    let rotate = Affine::rotate_about(Point::new(3., 3.5), 30.);
    let scale = Affine::scale_about(Point::new(3., 3.5), 3., 2.);
    doc.transform_pixels(rotate, false).unwrap();
    let rotated = doc.try_composite(false).unwrap();
    assert_eq!(label(&doc), HistoryLabel::MovePixels);
    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag_transform(Affine::translate(5., 5.))
        .unwrap();
    doc.update_pixel_drag_transform(scale).unwrap();
    let preview = doc.try_composite(true).unwrap();
    assert_ne!(preview, rotated);
    assert_eq!(doc.history_position(), before + 1);
    doc.end_pixel_drag().unwrap();
    let bounds = doc.floating_bounds();
    assert_eq!(doc.history_position(), before + 2);
    assert_eq!(label(&doc), HistoryLabel::MovePixels);
    assert_eq!(doc.try_composite(false).unwrap(), preview);

    doc.finish_pixels().unwrap();
    for index in 0..12 {
        doc.rename_layer(0, format!("layer {index}")).unwrap();
    }
    doc.go_to_history_step(before + 2).unwrap();
    assert_eq!(doc.floating_bounds(), bounds);
    assert_eq!(doc.try_composite(false).unwrap(), preview);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), rotated);
    assert!(doc.undo().unwrap());
    assert!(!doc.has_floating());
}

#[test]
fn invalid_transforms_preserve_committed_and_live_placement() {
    let mut doc = fixture(true);
    let rotate = Affine::rotate_about(Point::new(3., 3.5), 30.);
    doc.transform_pixels(rotate, false).unwrap();
    let position = doc.history_position();
    let committed = doc.try_composite(false).unwrap();
    let invalid = [
        Affine::scale(0., 2.),
        Affine::scale(f64::EPSILON, 1.),
        Affine::translate(f64::INFINITY, 0.),
    ];
    for transform in invalid {
        assert_eq!(
            doc.transform_pixels(transform, false),
            Err(Error::InvalidShape)
        );
        assert_eq!(doc.try_composite(false).unwrap(), committed);
    }
    assert_eq!(doc.history_position(), position);
    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag_transform(rotate).unwrap();
    let preview = doc.try_composite(true).unwrap();
    assert_ne!(preview, committed);
    for transform in invalid {
        assert_eq!(
            doc.update_pixel_drag_transform(transform),
            Err(Error::InvalidShape)
        );
        assert_eq!(doc.try_composite(true).unwrap(), preview);
    }
    doc.cancel_pixel_drag();
    assert_eq!(doc.history_position(), position);
}

#[test]
fn failed_affine_placement_preserves_the_current_transform() {
    const CHILD: &str = "HOSHI_FLOATING_PLACEMENT_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "floating::failed_affine_placement_preserves_the_current_transform",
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
    let mut doc = fixture(true);
    doc.move_pixels(5., 4., false).unwrap();
    let before = doc.try_composite(false).unwrap();
    let bounds = doc.floating_bounds();
    let position = doc.history_position();
    let budget = hoshi_core::memory_budget();
    configure_memory_budget(memory_usage()).unwrap();
    let result = doc.transform_pixels(Affine::rotate_about(Point::new(8., 7.5), 30.), false);
    configure_memory_budget(budget).unwrap();
    assert_eq!(result, Err(Error::MemoryLimit));
    assert_eq!(doc.try_composite(false).unwrap(), before);
    assert_eq!(doc.floating_bounds(), bounds);
    assert_eq!(doc.history_position(), position);
}

#[test]
fn pixel_resampling_changes_preview_without_a_history_entry() {
    let mut doc = fixture(false);
    let transform = Affine::scale_about(Point::new(3., 3.5), 3., 3.)
        .then(&Affine::rotate_about(Point::new(3., 3.5), 30.));
    doc.transform_pixels(transform, false).unwrap();
    assert_eq!(doc.pixel_resampling(), Resampling::Bicubic);
    let position = doc.history_position();
    let bicubic = doc.try_composite(false).unwrap();
    doc.set_pixel_resampling(Resampling::Bilinear);
    let bilinear = doc.try_composite(false).unwrap();
    assert_ne!(bilinear, bicubic);
    doc.set_pixel_resampling(Resampling::Nearest);
    let nearest = doc.try_composite(false).unwrap();
    assert_ne!(nearest, bilinear);
    doc.set_pixel_resampling(Resampling::Lanczos);
    assert_eq!(doc.try_composite(false).unwrap(), bicubic);
    assert_eq!(doc.history_position(), position);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.pixel_resampling(), Resampling::Lanczos);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), bicubic);
}

#[test]
fn saving_a_rotated_floating_layer_uses_nearest_preview() {
    let mut doc = fixture(true);
    doc.transform_pixels(Affine::rotate_about(Point::new(3., 3.5), 30.), false)
        .unwrap();
    let bicubic = doc.try_composite(false).unwrap();
    doc.set_pixel_resampling(Resampling::Nearest);
    let nearest = doc.try_composite(false).unwrap();
    assert_ne!(nearest, bicubic);
    let loaded = Document::decode_project(&doc.encode_project().unwrap()).unwrap();
    assert!(!loaded.has_floating());
    assert_eq!(loaded.pixel_resampling(), Resampling::Bicubic);
    assert_eq!(loaded.try_composite(false).unwrap(), nearest);
    assert_eq!(
        doc.flattened_pixels(None).unwrap().try_to_vec().unwrap(),
        nearest
    );
}

#[test]
fn finish_writes_exactly_the_preview_across_the_layer() {
    let pivot = Point::new(3., 3.5);
    for transform in [
        Affine::translate(5., 2.),
        Affine::translate(4.25, 2.5),
        Affine::rotate_about(pivot, 90.).then(&Affine::translate(6., 4.)),
        Affine::rotate_about(pivot, 30.).then(&Affine::translate(6., 4.)),
        Affine::scale(2., 2.).then(&Affine::translate(13., 9.)),
    ] {
        let mut pixels = PixelStore::new(20, 16, CLEAR);
        pixels.set(2, 3, RED).unwrap();
        pixels.set(3, 3, BLUE).unwrap();
        pixels.set(4, 3, BLUE).unwrap();
        pixels.set(19, 15, RED).unwrap();
        let mut doc = Document::from_pixels(20, 16, 96., pixels).unwrap();
        doc.select(
            SelectionArea::Rectangle {
                x: 2.,
                y: 3.,
                width: 2.,
                height: 1.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        doc.set_pixel_resampling(Resampling::Bilinear);
        doc.transform_pixels(transform, false).unwrap();
        // Property: committing must preserve the single-layer preview, even
        // outside the write rectangles. All destinations miss the original.
        let preview = doc.try_composite(false).unwrap();
        assert!(preview.iter().filter(|pixel| pixel.a > 0).count() > 2);
        assert!(doc.finish_pixels().unwrap());
        let pixels = doc.layers()[0].pixels();
        assert_eq!(pixels.get(4, 3), BLUE);
        for y in 0..16 {
            for x in 0..20 {
                let expected = if y == 3 && (2..4).contains(&x) {
                    CLEAR
                } else {
                    preview[(y * 20 + x) as usize]
                };
                assert_eq!(pixels.get(x, y), expected, "{transform:?} at {x},{y}");
            }
        }
    }
}

#[test]
fn bilinear_double_scale_weights_rgb_by_alpha() {
    let mut pixels = PixelStore::new(4, 4, CLEAR);
    for (x, y, r, g, b, a) in [
        (0, 0, 0, 0, 210, 60),
        (1, 0, 210, 0, 0, 180),
        (0, 1, 0, 200, 210, 60),
        (1, 1, 210, 200, 0, 180),
    ] {
        pixels.set(x, y, Color::rgba(r, g, b, a)).unwrap();
    }
    let mut doc = Document::from_pixels(4, 4, 96., pixels).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 0.,
            y: 0.,
            width: 2.,
            height: 2.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    doc.set_pixel_resampling(Resampling::Bilinear);
    doc.transform_pixels(Affine::scale(2., 2.), false).unwrap();
    assert!(doc.finish_pixels().unwrap());
    // Hand calculation: edge samples clamp, interior fractions are 1/4
    // and 3/4. Right column has triple alpha, so its RGB shares are
    // 3/(3+3) and 9/(1+9). Green varies only vertically.
    for (y, g) in [0, 50, 150, 200].into_iter().enumerate() {
        for (x, (r, a)) in [(0, 60), (105, 90), (189, 150), (210, 180)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                doc.layers()[0].pixels().get(x as u32, y as u32),
                Color::rgba(r, g, 210 - r, a)
            );
        }
    }
}

#[test]
fn floating_frame_tracks_live_and_committed_placement_until_finish() {
    let mut doc = fixture(true);
    // The original 2 by 1 frame starts at (2,3). Drag partly off canvas.
    let frame = |x, y| Some(Affine::scale(2., 1.).then(&Affine::translate(x, y)));
    assert_eq!(doc.floating_frame(), None);
    doc.begin_pixel_drag(false).unwrap();
    assert_eq!(doc.floating_frame(), frame(2., 3.));
    doc.update_pixel_drag(-3., 4.5).unwrap();
    assert_eq!(doc.floating_frame(), frame(-1., 7.5));
    doc.end_pixel_drag().unwrap();
    assert_eq!(doc.floating_frame(), frame(-1., 7.5));
    doc.finish_pixels().unwrap();
    assert_eq!(doc.floating_frame(), None);
}

#[test]
fn snapshot_equality_includes_each_floating_field() {
    use hoshi_core::TILE_SIZE;
    let snapshot = |layer, background, x, dx, copy| {
        let width = TILE_SIZE + 1;
        let mut pixels = PixelStore::new(width, 1, background);
        for i in 0..width {
            pixels.set(i, 0, RED).unwrap();
        }
        let mut doc = Document::from_pixels(width, 1, 96., pixels).unwrap();
        doc.duplicate_layer(0, "duplicate").unwrap();
        doc.select_layer(layer).unwrap();
        doc.select(
            SelectionArea::Rectangle {
                x,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        doc.move_pixels(dx, 0., copy).unwrap();
        doc.snapshot()
    };
    // Equal red layers isolate floating state. Only the first tile is
    // lifted, so the source's second tile reads its storage background.
    let base = snapshot(0, CLEAR, 0., 2., false);
    assert_eq!(base, snapshot(0, CLEAR, 0., 2., false));
    assert_ne!(base, snapshot(1, CLEAR, 0., 2., false));
    assert_ne!(base, snapshot(0, BLUE, 0., 2., false));
    assert_ne!(base, snapshot(0, CLEAR, 1., 2., false));
    assert_ne!(base, snapshot(0, CLEAR, 0., 3., false));
    assert_ne!(base, snapshot(0, CLEAR, 0., 2., true));
}

#[test]
fn paste_selects_the_offset_rectangle_and_round_trips_before_finish() {
    let mut doc = fixture(false);
    let before = doc.snapshot();
    let mut image = PixelStore::new(2, 2, CLEAR);
    image.set(1, 0, RED).unwrap();
    image.set(0, 1, BLUE).unwrap();
    doc.paste_pixels(&image, (2, 3)).unwrap();
    assert_eq!(label(&doc), HistoryLabel::Paste);
    assert_eq!(doc.selection_bounds(), Some((2, 3, 4, 5)));
    assert_eq!(doc.floating_bounds(), Some((2, 3, 2, 2)));
    assert_eq!(doc.layers()[0].pixels().get(3, 3), BLUE);
    assert_eq!(doc.composite_pixel(3, 3, false), RED);
    assert_eq!(doc.composite_pixel(2, 4, false), BLUE);
    let pasted = doc.snapshot();
    assert!(doc.undo().unwrap());
    assert_eq!(doc.snapshot(), before);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.snapshot(), pasted);
    assert_eq!(doc.composite_pixel(3, 3, false), RED);
    assert!(doc.finish_pixels().unwrap());
    let layer = doc.layers()[0].pixels();
    assert_eq!(layer.get(2, 3), RED);
    assert_eq!(layer.get(3, 3), RED);
    assert_eq!(layer.get(2, 4), BLUE);
}

#[test]
fn paste_finishes_previous_placement_in_the_same_step() {
    let mut doc = fixture(true);
    doc.move_pixels(10., 5., false).unwrap();
    let before = doc.snapshot();
    let position = doc.history_position();
    doc.paste_pixels(&PixelStore::new(1, 1, BLUE), (19, 15))
        .unwrap();
    assert_eq!(doc.history_position(), position + 1);
    assert_eq!(doc.layers()[0].pixels().get(12, 8), RED);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), CLEAR);
    assert_eq!(doc.composite_pixel(19, 15, false), BLUE);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.snapshot(), before);
}

#[test]
fn paste_into_new_layer_inserts_above_selection_and_undo_removes_both() {
    let mut doc = fixture(false);
    doc.add_layer("top").unwrap();
    doc.select_layer(0).unwrap();
    let before = doc.snapshot();
    let position = doc.history_position();
    doc.paste_into_new_layer(&PixelStore::new(1, 1, BLUE), (2, 3), "middle")
        .unwrap();
    assert_eq!(doc.history_position(), position + 1);
    assert_eq!(label(&doc), HistoryLabel::PasteIntoNewLayer);
    assert_eq!(doc.layers().len(), 3);
    assert_eq!(doc.selected_layer(), 1);
    assert_eq!(doc.layers()[1].name(), "middle");
    assert_eq!(doc.layers()[2].name(), "top");
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
    assert_eq!(doc.layers()[1].pixels().get(2, 3), CLEAR);
    assert_eq!(doc.floating_bounds(), Some((2, 3, 1, 1)));
    assert_eq!(doc.composite_pixel(2, 3, false), BLUE);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.snapshot(), before);
    assert_eq!(doc.selected_layer(), 0);
    assert!(doc.redo().unwrap());
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[1].pixels().get(2, 3), BLUE);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), RED);
}

#[test]
fn paste_into_new_layer_finishes_previous_pixels_in_the_same_step() {
    let mut doc = fixture(true);
    doc.move_pixels(10., 5., false).unwrap();
    let before = doc.snapshot();
    let image = PixelStore::new(1, 1, BLUE);
    assert_eq!(
        doc.paste_into_new_layer(&image, (0, 0), " "),
        Err(Error::InvalidLayerName)
    );
    assert_eq!(doc.snapshot(), before);
    doc.paste_into_new_layer(&image, (0, 0), "new").unwrap();
    assert_eq!(doc.layers()[0].pixels().get(12, 8), RED);
    assert_eq!(doc.layers()[0].pixels().get(2, 3), CLEAR);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.snapshot(), before);
}

#[test]
fn paste_at_layer_limit_preserves_document_and_history() {
    // Repeat a single V3 layer record to avoid building MAX_LAYERS undo entries.
    let project = Document::new(1, 1).unwrap().encode_project().unwrap();
    let mut bytes = project[..28].to_vec();
    bytes.extend_from_slice(&u32::try_from(MAX_LAYERS).unwrap().to_le_bytes());
    bytes.extend_from_slice(&project[32..39]);
    bytes.extend_from_slice(&project[39..project.len() - 4].repeat(MAX_LAYERS));
    bytes.extend_from_slice(&crc32fast::hash(&bytes).to_le_bytes());
    let mut doc = Document::decode_project(&bytes).unwrap();
    let before = doc.snapshot();
    let history = doc.history_len();
    assert_eq!(
        doc.paste_into_new_layer(&PixelStore::new(1, 1, BLUE), (0, 0), "new"),
        Err(Error::LayerLimit)
    );
    assert_eq!(doc.snapshot(), before);
    assert_eq!(doc.selected_layer(), 0);
    assert_eq!(doc.history_len(), history);
}

#[test]
fn rejected_pastes_preserve_floating_pixels_history_and_live_drag() {
    let mut doc = fixture(true);
    doc.move_pixels(10., 5., false).unwrap();
    let before = doc.snapshot();
    let position = doc.history_position();
    for (width, height, at, error) in [
        (0, 1, (0, 0), Error::InvalidDimensions),
        (1, 0, (0, 0), Error::InvalidDimensions),
        (
            21,
            1,
            (0, 0),
            Error::PasteTooLarge {
                width: 21,
                height: 1,
            },
        ),
        (
            1,
            17,
            (0, 0),
            Error::PasteTooLarge {
                width: 1,
                height: 17,
            },
        ),
        (2, 1, (19, 0), Error::InvalidDimensions),
        (1, 1, (0, u32::MAX), Error::InvalidDimensions),
    ] {
        let image = PixelStore::new(width, height, RED);
        assert_eq!(doc.paste_pixels(&image, at), Err(error));
        assert_eq!(doc.paste_into_new_layer(&image, at, "new"), Err(error));
        assert_eq!(doc.snapshot(), before);
        assert_eq!(doc.history_position(), position);
    }
    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag(1., 2.).unwrap();
    assert_eq!(
        doc.paste_pixels(&PixelStore::new(1, 1, RED), (0, 0)),
        Err(Error::ActivePixelDrag)
    );
    assert_eq!(
        doc.paste_into_new_layer(&PixelStore::new(1, 1, RED), (0, 0), "new"),
        Err(Error::ActivePixelDrag)
    );
    assert_eq!(doc.composite_pixel(13, 10, true), RED);
    doc.cancel_pixel_drag();
    assert_eq!(doc.snapshot(), before);
    assert_eq!(doc.history_position(), position);
}

#[test]
fn translucent_paste_still_blends_after_moving_back_to_its_origin() {
    let ink = Color::rgba(200, 100, 50, 128);
    let mut doc = Document::new_with_background(3, 3, 96., ink).unwrap();
    doc.paste_pixels(&PixelStore::new(3, 3, ink), (0, 0))
        .unwrap();
    doc.move_pixels(1., 0., false).unwrap();
    assert_eq!(doc.composite_pixel(0, 0, false), ink);
    doc.move_pixels(-1., 0., false).unwrap();
    assert!(doc.undo().unwrap());
    assert!(doc.redo().unwrap());
    let blended = Color::rgba(200, 100, 50, 192);
    assert_eq!(doc.composite_pixel(0, 0, false), blended);
    doc.finish_pixels().unwrap();
    assert_eq!(doc.layers()[0].pixels().get(0, 0), blended);
}

#[test]
fn one_pixel_paste_fits_on_maximum_sparse_canvas() {
    let size = hoshi_core::MAX_DIMENSION;
    let mut doc = Document::new_with_background(size, size, 96., CLEAR).unwrap();
    let edge = size - 1;
    doc.paste_pixels(&PixelStore::new(1, 1, RED), (edge, edge))
        .unwrap();
    assert_eq!(
        doc.floating_bounds(),
        Some((i64::from(edge), i64::from(edge), 1, 1))
    );
    assert_eq!(doc.composite_pixel(edge, edge, false), RED);
}

const BLACK: Color = Color::rgba(0, 0, 0, 255);
const WHITE: Color = Color::rgba(255, 255, 255, 255);

fn stripes(size: u32) -> Document {
    let mut pixels = PixelStore::new(size, size, WHITE);
    for y in 0..size {
        for x in (0..size).step_by(2) {
            pixels.set(x, y, BLACK).unwrap();
        }
    }
    Document::from_pixels(size, size, 96., pixels).unwrap()
}

#[test]
fn shrinking_stripes_averages_linear_light_at_each_level() {
    let mut doc = stripes(256);
    for size in [128, 64] {
        doc.transform_pixels(Affine::scale(0.5, 0.5), false)
            .unwrap();
        for y in 0..size {
            for x in 0..size {
                let pixel = doc.composite_pixel(x, y, false);
                assert_eq!(pixel.a, 255);
                assert!(
                    [pixel.r, pixel.g, pixel.b]
                        .into_iter()
                        .all(|v| v.abs_diff(188) <= 3),
                    "{x},{y} {pixel:?}"
                );
            }
        }
    }
}

#[test]
fn one_pixel_diagonal_survives_shrinking_to_twenty_percent() {
    use hoshi_core::{CurveKind, LineCap, LineCurve, RenderOptions};
    let mut doc = Document::new_with_background(240, 240, 96., WHITE).unwrap();
    doc.begin_line(LineCurve::straight(
        Point::new(0., 0.),
        Point::new(240., 240.),
        CurveKind::Straight,
        [LineCap::Flat; 2],
        1.,
        BLACK,
        RenderOptions::default(),
    ))
    .unwrap();
    doc.commit_line().unwrap();
    doc.transform_pixels(Affine::scale(0.2, 0.2), false)
        .unwrap();
    for y in 0..48 {
        let darkest = (0..48)
            .map(|x| doc.composite_pixel(x, y, false).r)
            .min()
            .unwrap();
        assert!(darkest < 230, "row {y}: {darkest}");
    }
}

#[test]
fn nearest_half_scale_and_integer_move_keep_exact_stripes() {
    let mut doc = stripes(256);
    doc.move_pixels(2., 0., false).unwrap();
    for x in 2..256 {
        assert_eq!(
            doc.composite_pixel(x, 0, false),
            if x % 2 == 0 { BLACK } else { WHITE }
        );
    }
    doc.set_pixel_resampling(Resampling::Nearest);
    doc.transform_pixels(Affine::scale(0.5, 0.5), false)
        .unwrap();
    doc.finish_pixels().unwrap();
    for y in 0..128 {
        for x in 1..129 {
            assert_eq!(doc.layers()[0].pixels().get(x, y), WHITE);
        }
    }
}

#[test]
fn rotated_shrink_commits_the_sparse_preview() {
    let mut pixels = PixelStore::new(384, 384, CLEAR);
    for y in 0..128 {
        pixels.set(127, y, RED).unwrap();
        pixels.set(125, y, BLUE).unwrap();
    }
    let mut doc = Document::from_pixels(384, 384, 96., pixels).unwrap();
    let center = Point::new(192., 192.);
    doc.begin_pixel_drag(false).unwrap();
    doc.update_pixel_drag_transform(
        Affine::scale_about(center, 0.37, 0.37).then(&Affine::rotate_about(center, 30.)),
    )
    .unwrap();
    let preview = doc.try_composite(true).unwrap();
    assert!(preview.iter().any(|p| p.a > 0));
    doc.end_pixel_drag().unwrap();
    doc.finish_pixels().unwrap();
    assert_eq!(doc.try_composite(false).unwrap(), preview);
}

#[test]
fn quarter_scale_falls_back_when_only_the_output_tile_fits() {
    const CHILD: &str = "HOSHI_FLOATING_MIP_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "floating::quarter_scale_falls_back_when_only_the_output_tile_fits",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let mut doc = stripes(512);
    doc.transform_pixels(Affine::scale(0.25, 0.25), false)
        .unwrap();
    let used = memory_usage();
    // Reserve one output tile and history scratch, less than the 320 KiB first mip.
    configure_memory_budget(used + 256 * 1024).unwrap();
    let preview = doc.composite_pixel(10, 10, false);
    assert_eq!(preview, Color::rgba(128, 128, 128, 255));
    assert_eq!(memory_usage(), used);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(10, 10), preview);
}

#[test]
fn bilinear_uses_the_larger_inverse_axis_and_blends_levels() {
    let mut doc = stripes(256);
    doc.set_pixel_resampling(Resampling::Bilinear);
    doc.transform_pixels(Affine::scale(4. / 7., 1.), false)
        .unwrap();
    // At source x = 0.875 the original gives 96. The first mip gives
    // 188, with a blend weight of 0.75 for the 1.75-pixel footprint.
    assert_eq!(
        doc.composite_pixel(0, 5, false),
        Color::rgba(165, 165, 165, 255)
    );
}

#[test]
fn mip_ignores_unselected_colors_and_weights_rgb_by_alpha() {
    let mut pixels = PixelStore::new(8, 8, WHITE);
    for x in 1..3 {
        pixels.set(x, 0, RED).unwrap();
        pixels.set(x, 1, Color::rgba(0, 0, 255, 85)).unwrap();
    }
    let mut doc = Document::from_pixels(8, 8, 96., pixels).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 1.,
            y: 0.,
            width: 2.,
            height: 2.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    doc.transform_pixels(
        Affine::scale(0.5, 0.5).then(&Affine::translate(0.5, 0.)),
        false,
    )
    .unwrap();
    assert_eq!(
        doc.composite_pixel(1, 0, false),
        Color::rgba(225, 0, 137, 170)
    );
}

#[test]
fn bicubic_quarter_turn_and_enlargement_preserve_source_centers() {
    let mut doc = fixture(false);
    doc.transform_pixels(Affine::rotate_about(Point::new(3., 3.), 90.), false)
        .unwrap();
    assert_eq!(doc.composite_pixel(2, 2, false), RED);
    assert_eq!(doc.composite_pixel(2, 3, false), BLUE);
    doc.transform_pixels(Affine::scale(3., 3.), false).unwrap();
    assert_eq!(doc.composite_pixel(7, 7, false), RED);
    assert_eq!(doc.composite_pixel(7, 10, false), BLUE);
}

#[test]
#[ignore = "release timing for issue #1156"]
fn select_all_drag_timing() {
    let mut doc = Document::new_with_background(2048, 2048, 96., RED).unwrap();
    doc.select_all().unwrap();
    doc.begin_pixel_drag(false).unwrap();
    let mut times = Vec::with_capacity(20);
    for step in 1..=20 {
        let start = std::time::Instant::now();
        doc.update_pixel_drag(3.4 * f64::from(step), 2.1 * f64::from(step))
            .unwrap();
        times.push(start.elapsed());
    }
    eprintln!("step times: {times:?}");
    times.sort_unstable();
    eprintln!("p50: {:?}", (times[9] + times[10]) / 2);
}
