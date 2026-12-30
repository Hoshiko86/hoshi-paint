use hoshi_controller::{Color, Controller, ControllerError, HistoryLabel, ParallelRenderer, Tool};
use hoshi_core::effects::{
    Effect, EffectError, ParamKind, ParamSpec, ParamValue, adjustments, defaults, effects, validate,
};
use hoshi_core::{EffectRenderer, Error, PixelStore, SerialRenderer};

const RED: Color = Color::rgba(255, 0, 0, 255);
const CYAN: Color = Color::rgba(0, 255, 255, 255);

fn red_image() -> Controller {
    let mut c = Controller::new(16, 16).unwrap();
    c.new_image(16, 16, 96., RED).unwrap();
    c
}

fn adjustment(label: HistoryLabel) -> &'static dyn Effect {
    adjustments()
        .iter()
        .find(|op| op.history_label() == label)
        .unwrap()
}

fn begin(c: &mut Controller, label: HistoryLabel) {
    let effect = adjustment(label);
    c.begin_effect(effect, defaults(effect.schema())).unwrap();
}

#[test]
fn invert_previews_then_applies_in_one_undo_step() {
    let mut c = red_image();
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.has_effect_preview());
    assert_eq!(c.document().composite(true), vec![CYAN; 256]);
    assert_eq!(c.document().composite(false), vec![RED; 256]);
    assert_eq!(c.history_position(), 0);

    assert!(c.apply_effect().unwrap());
    assert!(!c.has_effect_preview());
    assert_eq!(c.document().composite(false), vec![CYAN; 256]);
    assert_eq!(c.history_position(), 1);
    assert!(c.undo().unwrap());
    assert_eq!(c.document().composite(false), vec![RED; 256]);
    assert!(!c.undo().unwrap());
}

#[test]
fn cancel_preserves_pixels_and_history_and_allows_saving_again() {
    let mut c = red_image();
    begin(&mut c, HistoryLabel::InvertColors);
    assert_eq!(
        c.check_save_preview(),
        Err(ControllerError::Core(Error::ActiveEffect))
    );
    c.cancel_effect();
    assert!(!c.has_effect_preview());
    c.check_save_preview().unwrap();
    assert_eq!(c.document().composite(true), vec![RED; 256]);
    assert_eq!(c.history_steps().len(), 1);
}

#[test]
fn beginning_during_a_shape_drag_commits_the_shape_separately() {
    let mut c = red_image();
    c.pointer_down(2., 2.).unwrap();
    c.pointer_move(10., 10.).unwrap();
    assert!(c.document().active_shape().is_some());
    let shape = c.document().composite(true);
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(!c.is_dragging());
    assert!(c.document().active_shape().is_none());
    assert_eq!(c.history_steps()[1].label, HistoryLabel::Rectangle);
    assert_eq!(c.document().composite(false), shape);
    assert!(c.has_effect_preview());
    assert!(c.apply_effect().unwrap());
    assert_eq!(c.history_position(), 2);
    assert!(c.undo().unwrap());
    assert_eq!(c.document().composite(false), shape);
}

fn pasted_image() -> Controller {
    let mut c = red_image();
    c.paste(&PixelStore::new(4, 4, CYAN)).unwrap();
    c
}

fn inverted_after_finish() -> Vec<Color> {
    let mut c = pasted_image();
    assert!(c.commit().unwrap());
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.apply_effect().unwrap());
    c.document().composite(false)
}

#[test]
fn floating_pixels_stay_staged_during_preview() {
    let mut c = pasted_image();
    assert!(c.has_floating());
    let position = c.history_position();
    let length = c.history_steps().len();
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.has_floating());
    assert_eq!(c.history_position(), position);
    assert_eq!(c.history_steps().len(), length);
    assert_eq!(c.document().composite(true), inverted_after_finish());
    c.cancel_effect();
    assert!(c.has_floating());
    assert_eq!(c.history_steps().len(), length);
    assert_eq!(c.document().composite(false)[0], CYAN);
}

