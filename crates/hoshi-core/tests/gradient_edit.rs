use hoshi_core::{
    Color, CurveKind, Document, Error, Gradient, GradientKind, GradientMode, GradientRepeat,
    HistoryLabel, ImageTransform, LineCap, LineCurve, PixelStore, RenderOptions, SelectionArea,
    SelectionMode, TILE_SIZE, configure_memory_budget,
    geometry::{Frame, Point},
    memory_budget, memory_usage,
};

const INK: Color = Color::rgba(16, 90, 150, 255);
const GRADIENT: Gradient = Gradient {
    start: Point::new(0., 0.),
    end: Point::new(260., 175.),
    kind: GradientKind::Linear,
    repeat: GradientRepeat::None,
    mode: GradientMode::Color,
    colors: [Color::rgba(200, 40, 60, 110), Color::rgba(40, 180, 75, 232)],
};

fn mixed() -> Document {
    let mut pixels = PixelStore::new(300, 300, INK);
    for y in 0..300 {
        for x in (y % 2..300).step_by(2) {
            pixels.set(x, y, Color::rgba(75, 39, 118, 93)).unwrap();
        }
    }
    Document::from_pixels(300, 300, 96., pixels).unwrap()
}

fn rectangle(x: f64, y: f64) -> SelectionArea<'static> {
    SelectionArea::Rectangle {
        x,
        y,
        width: 8.,
        height: 8.,
    }
}

#[test]
fn preview_matches_commit_and_history_bytes_with_and_without_fractional_coverage() {
    for clipped in [false, true] {
        let mut doc = mixed();
        if clipped {
            doc.select(
                SelectionArea::Ellipse(Frame {
                    center: Point::new(150., 150.5),
                    width: 240.,
                    height: 240.,
                    angle_degrees: 0.,
                    flip_horizontal: false,
                    flip_vertical: false,
                }),
                SelectionMode::Replace,
            )
            .unwrap();
        }
        let before = doc.layers()[0].pixels().to_vec();
        let steps = doc.undo_len();
        doc.begin_gradient(GRADIENT).unwrap();
        let mut preview = Vec::new();
        for y in 0..300 {
            for x in 0..300 {
                preview.push(doc.composite_pixel(x, y, true));
            }
        }
        // The top edge bisects the center column's pixel.
        let stored = doc.layers()[0].pixels().get(150, 30);
        let coverage = if clipped { 128. / 255. } else { 1. };
        assert_eq!(
            doc.composite_pixel(150, 30, true),
            GRADIENT.render_pixel(150, 30, stored, coverage)
        );
        assert!(doc.commit_gradient().unwrap());
        assert_eq!(doc.active_gradient(), None);
        assert_eq!(doc.undo_len(), steps + 1);
        assert_eq!(
            doc.history_step(steps + 1).unwrap().label,
            HistoryLabel::Gradient
        );
        assert_eq!(doc.layers()[0].pixels().to_vec(), preview);
        assert!(doc.undo().unwrap());
        assert_eq!(doc.layers()[0].pixels().to_vec(), before);
        assert!(doc.redo().unwrap());
        assert_eq!(doc.layers()[0].pixels().to_vec(), preview);
    }
}

#[test]
fn adjust_invalidates_only_changed_previews_and_cancel_preserves_the_layer() {
    let mut doc = mixed();
    let signature = doc.tile_signature(0, 0).unwrap();
    let before = doc.layers()[0].pixels().to_vec();
    assert_eq!(doc.adjust_gradient(GRADIENT), Err(Error::NoActiveShape));
    doc.begin_gradient(GRADIENT).unwrap();
    assert_eq!(doc.live_edit_bounds(), Some((0, 0, 300, 300)));
    let revision = doc.live_tile_revision(0, 0).unwrap();
    doc.adjust_gradient(GRADIENT).unwrap();
    assert_eq!(doc.live_tile_revision(0, 0), Some(revision));
    let moved = Gradient {
        end: Point::new(30., 180.),
        ..GRADIENT
    };
    doc.adjust_gradient(moved).unwrap();
    assert_ne!(doc.live_tile_revision(0, 0).unwrap(), revision);
    assert_eq!(doc.active_gradient(), Some(moved));
    assert_eq!(
        doc.transform_image(ImageTransform::FlipHorizontal),
        Err(Error::ActiveShape)
    );
    assert_eq!(doc.tile_signature(0, 0).unwrap(), signature);
    assert_eq!(doc.undo_len(), 0);
    doc.cancel_gradient();
    assert_eq!(doc.live_edit_bounds(), None);
    assert_eq!(doc.composite(true), before);
    assert_eq!(doc.layers()[0].pixels().to_vec(), before);
    assert!(!doc.commit_gradient().unwrap());
    assert_eq!(doc.undo_len(), 0);
}

