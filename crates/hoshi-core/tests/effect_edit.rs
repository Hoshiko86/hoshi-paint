use hoshi_core::effects::{
    Effect, EffectError, ParamValue::Int, adjustments, defaults, render_layer, validate,
};
use hoshi_core::geometry::{Frame, Point};
use hoshi_core::{
    BrushTip, Color, Document, Error, HistoryLabel, PixelStore, SelectionArea, SelectionMode,
    Shape, ShapeKind, ShapeStyle, StrokeBlend, StrokeStyle, configure_memory_budget, memory_budget,
    memory_usage,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const CYAN: Color = Color::rgba(0, 255, 255, 255);

fn document() -> Document {
    Document::from_pixels(12, 12, 96., PixelStore::new(12, 12, RED)).unwrap()
}

fn invert() -> &'static dyn Effect {
    adjustments()
        .iter()
        .map(|op| op as &dyn Effect)
        .find(|op| op.id().0 == "adjust.invert-colors")
        .expect("missing invert colors adjustment")
}

fn begin(doc: &mut Document) -> Result<(), EffectError> {
    doc.begin_effect(invert(), defaults(invert().schema()))
}

fn rectangle(doc: &mut Document, width: f64) {
    doc.select(
        SelectionArea::Rectangle {
            x: 2.,
            y: 3.,
            width,
            height: 6.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
}

#[test]
fn unselected_commit_matches_render_and_undo_restores_bytes() {
    let mut source = PixelStore::new(12, 12, RED);
    source.set(3, 4, Color::rgba(34, 50, 97, 120)).unwrap();
    source.set(8, 0, Color::rgba(10, 80, 45, 0)).unwrap();
    let before = source.try_to_vec().unwrap();
    let expected = render_layer(invert(), &defaults(invert().schema()), &source).unwrap();
    let mut doc = Document::from_pixels(12, 12, 96., source).unwrap();
    begin(&mut doc).unwrap();
    assert_eq!(doc.live_edit_bounds(), Some((0, 0, 12, 12)));
    assert!(doc.commit_effect().unwrap());
    assert!(!doc.has_effect_preview());
    assert_eq!(doc.layers()[0].pixels(), &expected);
    assert_eq!(doc.undo_len(), 1);
    assert_eq!(
        doc.history_step(1).unwrap().label,
        HistoryLabel::InvertColors
    );
    assert!(doc.undo().unwrap());
    assert_eq!(doc.layers()[0].pixels().try_to_vec().unwrap(), before);
}

#[test]
fn invert_colors_on_fully_transparent_layer_adds_no_history() {
    let hidden = Color::rgba(10, 80, 45, 0);
    let mut doc = Document::from_pixels(12, 12, 96., PixelStore::new(12, 12, hidden)).unwrap();
    let history = doc.history_steps();
    begin(&mut doc).unwrap();
    assert!(!doc.commit_effect().unwrap());
    assert_eq!(doc.history_steps(), history);
    assert_eq!(doc.layers()[0].pixels().background(), hidden);
}

#[test]
fn rectangle_clips_only_the_preview_and_then_the_commit() {
    let mut doc = document();
    rectangle(&mut doc, 5.);
    begin(&mut doc).unwrap();
    assert_eq!(doc.live_edit_bounds(), Some((2, 3, 5, 6)));
    let preview = doc.sampler(true);
    let original = doc.sampler(false);
    for y in 0..12 {
        for x in 0..12 {
            let inside = (2..7).contains(&x) && (3..9).contains(&y);
            assert_eq!(preview.pixel(x, y), if inside { CYAN } else { RED });
            assert_eq!(original.pixel(x, y), RED);
            assert_eq!(doc.layers()[0].pixels().get(x, y), RED);
        }
    }
    let expected = doc.try_composite(true).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.layers()[0].pixels().try_to_vec().unwrap(), expected);
}

#[test]
fn ellipse_matches_shared_selection_fill_at_every_edge() {
    let mut doc = document();
    doc.select(
        SelectionArea::Ellipse(Frame {
            center: Point::new(6., 6.),
            width: 9.,
            height: 8.,
            angle_degrees: 0.,
            flip_horizontal: false,
            flip_vertical: false,
        }),
        SelectionMode::Replace,
    )
    .unwrap();
    doc.fill_selection(CYAN).unwrap();
    let expected = doc.try_composite(false).unwrap();
    assert!(expected.iter().any(|&c| c != RED && c != CYAN));
    doc.undo().unwrap();
    begin(&mut doc).unwrap();
    assert_eq!(doc.try_composite(true).unwrap(), expected);
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), expected);
}