fn floating_with_redo() -> (Controller, Vec<Color>) {
    let mut c = pasted_image();
    c.keyboard_transform(1, 0, false, false).unwrap();
    c.keyboard_transform(1, 0, false, false).unwrap();
    let second = c.document().composite(false);
    assert!(c.undo().unwrap());
    assert!(c.has_floating());
    assert_eq!(c.document().redo_len(), 1);
    assert_ne!(c.document().composite(false), second);
    (c, second)
}

#[test]
fn cancelling_invert_preserves_floating_pixels_and_redo() {
    let (mut c, second) = floating_with_redo();
    let first = c.document().composite(false);
    begin(&mut c, HistoryLabel::InvertColors);
    c.cancel_effect();
    assert!(c.has_floating());
    assert_eq!(c.document().composite(false), first);
    assert_eq!(c.document().redo_len(), 1);
    assert!(c.redo().unwrap());
    assert_eq!(c.document().composite(false), second);
}

#[test]
fn invalid_effect_params_preserve_floating_pixels_and_redo() {
    let (mut c, second) = floating_with_redo();
    let first = c.document().composite(false);
    let wrong = defaults(adjustment(HistoryLabel::BrightnessContrast).schema());
    assert_eq!(
        c.begin_effect(adjustment(HistoryLabel::InvertColors), wrong),
        Err(ControllerError::InvalidInput)
    );
    assert!(!c.has_effect_preview());
    assert!(c.has_floating());
    assert_eq!(c.document().composite(false), first);
    assert_eq!(c.document().redo_len(), 1);
    assert!(c.redo().unwrap());
    assert_eq!(c.document().composite(false), second);
}

#[test]
fn applying_invert_commits_the_placement_and_effect_in_order() {
    let mut c = pasted_image();
    let original = c.document().composite(false);
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.apply_effect().unwrap());
    assert!(!c.has_floating());
    assert_eq!(c.document().composite(false), inverted_after_finish());
    assert!(c.undo().unwrap());
    assert!(!c.has_floating());
    assert_eq!(c.document().composite(false), original);
    assert!(c.undo().unwrap());
    assert!(c.has_floating());
    assert_eq!(c.document().composite(false), original);
}

#[test]
fn auto_level_samples_the_staged_placement() {
    let mut staged = red_image();
    let mut finished = red_image();
    for c in [&mut staged, &mut finished] {
        c.replace_document(gray_ramp());
        c.paste(&PixelStore::new(1, 1, gray(125))).unwrap();
    }
    assert!(finished.commit().unwrap());
    assert!(finished.auto_level().unwrap());
    assert!(staged.auto_level().unwrap());
    assert_eq!(
        staged.document().composite(false),
        finished.document().composite(false)
    );
}

#[test]
fn parameter_changes_require_a_preview_and_match_its_schema() {
    let mut c = red_image();
    let effect = adjustment(HistoryLabel::BrightnessContrast);
    let schema = effect.schema();
    assert_eq!(
        c.set_effect_params(defaults(schema)),
        Err(ControllerError::Core(Error::NoActiveEffect))
    );
    begin(&mut c, HistoryLabel::BrightnessContrast);
    let brighter = validate(schema, &[ParamValue::Int(50), ParamValue::Int(0)]).unwrap();
    c.set_effect_params(brighter).unwrap();
    let preview = c.document().composite(true);
    assert_ne!(preview, vec![RED; 256]);

    // Params can be valid for another schema but invalid for the active effect.
    const SWITCH: ParamSpec = ParamSpec {
        id: "switch",
        kind: ParamKind::Bool { default: false },
    };
    assert_eq!(
        c.set_effect_params(defaults(&[SWITCH, SWITCH])),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(
        c.set_effect_params(defaults(&[])),
        Err(ControllerError::InvalidInput)
    );
    assert_eq!(c.document().composite(true), preview);
    c.set_effect_params(defaults(schema)).unwrap();
    assert!(!c.apply_effect().unwrap());
    assert_eq!(c.history_position(), 0);
}

#[test]
fn preview_memory_errors_preserve_the_core_limit() {
    assert_eq!(
        ControllerError::from(EffectError::MemoryLimit),
        ControllerError::Core(Error::MemoryLimit)
    );
}

#[test]
fn switching_effects_applies_only_the_second_to_the_original() {
    let mut c = red_image();
    begin(&mut c, HistoryLabel::BlackAndWhite);
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.apply_effect().unwrap());
    assert_eq!(c.document().composite(false), vec![CYAN; 256]);
    assert_eq!(c.history_position(), 1);
    assert_eq!(c.history_steps()[1].label, HistoryLabel::InvertColors);
}