#[test]
fn zero_length_and_identical_pixels_add_no_history() {
    let mut doc = Document::new_with_background(10, 10, 96., INK).unwrap();
    for gradient in [
        Gradient {
            end: GRADIENT.start,
            ..GRADIENT
        },
        Gradient {
            colors: [INK; 2],
            ..GRADIENT
        },
    ] {
        doc.begin_gradient(gradient).unwrap();
        assert_eq!(doc.active_gradient(), Some(gradient));
        assert_eq!(doc.commit_gradient(), Ok(false));
        assert_eq!(doc.active_gradient(), None);
        assert_eq!(doc.undo_len(), 0);
    }
}

#[test]
fn beginning_a_line_commits_the_gradient_and_reuses_the_rectangle() {
    let mut doc = mixed();
    doc.select(rectangle(4., 4.), SelectionMode::Replace)
        .unwrap();
    let steps = doc.undo_len();
    let original = doc.layers()[0].pixels().clone();
    doc.begin_gradient(GRADIENT).unwrap();
    assert_eq!(doc.live_edit_bounds(), Some((4, 4, 8, 8)));
    assert_eq!(doc.live_tile_revision(1, 1), None);
    let line = LineCurve::straight(
        Point::new(0., 6.),
        Point::new(25., 6.),
        CurveKind::Straight,
        [LineCap::Flat; 2],
        2.,
        INK,
        RenderOptions::default(),
    );
    doc.begin_line(line).unwrap();
    assert_eq!(
        doc.history_step(steps + 1).unwrap().label,
        HistoryLabel::Gradient
    );
    for y in 0..300 {
        for x in 0..300 {
            if !(4..12).contains(&x) || !(4..12).contains(&y) {
                assert_eq!(doc.layers()[0].pixels().get(x, y), original.get(x, y));
            }
        }
    }
    doc.cancel_gradient();
    assert_eq!(doc.active_line(), Some(line));
    assert_eq!(
        doc.composite_pixel(1, 6, true),
        doc.composite_pixel(1, 6, false)
    );
    assert!(doc.commit_line().unwrap());
    assert_eq!(doc.undo_len(), steps + 2);
    assert_eq!(
        doc.history_step(steps + 2).unwrap().label,
        HistoryLabel::LineCurve
    );
}

#[test]
fn transparency_includes_implicit_tiles_and_only_the_selected_layer_changes() {
    let mut doc = Document::new(16, 16).unwrap();
    doc.begin_gradient(Gradient {
        colors: [INK; 2],
        ..GRADIENT
    })
    .unwrap();
    assert!(!doc.has_transparency_fast());
    doc.commit_gradient().unwrap();
    let mut opaque = Document::new_with_background(16, 16, 96., INK).unwrap();
    opaque
        .select(rectangle(4., 4.), SelectionMode::Replace)
        .unwrap();
    let erase = Gradient {
        mode: GradientMode::Transparency,
        colors: [Color::TRANSPARENT, INK],
        ..GRADIENT
    };
    opaque.begin_gradient(erase).unwrap();
    assert!(opaque.has_transparency_fast());
    opaque.cancel_gradient();
    let layer = opaque.add_layer("top").unwrap();
    opaque.begin_gradient(GRADIENT).unwrap();
    let preview = opaque.composite(true);
    let mut tile = vec![Color::TRANSPARENT; 16 * 16];
    opaque.composite_live_tile(0, 0, &mut tile).unwrap();
    assert_eq!(tile, preview);
    opaque.commit_gradient().unwrap();
    assert_eq!(opaque.composite(false), preview);
    assert!(opaque.layers()[0].pixels().is_uniform());
    assert_ne!(
        opaque.layers()[layer].pixels().get(5, 5),
        Color::TRANSPARENT
    );
}

