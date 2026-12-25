use ParamValue::*;
use hoshi_core::{
    Color, PixelStore,
    effects::{
        self, Category, EffectError, EffectId, ParamKind, ParamSpec, ParamValue, Params,
        SourceView, TileBuf, adjustments, defaults, render_layer, validate,
    },
};
use hoshi_core::{Document, HistoryLabel, SelectionArea, SelectionMode};

const SCHEMA: &[ParamSpec] = &[
    ParamSpec {
        id: "amount",
        kind: ParamKind::Int {
            min: -1,
            max: 1,
            default: 1,
        },
    },
    ParamSpec {
        id: "scale",
        kind: ParamKind::Float {
            min: 0.,
            max: 1.,
            default: 0.5,
            step: 0.1,
        },
    },
    ParamSpec {
        id: "enabled",
        kind: ParamKind::Bool { default: true },
    },
    ParamSpec {
        id: "mode",
        kind: ParamKind::Choice {
            options: &["a", "b"],
            default: 1,
        },
    },
];

#[test]
fn schema_defaults_and_accessors() {
    let p = defaults(SCHEMA);
    let values = [
        Int(p.int(0).unwrap()),
        Float(p.float(1).unwrap()),
        Bool(p.bool(2).unwrap()),
        Choice(p.choice(3).unwrap()),
    ];
    assert_eq!(values, [Int(1), Float(0.5), Bool(true), Choice(1)]);
    assert_eq!(validate(SCHEMA, &values), Ok(p));
    let p = defaults(SCHEMA);
    for index in [4, 1] {
        assert_eq!(p.int(index), None);
    }
    for index in [4, 0] {
        assert_eq!(p.float(index), None);
        assert_eq!(p.bool(index), None);
        assert_eq!(p.choice(index), None);
    }
}

#[test]
fn schema_errors() {
    assert_eq!(
        validate(SCHEMA, &[]),
        Err(EffectError::ParameterCount {
            expected: 4,
            found: 0
        })
    );
    for (index, value, param) in [
        (0, Int(-2), "amount"),
        (0, Int(2), "amount"),
        (1, Float(-0.1), "scale"),
        (1, Float(1.1), "scale"),
        (1, Float(f64::NAN), "scale"),
        (1, Float(f64::INFINITY), "scale"),
        (1, Float(f64::NEG_INFINITY), "scale"),
        (2, Int(1), "enabled"),
        (3, Choice(2), "mode"),
    ] {
        let mut values = [Int(1), Float(0.5), Bool(true), Choice(1)];
        values[index] = value;
        assert_eq!(
            validate(SCHEMA, &values),
            Err(EffectError::InvalidParameter { param })
        );
    }
}

#[test]
fn menu_and_transparency() {
    let ops = adjustments();
    assert_eq!(
        ops.iter().map(|op| op.id().0).collect::<Vec<_>>(),
        [
            "adjust.black-and-white",
            "adjust.brightness-contrast",
            "adjust.invert-alpha",
            "adjust.invert-colors",
            "adjust.posterize",
            "adjust.sepia",
        ]
    );
    for op in ops {
        assert_eq!(op.category(), Category::Adjustment);
        let expected = match op.id().0 {
            "adjust.invert-alpha" => Color::rgba(1, 2, 3, 255),
            _ => Color::TRANSPARENT,
        };
        assert_eq!(
            op.apply(&defaults(op.schema()), Color::rgba(1, 2, 3, 0)),
            expected
        );
    }
}

#[test]
fn invert_alpha_preserves_stored_rgb_and_is_its_own_inverse() {
    let op = adjustments()[2];
    let params = validate(op.schema(), &[]).unwrap();
    for (alpha, expected) in [(255, 0), (0, 255), (128, 127)] {
        let original = Color::rgba(12, 34, 56, alpha);
        let inverted = op.apply(&params, original);
        assert_eq!(inverted, Color::rgba(12, 34, 56, expected));
        assert_eq!(op.apply(&params, inverted), original);
    }
}

#[test]
fn invert_alpha_commits_only_the_selection_in_one_history_step() {
    let original = Color::rgba(12, 34, 56, 255);
    let pixels = PixelStore::new(2, 1, original);
    let mut doc = Document::from_pixels(2, 1, 96., pixels).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let before = doc.undo_len();
    let op = &adjustments()[2];
    doc.begin_effect(op, defaults(op.schema())).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::InvertAlpha
    );
    let pixels = doc.layers()[0].pixels();
    assert_eq!(pixels.get(0, 0), Color::rgba(12, 34, 56, 0));
    assert_eq!(pixels.get(1, 0), original);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(0, 0), original);
}

#[test]
fn invert_twice() {
    let op = adjustments()[3];
    let p = validate(op.schema(), &[]).unwrap();
    for a in [1, 127, 255] {
        for r in 0..=255u8 {
            let c = Color::rgba(r, 255 - r, r.rotate_left(1), a);
            let inverted = op.apply(&p, c);
            assert_eq!(inverted, Color::rgba(!c.r, !c.g, !c.b, a));
            assert_eq!(op.apply(&p, inverted), c);
        }
    }
}

