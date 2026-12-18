use ParamValue::*;
use hoshi_core::{Color, effects::*};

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
            "adjust.invert-colors"
        ]
    );
    for op in ops {
        assert_eq!(op.category(), Category::Adjustment);
        assert_eq!(
            op.apply(&defaults(op.schema()), Color::rgba(1, 2, 3, 0)),
            Color::TRANSPARENT
        );
    }
}

#[test]
fn invert_twice() {
    let op = adjustments()[2];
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