#[test]
fn selection_between_samples_has_no_coverage() {
    let mut doc = document();
    rectangle(&mut doc, 0.05);
    assert!(doc.has_selection());
    let history = doc.history_steps();
    begin(&mut doc).unwrap();
    assert_eq!(doc.live_edit_bounds(), None);
    assert!(!doc.commit_effect().unwrap());
    assert!(!doc.has_effect_preview());
    assert_eq!(doc.history_steps(), history);
}

#[test]
fn updates_render_from_source_and_cancel_discards_the_preview() {
    let mut doc = document();
    let brightness: &dyn Effect = &adjustments()[2];
    let params = |value| validate(brightness.schema(), &[Int(value), Int(0)]).unwrap();
    let missing = Err(EffectError::Core(Error::NoActiveEffect));
    assert_eq!(doc.set_effect_params(params(10)), missing);
    assert_eq!(
        doc.commit_effect(),
        Err(EffectError::Core(Error::NoActiveEffect))
    );
    doc.begin_effect(brightness, params(20)).unwrap();
    assert_eq!(doc.sampler(true).pixel(0, 0), Color::rgba(255, 20, 20, 255));
    doc.set_effect_params(params(40)).unwrap();
    assert_eq!(doc.sampler(true).pixel(0, 0), Color::rgba(255, 40, 40, 255));
    let preview = doc.try_composite(true).unwrap();
    assert!(matches!(
        doc.set_effect_params(defaults(invert().schema())),
        Err(EffectError::ParameterCount { .. })
    ));
    assert_eq!(doc.try_composite(true).unwrap(), preview);
    doc.cancel_effect();
    assert!(!doc.has_effect_preview());
    assert_eq!(
        doc.try_composite(true).unwrap(),
        doc.try_composite(false).unwrap()
    );
    assert_eq!(doc.undo_len(), 0);
}

#[test]
fn live_edits_exclude_each_other_and_block_history_navigation() {
    type Start = fn(&mut Document) -> Result<(), Error>;
    let starts: [(Start, Error); 3] = [
        (
            |doc| {
                doc.begin_shape(Shape::new(
                    ShapeKind::Rectangle,
                    0,
                    0,
                    4,
                    4,
                    ShapeStyle::Fill(CYAN),
                ))
            },
            Error::ActiveShape,
        ),
        (
            |doc| {
                doc.begin_stroke(
                    StrokeStyle {
                        tip: BrushTip::new(3., false)?,
                        blend: StrokeBlend::Paint(CYAN),
                    },
                    Point::new(4., 4.),
                )
            },
            Error::ActiveStroke,
        ),
        (|doc| doc.begin_pixel_drag(false), Error::ActivePixelDrag),
    ];
    for (start, error) in starts {
        let mut doc = document();
        rectangle(&mut doc, 5.);
        start(&mut doc).unwrap();
        assert_eq!(begin(&mut doc), Err(EffectError::Core(error)));
        doc.cancel_effect();
        assert_eq!(begin(&mut doc), Err(EffectError::Core(error)));

        let mut doc = document();
        rectangle(&mut doc, 5.);
        begin(&mut doc).unwrap();
        assert_eq!(start(&mut doc), Err(Error::ActiveEffect));
        assert_eq!(doc.undo(), Err(Error::ActiveEffect));
        assert_eq!(doc.redo(), Err(Error::ActiveEffect));
        assert!(doc.has_effect_preview());
    }
}

#[test]
fn uniform_grayscale_needs_no_tiles() {
    let mut doc = document();
    let grayscale: &dyn Effect = &adjustments()[1];
    doc.begin_effect(grayscale, defaults(grayscale.schema()))
        .unwrap();
    assert!(doc.commit_effect().unwrap());
    assert!(doc.layers()[0].pixels().is_uniform());
    assert_eq!(
        doc.history_step(1).unwrap().label,
        HistoryLabel::BlackAndWhite
    );
}