#[test]
fn integer_luma() {
    let op = adjustments()[0];
    let p = validate(op.schema(), &[]).unwrap();
    for (r, g, b, i) in [
        (255, 0, 0, 76),
        (0, 255, 0, 149),
        (0, 0, 255, 29),
        (255, 255, 255, 255),
        (0, 0, 0, 0),
        (100, 150, 200, 140),
    ] {
        assert_eq!(
            op.apply(&p, Color::rgba(r, g, b, 53)),
            Color::rgba(i, i, i, 53)
        );
    }
}

#[test]
fn neutral_grid() {
    let op = adjustments()[1];
    let p = defaults(op.schema());
    assert_eq!(p, validate(op.schema(), &[Int(0), Int(0)]).unwrap());
    for r in (0..=255).step_by(17) {
        for g in (0..=255).step_by(17) {
            for b in (0..=255).step_by(17) {
                let c = Color::rgba(r, g, b, 101);
                assert_eq!(op.apply(&p, c), c);
            }
        }
    }
}

#[test]
fn brightness_contrast() {
    let op = adjustments()[1];
    let c = Color::rgba(100, 150, 200, 83);
    for (brightness, contrast, r, g, b) in [
        (100, 0, 200, 250, 255),
        (-100, 0, 0, 50, 100),
        (-13, 100, 0, 0, 0),
        (-12, 100, 255, 255, 255),
        (0, -100, 87, 137, 187),
        (30, -100, 117, 167, 217),
        // I = 140. Half contrast gives 6 - 13 + 10, double gives 46 - 13.
        (10, -50, 103, 153, 203),
        (10, 50, 133, 183, 233),
        (-14, 40, 86, 136, 186),
    ] {
        let p = validate(op.schema(), &[Int(brightness), Int(contrast)]).unwrap();
        assert_eq!(op.apply(&p, c), Color::rgba(r, g, b, 83));
    }
}

#[test]
fn rendered_adjustments_match_individual_pixels() {
    let mut source = PixelStore::new(259, 131, Color::rgba(15, 96, 213, 100));
    for y in 0..source.height() {
        for x in 120..135 {
            source
                .set(x, y, Color::rgba(x as u8, y as u8, 31, (x + y) as u8))
                .unwrap();
        }
    }
    source.set(258, 130, Color::rgba(1, 2, 3, 0)).unwrap();
    for &op in adjustments() {
        let effect: &dyn effects::Effect = &op;
        assert_eq!(effect.id(), op.id());
        assert_eq!(effect.category(), op.category());
        let values: &[ParamValue] = match op.id().0 {
            "adjust.brightness-contrast" => &[Int(17), Int(-30)],
            "adjust.posterize" => &[Int(2), Int(64), Int(16)],
            "adjust.sepia" => &[Int(50)],
            _ => &[],
        };
        let params = validate(op.schema(), values).unwrap();
        assert_eq!(effect.halo(&params), 0);
        let output = render_layer(effect, &params, &source).unwrap();
        assert_eq!(output.background(), op.apply(&params, source.background()));
        for y in 0..source.height() {
            for x in 0..source.width() {
                assert_eq!(output.get(x, y), op.apply(&params, source.get(x, y)));
            }
        }
    }
}

#[test]
fn huge_adjusted_layer_stays_sparse() {
    let mut source = PixelStore::new(262_144, 262_144, Color::TRANSPARENT);
    let op = adjustments()[3];
    let params = defaults(op.schema());
    let empty = render_layer(&op, &params, &source).unwrap();
    assert!(empty.is_uniform());
    assert_eq!(empty.background(), Color::TRANSPARENT);
    let edge = 262_143;
    source.set(edge, edge, Color::rgba(1, 2, 3, 4)).unwrap();
    let output = render_layer(&op, &params, &source).unwrap();
    assert_eq!(output.tile_positions().count(), 1);
    assert_eq!(output.get(edge, edge), Color::rgba(254, 253, 252, 4));
    source.set(edge, edge, Color::TRANSPARENT).unwrap();
    assert!(render_layer(&op, &params, &source).unwrap().is_uniform());
}

struct Shift;

impl effects::Effect for Shift {
    fn history_label(&self) -> HistoryLabel {
        HistoryLabel::InvertColors
    }
    fn id(&self) -> EffectId {
        EffectId("test.shift")
    }
    fn category(&self) -> Category {
        Category::Adjustment
    }
    fn schema(&self) -> &'static [ParamSpec] {
        &[]
    }
    fn halo(&self, _: &Params) -> u32 {
        2
    }
    fn render(
        &self,
        _: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        assert_eq!(src.halo(), 2);
        let (left, top, right, bottom) = src.tile_rect();
        for (x, y, pixel) in out.pixels_mut() {
            assert!((left..right).contains(&x) && (top..bottom).contains(&y));
            *pixel = src.get(i64::from(x) - 2, i64::from(y) + 2);
        }
        Ok(())
    }
}

