use hoshi_core::effects::{Effect, EffectError, adjustments, defaults};
use hoshi_core::geometry::{Affine, Point};
use hoshi_core::{
    BrushTip, Color, CurveKind, Document, Error, HistoryLabel, LineCap, LineCurve, PixelStore,
    RenderOptions, SelectionArea, SelectionMode, Shape, ShapeKind, ShapeStyle, StrokeBlend,
    StrokeStyle,
};

const INK: Color = Color::rgba(20, 60, 140, 255);

fn selected() -> Document {
    let mut pixels = PixelStore::new(24, 20, Color::TRANSPARENT);
    pixels.set(9, 8, INK).unwrap();
    let mut doc = Document::from_pixels(24, 20, 96., pixels).unwrap();
    doc.add_layer("overlay").unwrap();
    doc.select_layer(0).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 6.,
            y: 6.,
            width: 8.,
            height: 4.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    doc
}

#[test]
fn transforms_only_the_outline_in_one_undo_step() {
    let pivot = Point::new(10., 8.);
    for transform in [
        Affine::translate(1., 0.),
        Affine::translate(3., 5.),
        Affine::rotate_about(pivot, 90.),
        Affine::rotate_about(pivot, 30.),
        Affine::scale_about(pivot, 2., 1.5),
    ] {
        // Move Pixels exposes the result of the private Selection::transformed.
        let mut reference = selected();
        reference.transform_pixels(transform, false).unwrap();
        let expected = reference.selection_contours();

        let mut doc = selected();
        let original = doc.selection_contours();
        let layers = doc.layers().to_vec();
        let composite = doc.try_composite(false).unwrap();
        let before = doc.undo_len();
        doc.begin_selection_drag().unwrap();
        doc.update_selection_drag_transform(Affine::translate(-100., 0.))
            .unwrap();
        assert!(doc.selection_contours().is_empty());
        assert_eq!(doc.selection_bounds(), None);
        assert!(doc.has_selection());
        doc.update_selection_drag_transform(transform).unwrap();
        assert_ne!(expected, original);
        assert_eq!(doc.selection_contours(), expected);
        assert_eq!(doc.selection_bounds(), reference.selection_bounds());
        assert_eq!(doc.live_edit_bounds(), None);
        assert_eq!(doc.live_tile_revision(0, 0), None);
        assert_eq!(doc.layers(), layers);
        assert_eq!(doc.try_composite(true).unwrap(), composite);
        assert!(!doc.has_floating());
        assert_eq!(doc.undo_len(), before);
        assert!(doc.end_selection_drag().unwrap());
        assert!(!doc.has_selection_drag());
        assert_eq!(doc.selection_contours(), expected);
        assert_eq!(doc.layers(), layers);
        assert_eq!(doc.try_composite(false).unwrap(), composite);
        assert!(!doc.has_floating());
        assert_eq!(doc.undo_len(), before + 1);
        assert_eq!(
            doc.history_step(before + 1).unwrap().label,
            HistoryLabel::MoveSelection
        );
        assert!(doc.undo().unwrap());
        assert_eq!(doc.selection_contours(), original);
        assert!(doc.redo().unwrap());
        assert_eq!(doc.selection_contours(), expected);
    }
}

#[test]
fn half_turn_about_rectangle_center_keeps_undo_depth_and_redo() {
    let mut doc = selected();
    let original = doc.selection_contours();
    doc.deselect_all().unwrap();
    assert!(doc.undo().unwrap());
    let before = doc.undo_len();

    doc.begin_selection_drag().unwrap();
    doc.update_selection_drag_transform(Affine::rotate_about(Point::new(10., 8.), 180.))
        .unwrap();
    assert!(!doc.end_selection_drag().unwrap());
    assert!(!doc.has_selection_drag());
    assert_eq!(doc.selection_contours(), original);
    assert_eq!(doc.undo_len(), before);
    assert!(doc.redo().unwrap());
    assert!(!doc.has_selection());
}

#[test]
fn empty_and_identity_previews_keep_the_selection_and_history() {
    let mut doc = selected();
    let original = doc.selection_contours();
    let generation = doc.history_generation();
    for dx in [0., 100.] {
        doc.begin_selection_drag().unwrap();
        doc.update_selection_drag_transform(Affine::translate(dx, 0.))
            .unwrap();
        assert!(!doc.end_selection_drag().unwrap());
        assert!(!doc.has_selection_drag());
        assert_eq!(doc.selection_contours(), original);
        assert_eq!(doc.history_generation(), generation);
    }
}

#[test]
fn invalid_transforms_keep_the_preview_until_cancel() {
    let mut doc = selected();
    let original = doc.selection_contours();
    let transform = Affine::translate(2., 1.);
    assert_eq!(
        doc.update_selection_drag_transform(transform),
        Err(Error::NoActiveSelectionDrag)
    );
    assert_eq!(doc.end_selection_drag(), Err(Error::NoActiveSelectionDrag));
    doc.begin_selection_drag().unwrap();
    doc.update_selection_drag_transform(transform).unwrap();
    let preview = doc.selection_contours();
    assert_ne!(preview, original);
    for invalid in [
        Affine::translate(f64::NAN, 0.),
        Affine::scale_about(Point::new(1., 1.), 0., 1.),
    ] {
        assert_eq!(
            doc.update_selection_drag_transform(invalid),
            Err(Error::InvalidShape)
        );
        assert_eq!(doc.selection_contours(), preview);
    }
    doc.cancel_selection_drag();
    assert!(!doc.has_selection_drag());
    assert_eq!(doc.selection_contours(), original);
}