#[test]
fn brush_input_during_preview_does_not_start_a_stroke() {
    let mut c = red_image();
    c.set_tool(Tool::Brush).unwrap();
    begin(&mut c, HistoryLabel::InvertColors);
    c.pointer_down(4., 4.).unwrap();
    assert!(!c.is_dragging());
    c.pointer_up().unwrap();
    assert!(c.has_effect_preview());
    assert_eq!(c.document().composite(true), vec![CYAN; 256]);
    assert_eq!(c.document().composite(false), vec![RED; 256]);
    assert_eq!(c.history_position(), 0);
}

#[test]
fn repeat_before_first_apply_leaves_the_document_alone() {
    let mut c = red_image();
    assert!(c.last_effect().is_none());
    assert!(!c.repeat_effect().unwrap());
    assert_eq!(c.history_steps().len(), 1);
    assert_eq!(c.document().composite(true), vec![RED; 256]);
    assert!(!c.has_effect_preview());
}

#[test]
fn repeat_uses_initial_or_last_successfully_previewed_parameters() {
    let effect = adjustment(HistoryLabel::BrightnessContrast);
    let brighter = validate(effect.schema(), &[ParamValue::Int(25), ParamValue::Int(0)]).unwrap();
    let mut expected = red_image();
    for _ in 0..2 {
        expected.begin_effect(effect, brighter.clone()).unwrap();
        assert!(expected.apply_effect().unwrap());
    }

    let mut initial = red_image();
    initial.begin_effect(effect, brighter.clone()).unwrap();
    let mut updated = red_image();
    begin(&mut updated, HistoryLabel::BrightnessContrast);
    updated.set_effect_params(brighter).unwrap();
    assert_eq!(
        updated.set_effect_params(defaults(&[])),
        Err(ControllerError::InvalidInput)
    );

    for mut c in [initial, updated] {
        assert!(c.apply_effect().unwrap());
        assert!(c.repeat_effect().unwrap());
        assert!(!c.has_effect_preview());
        assert_eq!(c.history_position(), 2);
        assert_eq!(
            c.document().composite(false),
            expected.document().composite(false)
        );
    }
}

#[test]
fn canceling_blur_keeps_invert_for_repeat() {
    let mut c = red_image();
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.apply_effect().unwrap());
    let blur = effects()
        .iter()
        .find(|op| op.history_label() == HistoryLabel::GaussianBlur)
        .unwrap();
    c.begin_effect(*blur, defaults(blur.schema())).unwrap();
    c.cancel_effect();
    assert_eq!(
        c.last_effect().unwrap().history_label(),
        HistoryLabel::InvertColors
    );
    assert!(c.repeat_effect().unwrap());
    assert_eq!(c.document().composite(false), vec![RED; 256]);
}

#[test]
fn unchanged_apply_replaces_the_last_effect() {
    let mut c = red_image();
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.apply_effect().unwrap());
    begin(&mut c, HistoryLabel::BrightnessContrast);
    assert!(!c.apply_effect().unwrap());
    assert_eq!(
        c.last_effect().unwrap().history_label(),
        HistoryLabel::BrightnessContrast
    );
    assert!(!c.repeat_effect().unwrap());
    assert!(!c.has_effect_preview());
    assert_eq!(c.history_position(), 1);
}

