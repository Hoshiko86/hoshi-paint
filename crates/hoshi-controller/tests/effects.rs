use hoshi_controller::{Color, Controller, ControllerError, HistoryLabel, Tool};
use hoshi_core::effects::{
    Effect, EffectError, ParamKind, ParamSpec, ParamValue, adjustments, defaults, effects, validate,
};
use hoshi_core::{Error, PixelStore};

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

#[test]
fn floating_pixels_are_finished_before_preview() {
    let mut c = red_image();
    c.paste(&PixelStore::new(4, 4, CYAN)).unwrap();
    assert!(c.has_floating());
    begin(&mut c, HistoryLabel::InvertColors);
    assert!(!c.has_floating());
    assert_eq!(c.document().composite(true)[0], RED);
    c.cancel_effect();
    assert_eq!(c.document().composite(false)[0], CYAN);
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