#[test]
fn failed_history_write_keeps_the_gradient_when_replacing_it() {
    let mut doc = Document::new(16, 16).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let directory = scratch.path().join("missing");
    doc.set_history_directory(&directory).unwrap();
    doc.begin_gradient(GRADIENT).unwrap();
    let preview = doc.composite(true);
    let next = Gradient {
        colors: [INK; 2],
        ..GRADIENT
    };
    assert_eq!(doc.begin_gradient(next), Err(Error::HistoryIo));
    assert_eq!(doc.active_gradient(), Some(GRADIENT));
    assert_eq!(doc.undo_len(), 0);
    assert_eq!(doc.composite(true), preview);
    assert!(doc.layers()[0].pixels().is_uniform());

    std::fs::create_dir(directory).unwrap();
    doc.begin_gradient(next).unwrap();
    assert_eq!(doc.active_gradient(), Some(next));
    assert_eq!(doc.composite(false), preview);
    assert_eq!(doc.undo_len(), 1);
}

// The budget and usage counters are process-wide, so isolate this test.
fn in_budget_child(test: &str) -> bool {
    const CHILD: &str = "HOSHI_GRADIENT_BUDGET_TEST";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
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
    false
}

#[test]
fn sparse_commit_reserves_only_two_corner_tiles_and_can_retry() {
    if !in_budget_child("gradient_edit::sparse_commit_reserves_only_two_corner_tiles_and_can_retry")
    {
        return;
    }
    let mut doc = Document::new(4096, 4096).unwrap();
    doc.select(rectangle(0., 0.), SelectionMode::Replace)
        .unwrap();
    doc.select(rectangle(4088., 4088.), SelectionMode::Add)
        .unwrap();
    doc.begin_gradient(GRADIENT).unwrap();
    let steps = doc.undo_len();
    let budget = memory_budget();
    let usage = memory_usage();
    let tile_bytes = u64::from(TILE_SIZE * TILE_SIZE) * 4;
    configure_memory_budget(usage + 2 * tile_bytes - 1).unwrap();
    assert_eq!(doc.commit_gradient(), Err(Error::MemoryLimit));
    assert_eq!(doc.active_gradient(), Some(GRADIENT));
    assert_eq!(doc.undo_len(), steps);
    assert!(doc.layers()[0].pixels().is_uniform());
    assert_eq!(doc.layers()[0].pixels().background(), Color::TRANSPARENT);
    assert_eq!(memory_usage(), usage);
    // Allow two output tiles plus the raw and compressed history buffers.
    configure_memory_budget(usage + 5 * tile_bytes).unwrap();
    assert!(doc.commit_gradient().unwrap());
    configure_memory_budget(budget).unwrap();
    let mut positions: Vec<_> = doc.layers()[0].pixels().tile_positions().collect();
    positions.sort_unstable();
    let last = 4095 / TILE_SIZE;
    assert_eq!(positions, [(0, 0), (last, last)]);
    assert_eq!(doc.undo_len(), steps + 1);
}

#[test]
fn nonfinite_endpoints_leave_the_previous_preview_untouched() {
    let mut doc = Document::new_with_background(16, 16, 96., INK).unwrap();
    doc.begin_gradient(GRADIENT).unwrap();
    let revision = doc.live_tile_revision(0, 0).unwrap();
    let preview = doc.composite(true);
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for point in [Point::new(value, 0.), Point::new(0., value)] {
            for invalid in [
                Gradient {
                    start: point,
                    ..GRADIENT
                },
                Gradient {
                    end: point,
                    ..GRADIENT
                },
            ] {
                assert_eq!(doc.begin_gradient(invalid), Err(Error::InvalidShape));
                assert_eq!(doc.adjust_gradient(invalid), Err(Error::InvalidShape));
                assert_eq!(doc.active_gradient(), Some(GRADIENT));
                assert_eq!(doc.live_tile_revision(0, 0), Some(revision));
                assert_eq!(doc.undo_len(), 0);
            }
        }
    }
    assert!(doc.commit_gradient().unwrap());
    assert_eq!(doc.composite(false), preview);
}