#[test]
fn repeat_commits_a_live_shape_before_the_effect() {
    let mut c = red_image();
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(c.apply_effect().unwrap());
    c.pointer_down(2., 2.).unwrap();
    c.pointer_move(10., 10.).unwrap();
    assert!(c.document().active_shape().is_some());
    let shape = c.document().composite(true);
    assert!(c.repeat_effect().unwrap());
    assert_eq!(c.history_position(), 3);
    assert_eq!(c.history_steps()[2].label, HistoryLabel::Rectangle);
    assert_eq!(c.history_steps()[3].label, HistoryLabel::InvertColors);
    assert!(c.undo().unwrap());
    assert_eq!(c.document().composite(false), shape);
}

fn operation(label: HistoryLabel) -> &'static dyn Effect {
    effects()
        .iter()
        .copied()
        .find(|op| op.history_label() == label)
        .unwrap()
}

#[test]
#[ignore = "release timing for a 4096 x 4096 blur"]
fn measure_parallel_blur() {
    use std::time::Instant;
    let mut source = PixelStore::new(4096, 4096, RED);
    for y in 0..4096 {
        for x in (y % 2..4096).step_by(2) {
            source.set(x, y, CYAN).unwrap();
        }
    }
    let effect = operation(HistoryLabel::GaussianBlur);
    let params = validate(
        effect.schema(),
        &[ParamValue::Int(20), ParamValue::Choice(0)],
    )
    .unwrap();
    let parallel = ParallelRenderer::default();
    let start = Instant::now();
    let serial = SerialRenderer
        .render(effect, &params, &source, None)
        .unwrap();
    let elapsed = start.elapsed();
    let start = Instant::now();
    let result = parallel.render(effect, &params, &source, None).unwrap();
    eprintln!(
        "{} logical CPUs, serial {elapsed:?}, parallel {:?}",
        std::thread::available_parallelism().unwrap(),
        start.elapsed()
    );
    assert_eq!(serial, result);
}

fn selected_render(
    effect: &'static dyn Effect,
    values: &[ParamValue],
    renderer: &dyn EffectRenderer,
) -> (Vec<Color>, Vec<Color>) {
    use hoshi_core::{Document, SelectionArea, SelectionMode};
    let mut source = PixelStore::new(700, 500, RED);
    for (x, y) in [(127, 120), (255, 255), (388, 102), (639, 383), (670, 470)] {
        source.set(x, y, Color::rgba(10, 90, 200, 128)).unwrap();
    }
    let mut doc = Document::from_pixels(700, 500, 96., source).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 31.,
            y: 57.,
            width: 649.,
            height: 426.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let before = doc.undo_len();
    let params = validate(effect.schema(), values).unwrap();
    doc.begin_effect_with(effect, params, renderer).unwrap();
    let preview = doc.try_composite(true).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    (preview, doc.layers()[0].pixels().try_to_vec().unwrap())
}

#[test]
fn selected_effects_match_serial_preview_and_commit_at_every_worker_count() {
    use ParamValue::{Choice, Float, Int};
    for (effect, values) in [
        (
            operation(HistoryLabel::GaussianBlur),
            vec![Int(12), Choice(0)],
        ),
        (operation(HistoryLabel::Median), vec![Int(5), Int(50)]),
        (
            adjustment(HistoryLabel::HueSaturation),
            vec![Int(-45), Int(150), Int(20)],
        ),
        (
            operation(HistoryLabel::AddNoise),
            vec![Int(64), Int(100), Float(100.), Int(42)],
        ),
    ] {
        let expected = selected_render(effect, &values, &SerialRenderer);
        for count in [1, 2, 3, 8] {
            let renderer = ParallelRenderer::new(std::num::NonZeroUsize::new(count).unwrap());
            let actual = selected_render(effect, &values, &renderer);
            assert!(actual == expected, "{:?} with {count} threads", effect.id());
        }
    }
}