// The memory budget and usage counters are process-wide.
fn in_budget_child(test: &str) -> bool {
    const CHILD: &str = "HOSHI_EFFECT_BUDGET_TEST";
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
fn one_pixel_on_dense_layer_keeps_one_output_tile() {
    use hoshi_core::TILE_SIZE;

    if !in_budget_child("effect_edit::one_pixel_on_dense_layer_keeps_one_output_tile") {
        return;
    }
    let mut source = PixelStore::new(4096, 4096, Color::TRANSPARENT);
    for y in (0..4096).step_by(TILE_SIZE as usize) {
        for x in (0..4096).step_by(TILE_SIZE as usize) {
            source.set(x, y, RED).unwrap();
        }
    }
    assert_eq!(source.allocated_bytes(), 4096 * 4096 * 4);
    let params = defaults(invert().schema());
    let expected = render_layer(invert(), &params, &source)
        .unwrap()
        .get(2048, 2048);
    let mut doc = Document::from_pixels(4096, 4096, 96., source).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 2048.,
            y: 2048.,
            width: 1.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();

    let budget = memory_budget();
    let before = memory_usage();
    let tile_pixels = u64::from(TILE_SIZE * TILE_SIZE);
    let preview = before + tile_pixels * (1 + 4); // coverage and one RGBA tile
    // Allow a replacement tile, scratch tile and a small position list.
    configure_memory_budget(preview + 2 * tile_pixels * 4 + 1024).unwrap();
    begin(&mut doc).unwrap();
    assert_eq!(memory_usage(), preview);
    assert_eq!(doc.sampler(true).pixel(2048, 2048), expected);
    doc.set_effect_params(params).unwrap();
    assert_eq!(memory_usage(), preview);
    assert_eq!(doc.sampler(true).pixel(2048, 2048), expected);
    assert_eq!(doc.sampler(true).pixel(0, 0), RED);
    configure_memory_budget(budget).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(2048, 2048), expected);
    assert_eq!(doc.layers()[0].pixels().get(0, 0), RED);
}

#[test]
fn failed_commit_preserves_preview_pixels_and_history() {
    if !in_budget_child("effect_edit::failed_commit_preserves_preview_pixels_and_history") {
        return;
    }
    let mut doc = document();
    rectangle(&mut doc, 5.);
    begin(&mut doc).unwrap();
    let history = doc.history_steps();
    let original = doc.try_composite(false).unwrap();
    let preview = doc.try_composite(true).unwrap();
    let budget = memory_budget();
    configure_memory_budget(memory_usage()).unwrap();
    let result = doc.commit_effect();
    configure_memory_budget(budget).unwrap();
    assert_eq!(result, Err(EffectError::Core(Error::MemoryLimit)));
    assert_eq!(doc.history_steps(), history);
    assert_eq!(doc.try_composite(false).unwrap(), original);
    assert!(doc.has_effect_preview());
    assert_eq!(doc.try_composite(true).unwrap(), preview);
    assert!(doc.commit_effect().unwrap());
}

#[test]
fn failed_history_write_keeps_the_rendered_layer_for_retry() {
    let mut doc = document();
    let scratch = tempfile::tempdir().unwrap();
    let directory = scratch.path().join("missing");
    doc.set_history_directory(&directory).unwrap();
    begin(&mut doc).unwrap();
    let preview = doc.try_composite(true).unwrap();
    assert_eq!(
        doc.commit_effect(),
        Err(EffectError::Core(Error::HistoryIo))
    );
    assert_eq!(doc.undo_len(), 0);
    assert_eq!(doc.layers()[0].pixels().background(), RED);
    assert!(doc.has_effect_preview());
    assert_eq!(doc.try_composite(true).unwrap(), preview);
    std::fs::create_dir(directory).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), 1);
}