#[test]
fn tiny_gradient_on_large_opaque_canvas_checks_selected_tiles() {
    let mut doc = Document::new_with_background(30_000, 30_000, 96., INK).unwrap();
    doc.select(rectangle(15_000., 15_000.), SelectionMode::Replace)
        .unwrap();
    doc.begin_gradient(Gradient {
        colors: [INK, Color::rgba(255, 0, 0, 255)],
        ..GRADIENT
    })
    .unwrap();
    assert!(!doc.has_transparency_fast());
    doc.adjust_gradient(Gradient {
        mode: GradientMode::Transparency,
        ..GRADIENT
    })
    .unwrap();
    assert!(doc.has_transparency_fast());
}

#[test]
fn gradient_and_effect_revisions_skip_tiles_between_selection_islands() {
    use hoshi_core::effects::{adjustments, defaults};

    let mut doc = Document::new(3 * TILE_SIZE, 3 * TILE_SIZE).unwrap();
    let corner = f64::from(3 * TILE_SIZE - 8);
    doc.select(rectangle(0., 0.), SelectionMode::Replace)
        .unwrap();
    doc.select(rectangle(corner, corner), SelectionMode::Add)
        .unwrap();
    let check = |doc: &Document| {
        let revision = doc.live_tile_revision(0, 0).unwrap();
        assert_eq!(doc.live_tile_revision(1, 1), None);
        assert_eq!(doc.live_tile_revision(2, 2), Some(revision));
        revision
    };
    doc.begin_gradient(GRADIENT).unwrap();
    let before = check(&doc);
    doc.adjust_gradient(Gradient {
        colors: [INK; 2],
        ..GRADIENT
    })
    .unwrap();
    assert_ne!(check(&doc), before);
    doc.cancel_gradient();
    let effect = &adjustments()[4];
    doc.begin_effect(effect, defaults(effect.schema())).unwrap();
    check(&doc);
}

#[test]
fn undo_live_gradient_on_fresh_document_preserves_it_for_redo() {
    let mut doc = Document::new(16, 16).unwrap();
    let original = doc.layers()[0].pixels().to_vec();
    doc.begin_gradient(GRADIENT).unwrap();
    let preview = doc.composite_pixel(4, 4, true);
    assert_ne!(preview, doc.layers()[0].pixels().get(4, 4));

    assert!(doc.undo().unwrap());
    assert!(doc.active_gradient().is_none());
    assert_eq!(doc.layers()[0].pixels().to_vec(), original);
    assert_eq!(doc.redo_len(), 1);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(4, 4), preview);
}

#[test]
fn undo_live_gradient_keeps_the_previous_edit() {
    let mut doc = Document::new(16, 16).unwrap();
    assert!(doc.fill_selection(INK).unwrap());
    let filled = doc.layers()[0].pixels().to_vec();
    doc.begin_gradient(GRADIENT).unwrap();

    assert!(doc.undo().unwrap());
    assert_eq!(doc.layers()[0].pixels().to_vec(), filled);
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(doc.history_step(2).unwrap().label, HistoryLabel::Gradient);
}

#[test]
fn undo_unchanged_live_gradient_preserves_the_preceding_fill() {
    let mut doc = Document::new(16, 16).unwrap();
    assert!(doc.fill_selection(INK).unwrap());
    let filled = doc.layers()[0].pixels().to_vec();
    doc.begin_gradient(Gradient {
        colors: [INK; 2],
        ..GRADIENT
    })
    .unwrap();

    assert!(doc.undo().unwrap());
    assert!(doc.active_gradient().is_none());
    assert_eq!(doc.layers()[0].pixels().to_vec(), filled);
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(doc.redo_len(), 0);
}

#[test]
fn only_switching_layers_commits_the_live_gradient_on_its_original_layer() {
    let mut doc = Document::new(16, 16).unwrap();
    let background = doc.layers()[0].pixels().to_vec();
    let top = doc.add_layer("top").unwrap();
    doc.begin_gradient(GRADIENT).unwrap();
    let preview = doc.composite_pixel(4, 4, true);

    doc.select_layer(top).unwrap();
    assert_eq!(doc.active_gradient(), Some(GRADIENT));
    doc.select_layer(0).unwrap();
    assert_eq!(doc.selected_layer(), 0);
    assert!(doc.active_gradient().is_none());
    assert_eq!(doc.layers()[0].pixels().to_vec(), background);
    assert_ne!(doc.layers()[top].pixels().get(4, 4), Color::TRANSPARENT);
    assert_eq!(doc.composite_pixel(4, 4, false), preview);
}