#[test]
fn insufficient_parallel_output_budget_preserves_document_and_history() {
    use hoshi_core::{Document, TILE_SIZE, configure_memory_budget, memory_usage};
    // Isolate the process-wide budget from other tests.
    const CHILD: &str = "HOSHI_PARALLEL_BUDGET_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "effects::insufficient_parallel_output_budget_preserves_document_and_history",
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
    let mut source = PixelStore::new(700, 500, RED);
    for x in (0..700).step_by(TILE_SIZE as usize) {
        source.set(x, 0, CYAN).unwrap();
    }
    let mut c = red_image();
    c.replace_document(Document::from_pixels(700, 500, 96., source).unwrap());
    let before = c.document().composite(false);
    let usage = memory_usage();
    let budget = hoshi_core::memory_budget();
    configure_memory_budget(usage + 4 * u64::from(TILE_SIZE).pow(2) * 4).unwrap();
    let effect = adjustment(HistoryLabel::InvertColors);
    assert_eq!(
        c.begin_effect(effect, defaults(effect.schema())),
        Err(ControllerError::Core(Error::MemoryLimit))
    );
    assert!(!c.has_effect_preview());
    assert_eq!(c.history_position(), 0);
    assert_eq!(c.history_steps().len(), 1);
    assert_eq!(memory_usage(), usage);
    configure_memory_budget(budget).unwrap();
    assert_eq!(c.document().composite(false), before);
}

#[test]
fn lowest_failing_chunk_wins_in_supplied_order() {
    use hoshi_core::TILE_SIZE;
    use hoshi_core::effects::{Category, EffectId, Params, SourceView, TileBuf};

    struct Fail;
    impl Effect for Fail {
        fn id(&self) -> EffectId {
            EffectId("test.fail")
        }
        fn history_label(&self) -> HistoryLabel {
            HistoryLabel::GaussianBlur
        }
        fn category(&self) -> Category {
            Category::Blur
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
            _: &mut TileBuf,
        ) -> Result<(), EffectError> {
            match src.tile_rect().0 {
                0 => Err(EffectError::MemoryLimit),
                TILE_SIZE => Err(EffectError::InvalidParameter { param: "first" }),
                _ => Ok(()),
            }
        }
    }
    let renderer = ParallelRenderer::new(std::num::NonZeroUsize::new(3).unwrap());
    let source = PixelStore::new(3 * TILE_SIZE, 1, RED);
    assert_eq!(
        renderer.render(
            &Fail,
            &defaults(&[]),
            &source,
            Some(&[(2, 0), (1, 0), (0, 0)])
        ),
        Err(EffectError::InvalidParameter { param: "first" })
    );
}

fn gray(value: u8) -> Color {
    Color::rgba(value, value, value, 255)
}

fn gray_ramp() -> hoshi_core::Document {
    let pixels = PixelStore::from_vec(3, 1, vec![gray(50), gray(100), gray(150)]).unwrap();
    hoshi_core::Document::from_pixels(3, 1, 96., pixels).unwrap()
}

#[test]
fn levels_auto_reads_the_effect_source_without_changing_preview_or_history() {
    let mut c = red_image();
    c.replace_document(gray_ramp());
    begin(&mut c, HistoryLabel::InvertColors);
    let preview = c.document().composite(true);
    let undo = c.document().undo_len();
    let source = c.document().effect_source().unwrap();
    assert_eq!(
        c.effect_histogram().unwrap(),
        hoshi_core::effects::rgb_histogram(&source)
    );
    assert_eq!(
        c.levels_auto_params().unwrap(),
        hoshi_core::effects::levels_auto_params(&source)
    );
    assert_eq!(c.document().composite(true), preview);
    assert_eq!(c.document().undo_len(), undo);
}