#[test]
fn failed_begin_preserves_floating_pixels_and_success_renders_their_placement() {
    let mut doc = document();
    rectangle(&mut doc, 3.);
    doc.fill_selection(CYAN).unwrap();
    doc.move_pixels(5., 0., false).unwrap();
    let history = doc.history_steps();
    let original = doc.try_composite(false).unwrap();
    let wrong = defaults(adjustments()[2].schema());
    assert!(matches!(
        doc.begin_effect(invert(), wrong),
        Err(EffectError::ParameterCount { .. })
    ));
    assert!(doc.has_floating());
    assert_eq!(doc.history_steps(), history);
    assert_eq!(doc.try_composite(false).unwrap(), original);
    begin(&mut doc).unwrap();
    assert!(doc.has_floating());
    assert_eq!(doc.sampler(false).pixel(7, 3), CYAN);
    assert_eq!(doc.sampler(true).pixel(7, 3), RED);
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.sampler(false).pixel(7, 3), RED);
    assert!(!doc.has_floating());
    assert_eq!(
        doc.history_step(history.len()).unwrap().label,
        HistoryLabel::FinishPixels
    );
    assert_eq!(
        doc.history_step(history.len() + 1).unwrap().label,
        HistoryLabel::InvertColors
    );
    doc.undo().unwrap();
    assert_eq!(doc.try_composite(false).unwrap(), original);
    assert!(!doc.has_floating());
    doc.undo().unwrap();
    assert!(doc.has_floating());
}

#[test]
fn cancelling_effect_preserves_floating_pixels_and_redo() {
    let mut doc = document();
    rectangle(&mut doc, 3.);
    doc.fill_selection(CYAN).unwrap();
    doc.move_pixels(2., 0., false).unwrap();
    doc.move_pixels(3., 0., false).unwrap();
    let second = doc.try_composite(false).unwrap();
    assert!(doc.undo().unwrap());
    let first = doc.try_composite(false).unwrap();
    let history = doc.history_steps();
    assert_eq!(doc.redo_len(), 1);
    begin(&mut doc).unwrap();
    doc.set_effect_params(defaults(invert().schema())).unwrap();
    assert_eq!(doc.sampler(true).pixel(4, 3), RED);
    assert_eq!(doc.history_steps(), history);
    doc.cancel_effect();
    assert!(doc.has_floating());
    assert_eq!(doc.try_composite(true).unwrap(), first);
    assert_eq!(doc.history_steps(), history);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.try_composite(false).unwrap(), second);
}