#[test]
fn halo_crosses_seams_and_clamps_at_canvas_edges() {
    let mut source = PixelStore::new(131, 131, Color::TRANSPARENT);
    let color = Color::rgba(10, 20, 30, 40);
    source.set(0, 130, color).unwrap();
    source.set(127, 128, color).unwrap();
    let output = render_layer(&Shift, &defaults(&[]), &source).unwrap();
    assert_eq!(output.get(0, 130), color);
    assert_eq!(output.get(129, 126), color);
    assert_eq!(output.get(127, 128), Color::TRANSPARENT);
}

#[test]
fn parameters_from_another_schema_are_checked_before_rendering() {
    let source = PixelStore::new(1, 1, Color::TRANSPARENT);
    let params = validate(SCHEMA, &[Int(1), Float(0.5), Bool(true), Choice(1)]).unwrap();
    assert!(matches!(
        render_layer(&Shift, &params, &source),
        Err(EffectError::ParameterCount {
            expected: 0,
            found: 4
        })
    ));
}

#[test]
fn posterize_tables_and_independent_channels() {
    let op = adjustments()[4];
    let params = defaults(op.schema());
    for (v, expected) in [
        (0, 0),
        (15, 0),
        (16, 17),
        (17, 17),
        (100, 102),
        (128, 136),
        (200, 204),
        (254, 255),
        (255, 255),
    ] {
        let pixel = op.apply(&params, Color::rgba(v, v, v, 73));
        assert_eq!(pixel, Color::rgba(expected, expected, expected, 73));
    }
    let mixed = validate(op.schema(), &[Int(2), Int(64), Int(16)]).unwrap();
    for (red, expected) in [(127, 0), (128, 255)] {
        let pixel = op.apply(&mixed, Color::rgba(red, 128, 128, 73));
        assert_eq!(pixel, Color::rgba(expected, 129, 136, 73));
    }
    for (index, spec) in op.schema().iter().enumerate() {
        for invalid in [1, 65] {
            let mut values = [Int(16); 3];
            values[index] = Int(invalid);
            assert_eq!(
                validate(op.schema(), &values),
                Err(EffectError::InvalidParameter { param: spec.id })
            );
        }
    }
}

#[test]
fn sepia_curves_and_blending() {
    let op = adjustments()[5];
    let full = defaults(op.schema());
    let zero = validate(op.schema(), &[Int(0)]).unwrap();
    for ((r, g, b), (red, green, blue)) in [
        ((128, 128, 128), (146, 128, 111)),
        ((200, 100, 50), (143, 124, 107)),
        ((10, 20, 30), (30, 18, 10)),
        ((255, 0, 0), (96, 76, 59)),
        ((255, 255, 255), (255, 255, 255)),
        ((0, 0, 0), (0, 0, 0)),
    ] {
        let src = Color::rgba(r, g, b, 71);
        assert_eq!(op.apply(&full, src), Color::rgba(red, green, blue, 71));
        assert_eq!(op.apply(&zero, src), src);
    }
    for i in 0..=255 {
        assert_eq!(op.apply(&full, Color::rgba(i, i, i, 255)).g, i);
    }
    let half = validate(op.schema(), &[Int(50)]).unwrap();
    let pixel = op.apply(&half, Color::rgba(200, 100, 50, 71));
    assert_eq!(pixel, Color::rgba(172, 112, 79, 71));
}

#[test]
fn posterize_and_sepia_commit_only_the_selection_in_one_step() {
    for (index, label, expected) in [
        (4, HistoryLabel::Posterize, Color::rgba(204, 102, 51, 255)),
        (5, HistoryLabel::Sepia, Color::rgba(143, 124, 107, 255)),
    ] {
        let original = Color::rgba(200, 100, 50, 255);
        let pixels = PixelStore::new(2, 1, original);
        let mut doc = Document::from_pixels(2, 1, 96., pixels).unwrap();
        doc.select(
            SelectionArea::Rectangle {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        let before = doc.undo_len();
        let op = &adjustments()[index];
        doc.begin_effect(op, defaults(op.schema())).unwrap();
        assert!(doc.commit_effect().unwrap());
        assert_eq!(doc.undo_len(), before + 1);
        assert_eq!(doc.history_step(before + 1).unwrap().label, label);
        let pixels = doc.layers()[0].pixels();
        assert_eq!(pixels.get(0, 0), expected);
        assert_eq!(pixels.get(1, 0), original);
        assert!(doc.undo().unwrap());
        assert_eq!(doc.layers()[0].pixels().get(0, 0), original);
        assert!(doc.redo().unwrap());
        assert_eq!(doc.history_step(before + 1).unwrap().label, label);
    }
}