#[test]
fn begin_requires_a_selection_without_live_or_floating_pixels() {
    let mut doc = Document::new(8, 8).unwrap();
    assert_eq!(doc.begin_selection_drag(), Err(Error::NoSelection));
    let mut doc = selected();
    doc.begin_pixel_drag(false).unwrap();
    assert_eq!(doc.begin_selection_drag(), Err(Error::ActivePixelDrag));
    doc.cancel_selection_drag();
    doc.update_pixel_drag(1., 0.).unwrap();
    doc.end_pixel_drag().unwrap();
    assert_eq!(doc.begin_selection_drag(), Err(Error::FloatingPixels));
    assert!(doc.has_floating());
}

#[test]
fn drag_excludes_other_edits_and_history_navigation() {
    let mut doc = selected();
    doc.begin_selection_drag().unwrap();
    let blocked = Error::ActiveSelectionDrag;
    assert_eq!(doc.begin_selection_drag(), Err(blocked));
    assert_eq!(doc.begin_pixel_drag(false), Err(blocked));
    assert_eq!(doc.move_pixels(1., 0., false), Err(blocked));
    assert_eq!(doc.finish_pixels(), Err(blocked));
    assert_eq!(doc.deselect_all(), Err(blocked));
    assert_eq!(doc.add_layer("blocked"), Err(blocked));
    assert_eq!(doc.undo(), Err(blocked));
    assert_eq!(doc.redo(), Err(blocked));
    let shape = Shape::new(ShapeKind::Rectangle, 0, 0, 4, 4, ShapeStyle::Fill(INK));
    assert_eq!(doc.begin_shape(shape), Err(blocked));
    let start = Point::new(2., 2.);
    let line = LineCurve::straight(
        start,
        Point::new(8., 8.),
        CurveKind::Straight,
        [LineCap::Flat; 2],
        2.,
        INK,
        RenderOptions::default(),
    );
    assert_eq!(doc.begin_line(line), Err(blocked));
    let style = StrokeStyle {
        tip: BrushTip::new(3., false).unwrap(),
        blend: StrokeBlend::Paint(INK),
    };
    assert_eq!(doc.begin_stroke(style, start), Err(blocked));
    let effect = &adjustments()[0] as &dyn Effect;
    assert_eq!(
        doc.begin_effect(effect, defaults(effect.schema())),
        Err(EffectError::Core(blocked))
    );
    assert!(doc.has_selection_drag());
}

fn in_budget_test_process(test: &str) -> bool {
    // Isolate the process-wide memory limit from concurrent tests.
    const CHILD: &str = "HOSHI_SELECTION_DRAG_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        return false;
    }
    true
}

#[test]
fn failed_updates_keep_the_preview_and_release_scratch() {
    if !in_budget_test_process(
        "selection_drag::failed_updates_keep_the_preview_and_release_scratch",
    ) {
        return;
    }

    let mut doc = selected();
    let baseline = hoshi_core::memory_usage();
    let budget = hoshi_core::memory_budget();
    // Both the copy and the result have four points. Clipping also
    // budgets four outline segments and four canvas segments.
    let outline = 4 * 16;
    for (dx, overlay, bounds) in [(2., 0, (8, 6, 16, 10)), (-8., 8 * 1024, (0, 6, 6, 10))] {
        doc.begin_selection_drag().unwrap();
        doc.update_selection_drag_transform(Affine::translate(1., 2.))
            .unwrap();
        let preview = doc.selection_contours();
        let used = hoshi_core::memory_usage();
        let transform = Affine::translate(dx, 0.);
        let peak = used + 2 * outline + overlay;
        for limit in [used, used + outline, peak - 1] {
            hoshi_core::configure_memory_budget(limit).unwrap();
            let result = doc.update_selection_drag_transform(transform);
            hoshi_core::configure_memory_budget(budget).unwrap();
            assert_eq!(result, Err(Error::MemoryLimit));
            assert_eq!(doc.selection_contours(), preview);
            assert_eq!(hoshi_core::memory_usage(), used);
        }
        doc.update_selection_drag_transform(transform).unwrap();
        hoshi_core::configure_memory_budget(peak).unwrap();
        doc.update_selection_drag_transform(transform).unwrap();
        hoshi_core::configure_memory_budget(budget).unwrap();
        assert_eq!(doc.selection_bounds(), Some(bounds));
        assert_eq!(hoshi_core::memory_usage(), used);
        doc.cancel_selection_drag();
        assert_eq!(hoshi_core::memory_usage(), baseline);
    }
}

#[test]
fn failed_checkpoint_keeps_the_preview_for_retry() {
    if !in_budget_test_process("selection_drag::failed_checkpoint_keeps_the_preview_for_retry") {
        return;
    }

    let mut doc = selected();
    let original = doc.selection_contours();
    let history = doc.history_steps();
    doc.begin_selection_drag().unwrap();
    doc.update_selection_drag_transform(Affine::translate(1., 2.))
        .unwrap();
    let preview = doc.selection_contours();
    let budget = hoshi_core::memory_budget();
    hoshi_core::configure_memory_budget(hoshi_core::memory_usage()).unwrap();
    let result = doc.end_selection_drag();
    hoshi_core::configure_memory_budget(budget).unwrap();
    assert_eq!(result, Err(Error::MemoryLimit));
    assert!(doc.has_selection_drag());
    assert_eq!(doc.selection_contours(), preview);
    assert_eq!(doc.history_steps(), history);
    assert!(doc.end_selection_drag().unwrap());
    assert_eq!(doc.selection_contours(), preview);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.selection_contours(), original);
}