#[test]
fn auto_level_commits_one_step_and_repeat_reuses_the_endpoints() {
    let mut c = red_image();
    c.replace_document(gray_ramp());
    let original = c.document().composite(false);
    assert!(c.auto_level().unwrap());
    assert_eq!(c.document().undo_len(), 1);
    assert_eq!(c.history_steps()[1].label, HistoryLabel::AutoLevel);
    let stretched = vec![gray(0), gray(128), gray(255)];
    assert_eq!(c.document().composite(false), stretched);
    assert!(c.repeat_effect().unwrap());
    assert_eq!(
        c.document().composite(false),
        vec![gray(0), gray(199), gray(255)]
    );
    assert!(c.undo().unwrap());
    assert_eq!(c.document().composite(false), stretched);
    assert!(c.undo().unwrap());
    assert_eq!(c.document().composite(false), original);
}

#[test]
fn auto_level_skips_identity_and_repeat_replays_the_stored_params() {
    let pixels = PixelStore::from_vec(2, 2, vec![gray(0), gray(255), gray(255), gray(0)]).unwrap();
    let mut c = red_image();
    c.replace_document(hoshi_core::Document::from_pixels(2, 2, 96., pixels).unwrap());

    assert!(!c.auto_level().unwrap());
    assert!(!c.has_effect_preview());
    assert_eq!(c.document().undo_len(), 0);
    assert_eq!(
        c.last_effect().unwrap().history_label(),
        HistoryLabel::AutoLevel
    );

    // Cover both black squares so recomputing would stretch gray to black.
    c.set_tool(Tool::Pencil).unwrap();
    c.set_primary_color(gray(128)).unwrap();
    c.pointer_down(0., 0.).unwrap();
    c.pointer_move(1., 1.).unwrap();
    c.pointer_up().unwrap();
    let painted = vec![gray(128), gray(255), gray(255), gray(128)];
    assert_eq!(c.document().composite(false), painted);
    assert!(!c.repeat_effect().unwrap());
    assert_eq!(c.document().composite(false), painted);
    assert_eq!(c.document().undo_len(), 1);
}

#[test]
fn auto_level_uniform_layer_has_no_history_entry() {
    let mut c = red_image();
    assert!(!c.auto_level().unwrap());
    assert!(!c.has_effect_preview());
    assert_eq!(c.document().undo_len(), 0);
}

#[test]
fn auto_level_samples_the_whole_layer_but_only_changes_the_selection() {
    use hoshi_core::{SelectionArea, SelectionMode};
    let mut doc = gray_ramp();
    doc.select(
        SelectionArea::Rectangle {
            x: 1.,
            y: 0.,
            width: 1.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let mut c = red_image();
    c.replace_document(doc);
    assert!(c.auto_level().unwrap());
    assert_eq!(
        c.document().composite(false),
        vec![gray(50), gray(128), gray(150)]
    );
}

#[test]
fn auto_level_samples_the_layer_after_committing_a_live_rectangle() {
    let mut live = red_image();
    let mut committed = red_image();
    for c in [&mut live, &mut committed] {
        c.set_primary_color(gray(100)).unwrap();
        c.pointer_down(2., 2.).unwrap();
        c.pointer_move(10., 10.).unwrap();
        assert!(c.document().active_shape().is_some());
        assert_eq!(c.document().undo_len(), 0);
    }

    committed.pointer_up().unwrap();
    committed.commit().unwrap();
    assert!(committed.auto_level().unwrap());
    assert!(live.auto_level().unwrap());
    assert_eq!(
        live.document().composite(false),
        committed.document().composite(false)
    );
    assert_eq!(live.document().undo_len(), 2);
    assert_eq!(live.history_steps()[1].label, HistoryLabel::Rectangle);
    assert_eq!(live.history_steps()[2].label, HistoryLabel::AutoLevel);
}