#[test]
fn transparency_follows_preview_into_an_unallocated_tile() {
    use hoshi_core::TILE_SIZE;
    use hoshi_core::effects::{Category, EffectId, ParamSpec, Params, SourceView, TileBuf};

    use std::sync::atomic::{AtomicUsize, Ordering};
    static TILES: AtomicUsize = AtomicUsize::new(0);

    struct ShiftRight;
    impl Effect for ShiftRight {
        fn history_label(&self) -> HistoryLabel {
            HistoryLabel::InvertColors
        }
        fn id(&self) -> EffectId {
            EffectId("test.shift-right")
        }
        fn category(&self) -> Category {
            Category::Adjustment
        }
        fn schema(&self) -> &'static [ParamSpec] {
            &[]
        }
        fn halo(&self, _: &Params) -> u32 {
            1
        }
        fn render(
            &self,
            _: &Params,
            src: &SourceView<'_>,
            out: &mut TileBuf,
        ) -> Result<(), EffectError> {
            TILES.fetch_add(1, Ordering::Relaxed);
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = src.get(i64::from(x) - 1, i64::from(y));
            }
            Ok(())
        }
    }

    let width = TILE_SIZE + 3;
    let mut source = PixelStore::new(width, 3, RED);
    source.set(TILE_SIZE - 1, 1, Color::TRANSPARENT).unwrap();
    let mut doc = Document::from_pixels(width, 3, 96., source).unwrap();
    doc.begin_effect(&ShiftRight, defaults(&[])).unwrap();
    assert_eq!(doc.sampler(true).pixel(TILE_SIZE - 1, 1), RED);
    assert_eq!(doc.sampler(true).pixel(TILE_SIZE, 1), Color::TRANSPARENT);
    assert!(doc.has_transparency_fast());

    doc.cancel_effect();
    doc.select(
        SelectionArea::Rectangle {
            x: f64::from(TILE_SIZE),
            y: 1.,
            width: 1.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    TILES.store(0, Ordering::Relaxed);
    doc.begin_effect(&ShiftRight, defaults(&[])).unwrap();
    assert_eq!(TILES.load(Ordering::Relaxed), 1);
    doc.set_effect_params(defaults(&[])).unwrap();
    assert_eq!(TILES.load(Ordering::Relaxed), 2);
    assert_eq!(doc.sampler(true).pixel(TILE_SIZE, 1), Color::TRANSPARENT);
    assert!(doc.commit_effect().unwrap());
    assert_eq!(
        doc.layers()[0].pixels().get(TILE_SIZE, 1),
        Color::TRANSPARENT
    );
    assert_eq!(
        doc.layers()[0].pixels().get(TILE_SIZE - 1, 1),
        Color::TRANSPARENT
    );
}

#[test]
fn absorb_moves_tiles_with_their_identities_and_rejects_invalid_stores_atomically() {
    use hoshi_core::TILE_SIZE;
    let width = 3 * TILE_SIZE;
    let signature = |pixels: &PixelStore, x| {
        Document::from_pixels(width, 1, 96., pixels.clone())
            .unwrap()
            .tile_signature(x, 0)
            .unwrap()
    };
    let mut left = PixelStore::new(width, 1, RED);
    left.set(0, 0, CYAN).unwrap();
    let mut right = PixelStore::new(width, 1, RED);
    right.set(TILE_SIZE, 0, CYAN).unwrap();
    let ids = [signature(&left, 0), signature(&right, 1)];
    left.absorb(right).unwrap();
    assert_eq!(left.get(0, 0), CYAN);
    assert_eq!(left.get(TILE_SIZE, 0), CYAN);
    let before = left.clone();
    let mut overlap = PixelStore::new(width, 1, RED);
    overlap.set(2 * TILE_SIZE, 0, CYAN).unwrap();
    overlap.set(TILE_SIZE + 1, 0, CYAN).unwrap();
    for invalid in [
        overlap,
        PixelStore::new(width, 2, RED),
        PixelStore::new(width, 1, CYAN),
    ] {
        assert_eq!(left.absorb(invalid), Err(Error::InvalidDimensions));
        assert_eq!(left, before);
        assert_eq!(left.tile_positions().count(), 2);
        assert_eq!([signature(&left, 0), signature(&left, 1)], ids);
    }
}

#[test]
fn whole_layer_positions_match_sparse_and_halo_renders_in_row_order() {
    use hoshi_core::{TILE_SIZE, effect_tile_positions, render_tiles};
    let mut source = PixelStore::new(TILE_SIZE + 2, TILE_SIZE + 2, RED);
    source.set(TILE_SIZE - 1, TILE_SIZE, CYAN).unwrap();
    source.set(TILE_SIZE, TILE_SIZE - 1, CYAN).unwrap();
    let blur = hoshi_core::effects::effects()
        .iter()
        .copied()
        .find(|op| op.history_label() == HistoryLabel::GaussianBlur)
        .unwrap();
    for (effect, expected) in [
        (invert(), vec![(1, 0), (0, 1)]),
        (blur, vec![(0, 0), (1, 0), (0, 1), (1, 1)]),
    ] {
        let params = defaults(effect.schema());
        let positions = effect_tile_positions(effect, &params, &source).unwrap();
        assert_eq!(positions, expected);
        let whole = render_tiles(effect, &params, &source, None).unwrap();
        let mut allocated: Vec<_> = whole.tile_positions().collect();
        allocated.sort_by_key(|&(x, y)| (y, x));
        assert_eq!(allocated, positions);
        assert_eq!(
            whole,
            render_tiles(effect, &params, &source, Some(&positions)).unwrap()
        );
    }
}

#[test]
fn effect_source_matches_finish_without_changing_the_floating_edit() {
    let mut doc = document();
    rectangle(&mut doc, 3.);
    doc.fill_selection(CYAN).unwrap();
    doc.move_pixels(5., 0., false).unwrap();
    let history = doc.history_steps();
    let position = doc.undo_len();
    let bounds = doc.floating_bounds();
    let original = doc.composite(false);

    let source = doc.effect_source().unwrap();
    assert!(doc.has_floating());
    assert_eq!(doc.floating_bounds(), bounds);
    assert_eq!(doc.composite(false), original);
    assert_eq!(doc.history_steps(), history);
    assert_eq!(doc.undo_len(), position);
    assert!(doc.finish_pixels().unwrap());
    assert_eq!(&source, doc.layers()[doc.selected_layer()].pixels());
}
