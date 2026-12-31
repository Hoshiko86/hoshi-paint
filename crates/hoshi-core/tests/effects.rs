use ParamValue::*;
use hoshi_core::{
    Color, PixelStore,
    effects::{
        self, Category, CurvePoints, EffectError, EffectId, ParamKind, ParamLink, ParamSpec,
        ParamValue, Params, SourceView, TileBuf, adjustments, defaults, render_layer, validate,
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
        (0, Curve(CurvePoints::IDENTITY), "amount"),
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
            "adjust.auto-level",
            "adjust.black-and-white",
            "adjust.brightness-contrast",
            "adjust.hue-saturation",
            "adjust.invert-alpha",
            "adjust.invert-colors",
            "adjust.levels",
            "adjust.posterize",
            "adjust.sepia",
            "adjust.curves",
            "adjust.exposure",
            "adjust.temperature-tint",
        ]
    );
    let hidden = Color::rgba(1, 2, 3, 0);
    for op in ops {
        assert_eq!(op.category(), Category::Adjustment);
        let expected = match op.id().0 {
            "adjust.invert-alpha" => Color::rgba(1, 2, 3, 255),
            _ => hidden,
        };
        assert_eq!(op.apply(&defaults(op.schema()), hidden), expected);
    }
}

fn check_linear_gains(op: &dyn effects::PixelOp, values: &[ParamValue], stops: [f64; 3]) {
    let params = validate(op.schema(), values).unwrap();
    assert!(op.channel_tables(&params).is_some());
    let decode = blur_decode_table();
    let scale = |v: u8, ev: f64| {
        let l = (decode[usize::from(v)] * ev.exp2()).clamp(0., 1.);
        let s = if l <= 0.0031308 {
            l * 12.92
        } else {
            1.055 * l.powf(1. / 2.4) - 0.055
        };
        hoshi_core::convert::saturating_u8((s * 255.).round())
    };
    let mut source = PixelStore::new(256, 4, Color::rgba(0, 0, 0, 0));
    for (y, alpha) in (0..4).zip([0, 1, 128, 255]) {
        for v in 0..=u8::MAX {
            let c = Color::rgba(v, 255 - v, v.rotate_left(1), alpha);
            source.set(u32::from(v), y, c).unwrap();
        }
    }
    let output = render_layer(&op, &params, &source).unwrap();
    let [r, g, b] = stops;
    for y in 0..source.height() {
        for x in 0..source.width() {
            let c = source.get(x, y);
            let expected = if c.a == 0 {
                c
            } else {
                Color::rgba(scale(c.r, r), scale(c.g, g), scale(c.b, b), c.a)
            };
            assert_eq!(op.apply(&params, c), expected, "{values:?} {c:?}");
            assert_eq!(output.get(x, y), expected, "{values:?} {c:?}");
        }
    }
}

#[test]
fn channel_tables_match_linear_gain_formulas() {
    for ev in [-4., -1.25, 0.5, 4.] {
        check_linear_gains(adjustments()[10], &[Float(ev)], [ev; 3]);
    }
    for (temperature, tint) in [(-100, 100), (35, -60), (100, 0)] {
        let t = f64::from(temperature) / 100.;
        let m = f64::from(tint) / 100.;
        check_linear_gains(
            adjustments()[11],
            &[Int(temperature), Int(tint)],
            [0.5 * t, -0.5 * m, -0.5 * t],
        );
    }
}

#[test]
fn channel_tables_skip_identity_and_other_adjustments() {
    for &op in adjustments() {
        assert!(op.channel_tables(&defaults(op.schema())).is_none());
        if !matches!(op.id().0, "adjust.exposure" | "adjust.temperature-tint") {
            assert!(op.channel_tables(&adjustment_params(op)).is_none());
        }
    }
}

#[test]
fn zero_temperature_and_tint_preserve_every_pixel() {
    let op = adjustments()[11];
    let params = validate(op.schema(), &[Int(0), Int(0)]).unwrap();
    let mut source = PixelStore::new(2, 2, Color::rgba(128, 64, 0, 255));
    source.set(1, 0, Color::rgba(200, 100, 50, 77)).unwrap();
    source.set(0, 1, Color::rgba(10, 20, 30, 0)).unwrap();
    let output = render_layer(&op, &params, &source).unwrap();
    for y in 0..source.height() {
        for x in 0..source.width() {
            assert_eq!(output.get(x, y), source.get(x, y));
        }
    }
}

#[test]
fn temperature_and_tint_scale_linear_channels_and_preserve_alpha() {
    let op = adjustments()[11];
    let apply = |temperature, tint, pixel| {
        let params = validate(op.schema(), &[Int(temperature), Int(tint)]).unwrap();
        op.apply(&params, pixel)
    };
    let gray = Color::rgba(128, 128, 128, 255);
    assert_eq!(apply(100, 0, gray), Color::rgba(150, 128, 109, 255));
    assert_eq!(apply(-100, 0, gray), Color::rgba(109, 128, 150, 255));
    assert_eq!(apply(0, 100, gray), Color::rgba(128, 109, 128, 255));
    assert_eq!(apply(0, -100, gray), Color::rgba(128, 150, 128, 255));
    assert_eq!(apply(100, 100, Color::rgba(200, 100, 50, 77)).a, 77);
    let hidden = Color::rgba(10, 20, 30, 0);
    assert_eq!(apply(100, -100, hidden), hidden);
}

#[test]
fn zero_exposure_preserves_every_pixel() {
    let op = &adjustments()[10];
    let mut source = PixelStore::new(2, 2, Color::rgba(128, 64, 0, 255));
    source.set(1, 0, Color::rgba(200, 100, 50, 77)).unwrap();
    source.set(0, 1, Color::rgba(10, 20, 30, 0)).unwrap();
    let output = render_layer(op, &defaults(op.schema()), &source).unwrap();
    for y in 0..source.height() {
        for x in 0..source.width() {
            assert_eq!(output.get(x, y), source.get(x, y));
        }
    }
}

#[test]
fn exposure_scales_linear_light_and_preserves_alpha() {
    let op = adjustments()[10];
    let up = validate(op.schema(), &[Float(1.)]).unwrap();
    let down = validate(op.schema(), &[Float(-1.)]).unwrap();
    let mid = Color::rgba(128, 64, 0, 255);
    assert_eq!(op.apply(&up, mid), Color::rgba(176, 90, 0, 255));
    let white = Color::rgba(255, 255, 255, 255);
    assert_eq!(op.apply(&up, white), white);
    let hidden = Color::rgba(10, 20, 30, 0);
    assert_eq!(op.apply(&up, hidden), hidden);
    let pixel = Color::rgba(200, 100, 50, 77);
    assert_eq!(op.apply(&up, pixel).a, 77);
    let darker = op.apply(&down, pixel);
    assert_eq!(darker.a, 77);
    assert!(darker.r < pixel.r && darker.g < pixel.g && darker.b < pixel.b);
}

#[test]
fn gray_ramp_is_monotonic_in_exposure() {
    let op = adjustments()[10];
    let stops = [-4., -1., 0., 0.01, 1., 4.].map(|ev| validate(op.schema(), &[Float(ev)]).unwrap());
    for gray in 0..=255 {
        let pixel = Color::rgba(gray, gray, gray, 255);
        assert!(stops.iter().map(|p| op.apply(p, pixel).r).is_sorted());
    }
}

#[test]
fn invert_alpha_reveals_original_color_after_adjustments() {
    let hidden = Color::rgba(10, 80, 45, 0);
    let invert_alpha = adjustments()[4];
    let params = defaults(invert_alpha.schema());
    for &op in adjustments() {
        if op.id() == invert_alpha.id() {
            continue;
        }
        let adjusted = op.apply(&adjustment_params(op), hidden);
        assert_eq!(adjusted, hidden, "{}", op.id().0);
        assert_eq!(
            invert_alpha.apply(&params, adjusted),
            Color::rgba(10, 80, 45, 255),
            "{}",
            op.id().0
        );
    }
}

#[test]
fn auto_level_stretches_visible_channels_and_preserves_alpha() {
    let source = median_source();
    let params = effects::auto_level_params(&source);
    let op = effects::auto_level_effect();
    assert_eq!(
        params,
        validate(op.schema(), &[0, 170, 0, 86, 120, 200].map(Int)).unwrap()
    );
    let output = render_layer(op, &params, &source).unwrap();
    let expected = [
        [
            (0, 0, 255, 255),
            (56, 15, 191, 128),
            (74, 20, 160, 0),
            (167, 133, 64, 255),
            (222, 237, 0, 64),
        ],
        [
            (17, 9, 255, 128),
            (48, 8, 180, 0),
            (128, 68, 128, 255),
            (183, 142, 64, 64),
            (239, 246, 0, 255),
        ],
        [
            (22, 6, 200, 0),
            (89, 33, 191, 255),
            (144, 77, 128, 64),
            (200, 151, 64, 255),
            (255, 255, 0, 128),
        ],
        [
            (50, 27, 255, 255),
            (105, 42, 191, 64),
            (161, 86, 128, 255),
            (216, 160, 64, 128),
            (181, 89, 120, 0),
        ],
    ];
    assert_eq!(
        output.to_vec(),
        expected
            .into_iter()
            .flatten()
            .map(|(r, g, b, a)| Color::rgba(r, g, b, a))
            .collect::<Vec<_>>()
    );
}

#[test]
fn auto_level_preserves_channels_with_out_of_range_endpoints() {
    const WIDE: ParamSpec = ParamSpec {
        id: "endpoint",
        kind: ParamKind::Int {
            min: i32::MIN,
            max: i32::MAX,
            default: 0,
        },
    };
    let op = adjustments()[0];
    for (low, high) in [(i32::MIN, i32::MAX), (i32::MIN, 0), (0, i32::MAX)] {
        let params = validate(&[WIDE; 6], &[low, high, 0, 100, 0, 255].map(Int)).unwrap();
        assert_eq!(
            op.apply(&params, Color::rgba(42, 100, 75, 128)),
            Color::rgba(42, 255, 75, 128)
        );
    }
}

#[test]
fn auto_level_uniform_and_empty_layers_are_exact_identities() {
    let op = effects::auto_level_effect();
    for color in [
        Color::rgba(32, 60, 90, 123),
        Color::TRANSPARENT,
        Color::rgba(12, 34, 56, 0),
    ] {
        let source = PixelStore::new(300, 300, color);
        let params = effects::auto_level_params(&source);
        assert_eq!(params, defaults(op.schema()));
        assert_eq!(
            render_layer(op, &params, &source).unwrap().to_vec(),
            source.to_vec()
        );
    }
}

#[test]
fn auto_level_counts_sparse_background_and_excludes_exact_half_percent_tails() {
    let mut sparse = PixelStore::new(300, 300, Color::rgba(10, 20, 30, 255));
    for i in 0..901 {
        let red = if i < 450 { 250 } else { 150 };
        sparse
            .set(i % 100, i / 100, Color::rgba(red, 20, 10, 1))
            .unwrap();
    }
    let mut dense = PixelStore::new(300, 300, Color::TRANSPARENT);
    for y in 0..300 {
        for x in 0..300 {
            dense.set(x, y, sparse.get(x, y)).unwrap();
        }
    }
    assert_eq!(sparse.tile_positions().count(), 1);
    assert_eq!(dense.tile_positions().count(), 9);
    let params = effects::auto_level_params(&sparse);
    assert_eq!(params, effects::auto_level_params(&dense));
    assert_eq!(
        params,
        validate(
            adjustments()[0].schema(),
            &[10, 150, 0, 255, 10, 30].map(Int)
        )
        .unwrap()
    );
}

fn curve_values(mode: usize) -> [ParamValue; 5] {
    [
        Choice(mode),
        Curve(CurvePoints::new(&[(0, 0), (64, 32), (192, 224), (255, 255)]).unwrap()),
        Curve(CurvePoints::new(&[(0, 0), (128, 192), (255, 255)]).unwrap()),
        Curve(CurvePoints::IDENTITY),
        Curve(CurvePoints::new(&[(0, 255), (255, 0)]).unwrap()),
    ]
}

#[test]
fn curve_points_validate_count_and_order() {
    let points: Vec<_> = (0..33).map(|x| (x, 255 - x)).collect();
    for len in [0, 1, 33] {
        assert!(CurvePoints::new(&points[..len]).is_err());
    }
    assert_eq!(
        CurvePoints::new(&points[..32]).unwrap().points(),
        &points[..32]
    );
    assert!(CurvePoints::new(&[(1, 0), (1, 1)]).is_err());
    assert!(CurvePoints::new(&[(0, 0), (2, 1), (1, 2)]).is_err());
    assert_eq!(CurvePoints::IDENTITY.points(), &[(0, 0), (255, 255)]);
}

#[test]
fn curves_schema_and_identity() {
    let op = adjustments()[9];
    let schema = op.schema();
    assert_eq!(
        schema.iter().map(|s| s.id).collect::<Vec<_>>(),
        ["mode", "luminosity", "red", "green", "blue"]
    );
    assert_eq!(
        schema[0].kind,
        ParamKind::Choice {
            options: &["luminosity", "rgb"],
            default: 0
        }
    );
    let params = defaults(schema);
    assert_eq!(params.choice(0), Some(0));
    assert_eq!(params.curve(0), None);
    for index in 1..=4 {
        assert_eq!(params.curve(index), Some(CurvePoints::IDENTITY));
    }
    let mut values = curve_values(1);
    values[2..].fill(Curve(CurvePoints::IDENTITY));
    let rgb = validate(schema, &values).unwrap();
    for alpha in [0, 128, 255] {
        let c = Color::rgba(33, 130, 249, alpha);
        assert_eq!(op.apply(&params, c), c);
        assert_eq!(op.apply(&rgb, c), c);
    }
    values[1] = Int(0);
    assert_eq!(
        validate(schema, &values),
        Err(EffectError::InvalidParameter {
            param: "luminosity"
        })
    );
}

#[test]
fn curves_match_rgb_and_unrounded_luminosity() {
    let op = adjustments()[9];
    let rgb = validate(op.schema(), &curve_values(1)).unwrap();
    let luminosity = validate(op.schema(), &curve_values(0)).unwrap();
    for ((r, g, b, a), (rr, rg, rb), (lr, lg, lb)) in [
        ((0, 0, 0, 255), (0, 0, 255), (0, 0, 0)),
        ((255, 255, 255, 255), (255, 255, 0), (255, 255, 255)),
        ((128, 64, 32, 255), (192, 64, 223), (99, 35, 3)),
        ((200, 100, 50, 128), (239, 100, 205), (197, 97, 47)),
        ((10, 240, 130, 0), (10, 240, 130), (10, 240, 130)),
        ((64, 128, 192, 255), (108, 128, 63), (55, 119, 183)),
    ] {
        let c = Color::rgba(r, g, b, a);
        assert_eq!(op.apply(&rgb, c), Color::rgba(rr, rg, rb, a));
        assert_eq!(op.apply(&luminosity, c), Color::rgba(lr, lg, lb, a));
    }
}

#[test]
fn curves_extend_flat_and_round_half_up() {
    let op = adjustments()[9];
    let line = Curve(CurvePoints::new(&[(20, 0), (120, 50)]).unwrap());
    let params = validate(op.schema(), &[Choice(1), line, line, line, line]).unwrap();
    assert_eq!(
        op.apply(&params, Color::rgba(0, 49, 255, 128)),
        Color::rgba(0, 15, 50, 128)
    );
}

#[test]
fn curves_clamp_spline_overshoot_before_shifting_channels() {
    let op = adjustments()[9];
    let mut values = curve_values(0);
    values[1] = Curve(CurvePoints::new(&[(0, 255), (160, 255), (255, 0)]).unwrap());
    let params = validate(op.schema(), &values).unwrap();
    assert_eq!(
        op.apply(&params, Color::rgba(150, 90, 50, 255)),
        Color::rgba(255, 242, 202, 255)
    );
}

#[test]
fn curves_commit_one_history_entry() {
    let original = Color::rgba(128, 64, 32, 255);
    let mut doc = Document::from_pixels(1, 1, 96., PixelStore::new(1, 1, original)).unwrap();
    let op = &adjustments()[9];
    let before = doc.undo_len();
    doc.begin_effect(op, validate(op.schema(), &curve_values(0)).unwrap())
        .unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::Curves
    );
    assert_eq!(
        doc.layers()[0].pixels().get(0, 0),
        Color::rgba(99, 35, 3, 255)
    );
    assert!(doc.undo().unwrap());
    assert_eq!(doc.layers()[0].pixels().get(0, 0), original);
}

#[test]
fn invert_alpha_preserves_stored_rgb_and_is_its_own_inverse() {
    let op = adjustments()[4];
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
    let op = &adjustments()[4];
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
    let op = adjustments()[5];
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

fn reference_luma(c: Color) -> f64 {
    let [r, g, b] = [c.r, c.g, c.b].map(u32::from);
    f64::from(19595 * r + 38470 * g + 7471 * b) / 65536.0
}

fn check_adjustment(index: usize, values: &[ParamValue], reference: impl Fn(Color) -> [f64; 3]) {
    let op = adjustments()[index];
    let params = validate(op.schema(), values).unwrap();
    let expected = |c: Color| {
        let [r, g, b] = reference(c).map(|v| (v.clamp(0.0, 255.0) + 0.5).floor() as u8);
        Color::rgba(r, g, b, c.a)
    };
    let grid = (0..=255).step_by(15);
    for r in grid.clone() {
        for g in grid.clone() {
            for b in grid.clone() {
                for alpha in [255, 77] {
                    let c = Color::rgba(r, g, b, alpha);
                    assert_eq!(op.apply(&params, c), expected(c), "{c:?} {values:?}");
                }
            }
        }
    }
    let background = Color::rgba(45, 120, 210, 77);
    let source = PixelStore::new(262_144, 262_144, background);
    let output = render_layer(&op, &params, &source).unwrap();
    assert!(output.is_uniform());
    assert_eq!(output.background(), expected(background));
}

#[test]
fn luma_and_sepia_match_reference() {
    check_adjustment(1, &[], |c| [reference_luma(c); 3]);
    for strength in [0, 1, 50, 100] {
        check_adjustment(8, &[Int(strength)], |c| {
            let y = reference_luma(c);
            let blend = |src: u8, target: f64| {
                let v = f64::from(src);
                v + (target - v) * f64::from(strength) / 100.0
            };
            [
                blend(c.r, 255.0 * (y / 255.0).powf(0.8)),
                blend(c.g, y),
                blend(c.b, 255.0 * (y / 255.0).powf(1.2)),
            ]
        });
    }
}

#[test]
fn brightness_contrast_matches_reference() {
    for (brightness, contrast) in [(0, 0), (20, 0), (0, 50), (-30, -40), (10, 100)] {
        check_adjustment(2, &[Int(brightness), Int(contrast)], |c| {
            let i = reference_luma(c);
            let b = f64::from(brightness);
            let k = f64::from(contrast);
            let shift = if contrast == 100 {
                return [if i + b < 128.0 { 0.0 } else { 255.0 }; 3];
            } else if contrast < 0 {
                (i - 127.0) * (k + 100.0) / 100.0 + 127.0 - i + b
            } else if contrast == 0 {
                b
            } else {
                (i - 127.0 + b) * 100.0 / (100.0 - k) + 127.0 - i
            };
            [c.r, c.g, c.b].map(|v| f64::from(v) + shift)
        });
    }
}

fn reference_rotation(rgb: [f64; 3], offset: i32) -> [f64; 3] {
    let [r, g, b] = rgb.map(|v| v / 255.0);
    let value = r.max(g).max(b);
    let range = value - r.min(g).min(b);
    if offset == 0 || range == 0.0 {
        return rgb;
    }
    let (base, difference) = if r == value {
        (0.0, g - b)
    } else if g == value {
        (2.0, b - r)
    } else {
        (4.0, r - g)
    };
    let degrees = (60.0 * (base + difference / range)).rem_euclid(360.0);
    let h = (degrees + f64::from(offset)).rem_euclid(360.0) / 60.0;
    let chroma = value * (range / value);
    let low = value - chroma;
    let high = chroma + low;
    let mid = chroma * (1.0 - (h % 2.0 - 1.0).abs()) + low;
    match h.floor() as u8 {
        0 => [high, mid, low],
        1 => [mid, high, low],
        2 => [low, high, mid],
        3 => [low, mid, high],
        4 => [mid, low, high],
        _ => [high, low, mid],
    }
    .map(|v| v * 255.0)
}

#[test]
fn hue_saturation_matches_reference() {
    for settings @ [hue, saturation, lightness] in [
        [0, 100, 0],
        [30, 100, 0],
        [0, 150, 0],
        [-90, 60, 40],
        [0, 100, -100],
    ] {
        check_adjustment(3, &settings.map(Int), |c| {
            let y = reference_luma(c);
            let rgb = [c.r, c.g, c.b].map(|v| {
                (y + (f64::from(v) - y) * f64::from(saturation) / 100.0).clamp(0.0, 255.0)
            });
            let t = f64::from(lightness.abs()) / 100.0;
            let target = if lightness > 0 { 255.0 } else { 0.0 };
            reference_rotation(rgb, hue).map(|v| v * (1.0 - t) + target * t)
        });
    }
}

#[test]
fn rounded_luma() {
    let op = adjustments()[1];
    let p = validate(op.schema(), &[]).unwrap();
    for (r, g, b, i) in [
        (255, 0, 0, 76),
        (0, 255, 0, 150),
        (0, 0, 255, 29),
        (255, 255, 255, 255),
        (0, 0, 0, 0),
        (100, 150, 200, 141),
    ] {
        assert_eq!(
            op.apply(&p, Color::rgba(r, g, b, 53)),
            Color::rgba(i, i, i, 53)
        );
    }
}

#[test]
fn neutral_grid() {
    let op = adjustments()[2];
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
    let op = adjustments()[2];
    let c = Color::rgba(100, 150, 200, 83);
    for (brightness, contrast, r, g, b) in [
        (100, 0, 200, 250, 255),
        (-100, 0, 0, 50, 100),
        (-13, 100, 0, 0, 0),
        (-12, 100, 255, 255, 255),
        (0, -100, 86, 136, 186),
        (30, -100, 116, 166, 216),
        (10, -50, 103, 153, 203),
        (10, 50, 134, 184, 234),
        (-14, 40, 86, 136, 186),
    ] {
        let p = validate(op.schema(), &[Int(brightness), Int(contrast)]).unwrap();
        assert_eq!(op.apply(&p, c), Color::rgba(r, g, b, 83));
    }
}

#[test]
fn hue_saturation_defaults_preserve_stored_rgba() {
    let op = adjustments()[3];
    let params = defaults(op.schema());
    for alpha in [0, 128, 255] {
        let original = Color::rgba(12, 34, 56, alpha);
        assert_eq!(op.apply(&params, original), original);
    }
}

#[test]
fn hue_saturation_pixels() {
    let op = adjustments()[3];
    let original = Color::rgba(200, 100, 50, 255);
    let neutral = defaults(op.schema());
    assert_eq!(
        neutral,
        validate(op.schema(), &[Int(0), Int(100), Int(0)]).unwrap()
    );
    for c in [original, Color::rgba(255, 1, 0, 17)] {
        assert_eq!(op.apply(&neutral, c), c);
    }
    let apply = |c, values: [i32; 3]| {
        let params = validate(op.schema(), &values.map(Int)).unwrap();
        op.apply(&params, c)
    };
    for (values, r, g, b) in [
        ([180, 100, 0], 50, 150, 200),
        ([-180, 100, 0], 50, 150, 200),
        ([0, 0, 0], 124, 124, 124),
        ([0, 200, 0], 255, 76, 0),
        ([0, 100, 50], 228, 178, 153),
        ([0, 100, -50], 100, 50, 25),
    ] {
        assert_eq!(
            apply(original, values),
            Color::rgba(r, g, b, 255),
            "{values:?}"
        );
    }
    assert_eq!(
        apply(Color::rgba(10, 20, 30, 128), [90, 150, 20]),
        Color::rgba(80, 56, 80, 128)
    );
    assert_eq!(
        apply(Color::rgba(10, 20, 30, 0), [90, 150, 20]),
        Color::rgba(10, 20, 30, 0)
    );
    let white = Color::rgba(255, 255, 255, 255);
    let black = Color::rgba(0, 0, 0, 255);
    assert_eq!(apply(white, [0, 100, 100]), white);
    assert_eq!(apply(black, [0, 100, -100]), black);
    assert_eq!(
        apply(Color::rgba(255, 0, 255, 17), [120, 100, 0]),
        Color::rgba(255, 255, 0, 17)
    );
}

#[test]
fn hue_saturation_keeps_fractional_hue() {
    let op = adjustments()[3];
    let lighten = validate(op.schema(), &[Int(0), Int(100), Int(1)]).unwrap();
    let gradient = |g| op.apply(&lighten, Color::rgba(255, g, 0, 255));
    for g in 0..=4 {
        assert_eq!(gradient(g), Color::rgba(255, g + 3, 3, 255));
    }

    let rotate = validate(op.schema(), &[Int(30), Int(100), Int(0)]).unwrap();
    assert_eq!(
        op.apply(&rotate, Color::rgba(255, 3, 0, 255)),
        Color::rgba(255, 131, 0, 255)
    );

    let mut greens: Vec<_> = (0..=255).map(|g| gradient(g).g).collect();
    assert!(greens.is_sorted());
    greens.dedup();
    // At lightness +1, round(0.99 * g + 2.55) spans 3..=255.
    assert_eq!(greens.len(), 253, "expected every green value in 3..=255");
}

#[test]
fn hue_saturation_rejects_out_of_range_parameters() {
    let schema = adjustments()[3].schema();
    for (values, param) in [
        ([181, 100, 0], "hue"),
        ([0, -1, 0], "saturation"),
        ([0, 100, 101], "lightness"),
    ] {
        assert_eq!(
            validate(schema, &values.map(Int)),
            Err(EffectError::InvalidParameter { param })
        );
    }
}

fn adjustment_params(op: &dyn effects::PixelOp) -> Params {
    let values: &[ParamValue] = match op.id().0 {
        "adjust.auto-level" => &[Int(50), Int(170), Int(90), Int(90), Int(255), Int(0)],
        "adjust.brightness-contrast" => &[Int(17), Int(-30)],
        "adjust.hue-saturation" => &[Int(-45), Int(150), Int(20)],
        "adjust.levels" => &levels_values([30, 220, 10, 240], 1.7),
        "adjust.posterize" => &[Int(2), Int(64), Int(16), Bool(false)],
        "adjust.sepia" => &[Int(50)],
        "adjust.curves" => &curve_values(1),
        "adjust.exposure" => &[Float(0.75)],
        "adjust.temperature-tint" => &[Int(35), Int(-60)],
        _ => &[],
    };
    validate(op.schema(), values).unwrap()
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
        let params = adjustment_params(op);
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
    let op = adjustments()[5];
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

fn levels_values([lo, hi, olo, ohi]: [i32; 4], gamma: f64) -> [ParamValue; 8] {
    [
        Int(lo),
        Int(hi),
        Int(olo),
        Int(ohi),
        Float(gamma),
        Bool(true),
        Bool(true),
        Bool(true),
    ]
}

#[test]
fn histogram_counts_visible_channels_and_sparse_background() {
    let mut sparse = PixelStore::new(300, 1, Color::rgba(10, 20, 30, 255));
    sparse.set(0, 0, Color::rgba(40, 20, 50, 1)).unwrap();
    sparse.set(1, 0, Color::rgba(10, 20, 30, 0)).unwrap();
    let mut dense = PixelStore::new(300, 1, Color::rgba(0, 0, 0, 0));
    for x in 0..300 {
        dense.set(x, 0, sparse.get(x, 0)).unwrap();
    }
    assert!(sparse.tile_positions().count() < dense.tile_positions().count());
    let histogram = effects::rgb_histogram(&sparse);
    assert_eq!(histogram, effects::rgb_histogram(&dense));
    let mut expected = [[0; 256]; 3];
    expected[0][10] = 298;
    expected[0][40] = 1;
    expected[1][20] = 299;
    expected[2][30] = 298;
    expected[2][50] = 1;
    assert_eq!(histogram.bins, expected);
    assert_eq!(histogram.max(), 299);
}

#[test]
fn levels_histogram_matches_adjusted_pixels_and_respects_channel_switches() {
    let op = adjustments()[6];
    let pixels: Vec<_> = (0..=255)
        .map(|v| Color::rgba(v, v / 2, 255 - v, v))
        .collect();
    let source = PixelStore::from_vec(256, 1, pixels.clone()).unwrap();
    let input = effects::rgb_histogram(&source);
    assert_eq!(
        effects::levels_output_histogram(&input, &defaults(op.schema())),
        input
    );

    let mut values = levels_values([50, 200, 0, 255], 1.);
    let params = validate(op.schema(), &values).unwrap();
    let adjusted = pixels.into_iter().map(|c| op.apply(&params, c)).collect();
    let result = PixelStore::from_vec(256, 1, adjusted).unwrap();
    let output = effects::levels_output_histogram(&input, &params);
    assert_eq!(output, effects::rgb_histogram(&result));

    values[6] = Bool(false);
    values[7] = Bool(false);
    let red = effects::levels_output_histogram(&input, &validate(op.schema(), &values).unwrap());
    assert_eq!(red.bins[0], output.bins[0]);
    assert_eq!(red.bins[1..], input.bins[1..]);
}

#[test]
fn levels_auto_pools_visible_channels_and_resets_other_controls() {
    let source = PixelStore::from_vec(
        3,
        1,
        vec![
            Color::rgba(40, 100, 120, 1),
            Color::rgba(80, 200, 160, 255),
            Color::rgba(0, 255, 0, 0),
        ],
    )
    .unwrap();
    let expected = validate(
        adjustments()[6].schema(),
        &levels_values([40, 200, 0, 255], 1.),
    )
    .unwrap();
    assert_eq!(effects::levels_auto_params(&source), expected);
}

#[test]
fn levels_auto_defaults_for_flat_or_empty_histograms() {
    for color in [Color::rgba(90, 90, 90, 255), Color::TRANSPARENT] {
        let source = PixelStore::new(10, 10, color);
        assert_eq!(
            effects::levels_auto_params(&source),
            defaults(adjustments()[6].schema())
        );
    }
}

#[test]
fn levels_auto_counts_sparse_background_and_trims_half_percent_of_samples() {
    let mut sparse = PixelStore::new(200, 1, Color::rgba(40, 120, 200, 255));
    // Three samples at each extreme are exactly 0.5% of the 600 samples.
    for x in 0..3 {
        sparse.set(x, 0, Color::rgba(0, 120, 255, 255)).unwrap();
    }
    let mut dense = PixelStore::new(200, 1, Color::TRANSPARENT);
    for x in 0..200 {
        dense.set(x, 0, sparse.get(x, 0)).unwrap();
    }
    assert!(sparse.tile_positions().count() < dense.tile_positions().count());
    let params = effects::levels_auto_params(&sparse);
    assert_eq!(params, effects::levels_auto_params(&dense));
    assert_eq!((params.int(0), params.int(1)), (Some(40), Some(200)));
}

#[test]
fn levels_curves_and_identity() {
    let op = adjustments()[6];
    let identity = defaults(op.schema());
    for v in 0..=255 {
        let c = Color::rgba(v, v, v, 127);
        assert_eq!(op.apply(&identity, c), c);
    }
    let inputs = [0, 25, 64, 100, 128, 200, 254, 255];
    for (range, gamma, expected) in [
        ([50, 200, 0, 255], 1., [0, 0, 24, 85, 133, 255, 255, 255]),
        ([0, 255, 20, 235], 1., [20, 41, 74, 104, 128, 189, 234, 235]),
        ([0, 255, 0, 255], 2., [0, 2, 16, 39, 64, 157, 253, 255]),
        ([0, 255, 0, 255], 0.5, [0, 80, 128, 160, 181, 226, 254, 255]),
        ([30, 220, 10, 240], 1.7, [10, 10, 22, 52, 85, 200, 240, 240]),
    ] {
        let params = validate(op.schema(), &levels_values(range, gamma)).unwrap();
        for (v, out) in inputs.into_iter().zip(expected) {
            assert_eq!(
                op.apply(&params, Color::rgba(v, v, v, 127)),
                Color::rgba(out, out, out, 127)
            );
        }
    }
}

#[test]
fn levels_channel_mask_transparency_and_range_order() {
    let op = adjustments()[6];
    let c = Color::rgba(128, 100, 64, 77);
    let mut values = levels_values([0, 255, 0, 255], 2.);
    values[6] = Bool(false);
    values[7] = Bool(false);
    let params = validate(op.schema(), &values).unwrap();
    assert_eq!(op.apply(&params, c), Color::rgba(64, 100, 64, 77));
    assert_eq!(
        op.apply(&params, Color::rgba(128, 100, 64, 0)),
        Color::rgba(128, 100, 64, 0)
    );
    for range in [[200, 100, 0, 255], [100, 100, 0, 255], [0, 255, 200, 100]] {
        let params = validate(op.schema(), &levels_values(range, 2.)).unwrap();
        assert_eq!(op.apply(&params, c), c);
    }
    let flat = validate(op.schema(), &levels_values([0, 255, 100, 100], 2.)).unwrap();
    assert_eq!(op.apply(&flat, c), Color::rgba(100, 100, 100, 77));
}

#[test]
fn only_posterize_links_parameters() {
    for op in adjustments() {
        let expected = (op.id().0 == "adjust.posterize").then_some(ParamLink {
            switch: 3,
            members: &[0, 1, 2],
        });
        assert_eq!(op.param_link(), expected);
        assert_eq!(effects::Effect::param_link(op), expected);
    }
    for effect in effects::effects() {
        assert_eq!(effect.param_link(), None);
    }
}

#[test]
fn parameter_link_propagates_only_complete_enabled_edits() {
    let link = adjustments()[7].param_link().unwrap();
    let original = [Int(2), Int(4), Int(8), Bool(true)];
    let mut values = original;
    link.propagate(&mut values, 4);
    link.propagate(&mut values[..3], 1);
    assert_eq!(values, original);
    link.propagate(&mut values, 1);
    assert_eq!(values, [Int(4), Int(4), Int(4), Bool(true)]);

    values = original;
    values[3] = Bool(false);
    link.propagate(&mut values, 1);
    assert_eq!(values, [Int(2), Int(4), Int(8), Bool(false)]);
    values[3] = Bool(true);
    link.propagate(&mut values, 3);
    assert_eq!(values, [Int(2), Int(2), Int(2), Bool(true)]);

    let incomplete = ParamLink {
        switch: 0,
        members: &[1, 2, 3],
    };
    let mut short = [Bool(true), Int(4), Int(8)];
    incomplete.propagate(&mut short, 1);
    assert_eq!(short, [Bool(true), Int(4), Int(8)]);
}

#[test]
fn posterize_tables_and_independent_channels() {
    let op = adjustments()[7];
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
    let mixed = validate(op.schema(), &[Int(2), Int(64), Int(16), Bool(false)]).unwrap();
    let linked = validate(op.schema(), &[Int(2), Int(64), Int(16), Bool(true)]).unwrap();
    for (red, expected) in [(127, 0), (128, 255)] {
        let input = Color::rgba(red, 128, 128, 73);
        let pixel = op.apply(&mixed, input);
        assert_eq!(op.apply(&linked, input), pixel);
        assert_eq!(pixel, Color::rgba(expected, 129, 136, 73));
    }
    for (index, spec) in op.schema().iter().enumerate() {
        for invalid in [1, 65] {
            let mut values = [Int(16), Int(16), Int(16), Bool(true)];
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
    let op = adjustments()[8];
    let full = defaults(op.schema());
    let zero = validate(op.schema(), &[Int(0)]).unwrap();
    for ((r, g, b), (red, green, blue)) in [
        ((128, 128, 128), (147, 128, 112)),
        ((200, 100, 50), (143, 124, 108)),
        ((10, 20, 30), (31, 18, 11)),
        ((255, 0, 0), (97, 76, 60)),
        ((255, 255, 255), (255, 255, 255)),
        ((0, 0, 0), (0, 0, 0)),
    ] {
        let src = Color::rgba(r, g, b, 71);
        assert_eq!(op.apply(&full, src), Color::rgba(red, green, blue, 71));
        assert_eq!(op.apply(&zero, src), src);
    }
    for i in 0..=255 {
        let pixel = op.apply(&full, Color::rgba(i, i, i, 255));
        assert_eq!(pixel.g, i);
        if i > 0 {
            let v = i - 1;
            let prev = op.apply(&full, Color::rgba(v, v, v, 255));
            assert!(pixel.r >= prev.r && pixel.g >= prev.g && pixel.b >= prev.b);
        }
    }
    let half = validate(op.schema(), &[Int(50)]).unwrap();
    let pixel = op.apply(&half, Color::rgba(200, 100, 50, 71));
    assert_eq!(pixel, Color::rgba(172, 112, 79, 71));
}

#[test]
fn adjustments_commit_only_the_selection_in_one_step() {
    for (index, label, expected) in [
        (
            3,
            HistoryLabel::HueSaturation,
            Color::rgba(50, 150, 200, 255),
        ),
        (6, HistoryLabel::Levels, Color::rgba(157, 39, 10, 255)),
        (7, HistoryLabel::Posterize, Color::rgba(204, 102, 51, 255)),
        (8, HistoryLabel::Sepia, Color::rgba(143, 124, 108, 255)),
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
        let params = if label == HistoryLabel::HueSaturation {
            validate(op.schema(), &[Int(180), Int(100), Int(0)]).unwrap()
        } else if label == HistoryLabel::Levels {
            validate(op.schema(), &levels_values([0, 255, 0, 255], 2.)).unwrap()
        } else {
            defaults(op.schema())
        };
        doc.begin_effect(op, params).unwrap();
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

fn gaussian() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.gaussian"))
        .unwrap()
}

fn blur_params(radius: i32, gamma: usize) -> Params {
    validate(gaussian().schema(), &[Int(radius), Choice(gamma)]).unwrap()
}

#[test]
fn gaussian_schema_and_uniform_layer() {
    let blur = gaussian();
    assert_eq!(blur.category(), Category::Blur);
    assert_eq!(defaults(blur.schema()), blur_params(2, 0));
    assert_eq!(
        blur.schema()[1],
        ParamSpec {
            id: "gamma",
            kind: ParamKind::Choice {
                options: &["srgb", "none"],
                default: 0
            }
        }
    );
    for r in [-1, 201] {
        assert_eq!(
            validate(blur.schema(), &[Int(r), Choice(0)]),
            Err(EffectError::InvalidParameter { param: "radius" })
        );
    }
    for c in [Color::rgba(3, 100, 235, 255), Color::rgba(3, 100, 235, 127)] {
        let source = PixelStore::new(7, 3, c);
        for gamma in [0, 1] {
            let params = blur_params(200, gamma);
            assert_eq!(blur.halo(&params), 200);
            let out = render_layer(blur, &params, &source).unwrap();
            for y in 0..3 {
                for x in 0..7 {
                    assert_eq!(out.get(x, y), c);
                }
            }
        }
    }
}

#[test]
fn gaussian_red_impulse() {
    let t = Color::TRANSPARENT;
    let red = |a| Color::rgba(255, 0, 0, a);
    let mut src = PixelStore::new(5, 5, t);
    src.set(2, 2, red(255)).unwrap();
    let out = render_layer(gaussian(), &blur_params(1, 1), &src).unwrap();
    let side = [t, red(16), red(32), red(16), t];
    let middle = [t, red(32), red(64), red(32), t];
    for (y, expected) in (0..5).zip([[t; 5], side, middle, side, [t; 5]]) {
        assert_eq!([0, 1, 2, 3, 4].map(|x| out.get(x, y)), expected);
    }
}

fn blur_strip() -> PixelStore {
    let mut src = PixelStore::new(3, 1, Color::rgba(0, 0, 0, 255));
    src.set(1, 0, Color::rgba(255, 255, 255, 255)).unwrap();
    src.set(2, 0, Color::rgba(255, 0, 0, 128)).unwrap();
    src
}

#[test]
fn gaussian_clips_kernel_at_canvas_edges() {
    let src = blur_strip();
    let row = |gamma| {
        let out = render_layer(gaussian(), &blur_params(1, gamma), &src).unwrap();
        [0, 1, 2].map(|x| out.get(x, 0))
    };
    let c = Color::rgba;
    assert_eq!(
        row(1),
        [
            c(85, 85, 85, 255),
            c(182, 146, 146, 223),
            c(255, 127, 127, 170)
        ]
    );
    assert_eq!(
        row(0),
        [
            c(156, 156, 156, 255),
            c(220, 199, 199, 223),
            c(255, 187, 187, 170)
        ]
    );
}

#[test]
fn gaussian_samples_beyond_selection_and_commits_only_inside() {
    let mut doc = Document::from_pixels(3, 1, 96., blur_strip()).unwrap();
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
    let before = doc.undo_len();
    doc.begin_effect(gaussian(), blur_params(1, 0)).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::GaussianBlur
    );
    let pixels = doc.layers()[0].pixels();
    assert_eq!(pixels.get(0, 0), Color::rgba(0, 0, 0, 255));
    assert_eq!(pixels.get(1, 0), Color::rgba(220, 199, 199, 223));
    assert_eq!(pixels.get(2, 0), Color::rgba(255, 0, 0, 128));
    assert!(doc.undo().unwrap());
    assert_eq!(
        doc.layers()[0].pixels().get(1, 0),
        Color::rgba(255, 255, 255, 255)
    );
}

#[test]
fn gaussian_alpha_ramp_preserves_order_and_mean() {
    let mut src = PixelStore::new(256, 1, Color::TRANSPARENT);
    for a in 0..=255u8 {
        src.set(a.into(), 0, Color::rgba(255, 0, 0, a)).unwrap();
    }
    for gamma in [0, 1] {
        let out = render_layer(gaussian(), &blur_params(5, gamma), &src).unwrap();
        let alpha: Vec<_> = (0..256).map(|x| out.get(x, 0).a).collect();
        assert_eq!(alpha[0], 2); // Clipped kernel averages to 35/21.
        assert!(alpha.is_sorted());
        let mean = alpha.iter().copied().map(f64::from).sum::<f64>() / 256.;
        assert!((mean - 127.5).abs() < 0.5);
    }
}

fn gaussian_weight(dx: usize, dy: usize, radius: usize) -> i64 {
    let axis = |distance| 16 * (radius + 1 - distance) as i64;
    axis(dx) * axis(dy)
}

// Evaluate the full 2D kernel once per pixel for both gamma modes.
fn direct_blur(
    src: &[Vec<Color>],
    x: usize,
    y: usize,
    radius: usize,
    decode: &[f64; 256],
    weight: impl Fn(usize, usize, usize) -> i64,
) -> [Color; 2] {
    if radius == 0 {
        return [src[y][x]; 2];
    }
    let (mut spatial, mut alpha) = (0, 0);
    let mut rgb = [0i64; 3];
    let mut light = [0.; 3];
    for (sy, row) in src
        .iter()
        .enumerate()
        .take(y + radius + 1)
        .skip(y.saturating_sub(radius))
    {
        for (sx, c) in row
            .iter()
            .enumerate()
            .take(x + radius + 1)
            .skip(x.saturating_sub(radius))
        {
            let w = weight(sx.abs_diff(x), sy.abs_diff(y), radius);
            spatial += w;
            let wa = w * i64::from(c.a);
            alpha += wa;
            for (i, v) in [c.r, c.g, c.b].into_iter().enumerate() {
                rgb[i] += wa * i64::from(v);
                light[i] += wa as f64 * decode[usize::from(v)];
            }
        }
    }
    if alpha == 0 {
        return [Color::TRANSPARENT; 2];
    }
    let round = |num: i64, den: i64| ((2 * num + den) / (2 * den)) as u8;
    let a = round(alpha, spatial);
    let [r, g, b] = rgb.map(|v| round(v, alpha));
    let encoded = Color::rgba(r, g, b, a);
    let [r, g, b] = light.map(|v| {
        let l = v / alpha as f64;
        let s = if l <= 0.0031308 {
            12.92 * l
        } else {
            1.055 * l.powf(1. / 2.4) - 0.055
        };
        (255. * s).round().clamp(0., 255.) as u8
    });
    [Color::rgba(r, g, b, a), encoded]
}

fn blur_decode_table() -> [f64; 256] {
    std::array::from_fn(|v| {
        let s = v as f64 / 255.;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    })
}

#[test]
fn gaussian_matches_direct_kernel_across_tiles() {
    let decode = blur_decode_table();
    let mut seed = 0xa971157du32;
    for (width, height) in [(4, 3), (9, 11), (133, 7), (6, 131), (300, 300)] {
        let mut src = PixelStore::new(width, height, Color::TRANSPARENT);
        for y in 0..height {
            for x in 0..width {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let [r, g, b, a] = seed.to_le_bytes();
                let alpha = match (x + y) % 5 {
                    0 => 0,
                    1 => 255,
                    _ => a,
                };
                src.set(x, y, Color::rgba(r, g, b, alpha)).unwrap();
            }
        }
        let rows: Vec<Vec<_>> = (0..height)
            .map(|y| (0..width).map(|x| src.get(x, y)).collect())
            .collect();
        let radii: &[i32] = if width == 300 {
            &[1, 7, 40]
        } else {
            &[0, 1, 2, 5]
        };
        for &radius in radii {
            let outputs = [0, 1].map(|gamma| {
                let params = blur_params(radius, gamma);
                assert_eq!(gaussian().halo(&params), radius as u32);
                render_layer(gaussian(), &params, &src).unwrap()
            });
            for y in 0..height {
                for x in 0..width {
                    assert_eq!(
                        outputs.each_ref().map(|out| out.get(x, y)),
                        direct_blur(
                            &rows,
                            x as usize,
                            y as usize,
                            radius as usize,
                            &decode,
                            gaussian_weight
                        ),
                        "{width}x{height} at ({x},{y}), radius {radius}"
                    );
                }
            }
        }
    }
}

fn emboss() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("stylize.emboss"))
        .unwrap()
}

fn emboss_source() -> PixelStore {
    let mut src = PixelStore::new(3, 3, Color::TRANSPARENT);
    for y in 0u8..3 {
        for x in 0u8..3 {
            let alpha = if (x + y) % 3 == 0 { 0 } else { 255 };
            let color = Color::rgba(10 * x + 5 * y, 100, 200 - 20 * x, alpha);
            src.set(x.into(), y.into(), color).unwrap();
        }
    }
    src
}

#[test]
fn emboss_ignores_hidden_rgb_and_returns_opaque_gray() {
    let params = validate(emboss().schema(), &[Float(30.)]).unwrap();
    let out = render_layer(emboss(), &params, &emboss_source()).unwrap();
    let expected = [[77, 178, 255], [18, 138, 223], [6, 106, 150]];
    for (y, row) in (0..3).zip(expected) {
        for (x, v) in (0..3).zip(row) {
            assert_eq!(out.get(x, y), Color::rgba(v, v, v, 255));
        }
    }
}

#[test]
fn emboss_angle_endpoints_render_identical_pixels() {
    let op = emboss();
    let mut src = PixelStore::new(3, 3, Color::TRANSPARENT);
    src.set(1, 0, Color::rgba(255, 255, 255, 255)).unwrap();
    src.set(2, 1, Color::rgba(64, 64, 64, 255)).unwrap();
    let render = |angle| {
        let params = validate(op.schema(), &[Float(angle)]).unwrap();
        render_layer(op, &params, &src).unwrap()
    };
    let negative = render(-180.);
    let positive = render(180.);
    for y in 0..3 {
        for x in 0..3 {
            assert_eq!(negative.get(x, y), positive.get(x, y));
        }
    }
    assert_eq!(positive.get(1, 1), Color::rgba(192, 192, 192, 255));
}

#[test]
fn emboss_schema_and_uniform_interior() {
    let op = emboss();
    let params = defaults(op.schema());
    assert_eq!(op.category(), Category::Stylize);
    assert_eq!(op.halo(&params), 1);
    assert_eq!(
        validate(op.schema(), &[Float(181.)]),
        Err(EffectError::InvalidParameter { param: "angle" })
    );
    let src = PixelStore::new(3, 3, Color::rgba(50, 150, 100, 80));
    let out = render_layer(op, &params, &src).unwrap();
    assert_eq!(out.get(1, 1), Color::rgba(128, 128, 128, 255));
}

#[test]
fn emboss_commits_one_edit_clipped_to_selection() {
    let mut doc = Document::from_pixels(3, 3, 96., emboss_source()).unwrap();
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
    let params = validate(emboss().schema(), &[Float(30.)]).unwrap();
    doc.begin_effect(emboss(), params).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::Emboss
    );
    let mut expected = emboss_source();
    expected.set(0, 0, Color::rgba(77, 77, 77, 255)).unwrap();
    for y in 0..3 {
        for x in 0..3 {
            assert_eq!(doc.layers()[0].pixels().get(x, y), expected.get(x, y));
        }
    }
}

fn relief() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("stylize.relief"))
        .unwrap()
}

#[test]
fn relief_preserves_alpha_and_clears_transparent_pixels() {
    let params = validate(relief().schema(), &[Float(30.)]).unwrap();
    let out = render_layer(relief(), &params, &emboss_source()).unwrap();
    let expected = [
        [(0, 0, 0, 0), (5, 160, 255, 255), (43, 255, 255, 255)],
        [(0, 0, 0, 255), (0, 111, 255, 255), (0, 0, 0, 0)],
        [(0, 0, 0, 255), (0, 0, 0, 0), (34, 126, 207, 255)],
    ];
    for (y, row) in (0..3).zip(expected) {
        for (x, (r, g, b, a)) in (0..3).zip(row) {
            assert_eq!(out.get(x, y), Color::rgba(r, g, b, a));
        }
    }
}

#[test]
fn emboss_and_relief_ignore_hidden_colors_and_weight_partial_alpha() {
    let mut src = PixelStore::new(3, 1, Color::TRANSPARENT);
    src.set(0, 0, Color::rgba(80, 80, 80, 64)).unwrap();
    src.set(1, 0, Color::rgba(10, 20, 30, 128)).unwrap();
    for op in [emboss(), relief()] {
        let params = validate(op.schema(), &[Float(0.)]).unwrap();
        src.set(2, 0, Color::TRANSPARENT).unwrap();
        let baseline = render_layer(op, &params, &src).unwrap();
        if op.id() == relief().id() {
            assert_eq!(baseline.get(1, 0), Color::rgba(50, 60, 70, 128));
            assert_eq!(baseline.get(2, 0), Color::TRANSPARENT);
        } else {
            assert_eq!(baseline.get(1, 0), Color::rgba(148, 148, 148, 255));
        }
        for (r, g, b) in [(255, 255, 255), (255, 0, 0), (0, 200, 73), (12, 39, 251)] {
            src.set(2, 0, Color::rgba(r, g, b, 0)).unwrap();
            let out = render_layer(op, &params, &src).unwrap();
            for x in 0..3 {
                assert_eq!(out.get(x, 0), baseline.get(x, 0));
                if op.id() == relief().id() {
                    assert_eq!(out.get(x, 0).a, src.get(x, 0).a);
                }
            }
        }
    }
}

#[test]
fn opaque_emboss_and_relief_match_direct_kernels_across_tiles() {
    let mut src = histogram_tile_source();
    for y in 0..300 {
        for x in 0..300 {
            src.set(
                x,
                y,
                Color {
                    a: 255,
                    ..src.get(x, y)
                },
            )
            .unwrap();
        }
    }
    let render = |op: &dyn effects::Effect| {
        let params = validate(op.schema(), &[Float(0.)]).unwrap();
        render_layer(op, &params, &src).unwrap()
    };
    let gray = render(emboss());
    let rgb = render(relief());
    let d = std::f64::consts::FRAC_1_SQRT_2;
    for y in 0_u32..300 {
        for x in 0_u32..300 {
            let mut sum = 0.;
            let mut channels = [0.; 3];
            for sy in y.saturating_sub(1)..=(y + 1).min(299) {
                for sx in x.saturating_sub(1)..=(x + 1).min(299) {
                    let c = src.get(sx, sy);
                    let [r, g, b] = [c.r, c.g, c.b].map(f64::from);
                    let horizontal = f64::from(x) - f64::from(sx);
                    let w = if sy == y { horizontal } else { horizontal * d };
                    sum += w * ((19595. * r + 38470. * g + 7471. * b) / 65536.);
                    let weight = if sx == x && sy == y { 1. } else { w };
                    for (channel, value) in channels.iter_mut().zip([r, g, b]) {
                        *channel += weight * value;
                    }
                }
            }
            let v = ((sum + 128.).clamp(0., 255.) + 0.5).floor() as u8;
            let [r, g, b] = channels.map(|v| v.round().clamp(0., 255.) as u8);
            assert_eq!(gray.get(x, y), Color::rgba(v, v, v, 255), "({x}, {y})");
            assert_eq!(rgb.get(x, y), Color::rgba(r, g, b, 255), "({x}, {y})");
        }
    }
}

#[test]
fn relief_schema_and_uniform_interior() {
    let op = relief();
    let params = defaults(op.schema());
    assert_eq!(op.category(), Category::Stylize);
    assert_eq!(op.halo(&params), 1);
    assert_eq!(
        validate(op.schema(), &[Float(181.)]),
        Err(EffectError::InvalidParameter { param: "angle" })
    );
    let color = Color::rgba(40, 80, 120, 255);
    let src = PixelStore::new(3, 3, color);
    for angle in [45., 30.] {
        let params = validate(op.schema(), &[Float(angle)]).unwrap();
        let out = render_layer(op, &params, &src).unwrap();
        assert_eq!(out.get(1, 1), color);
    }
}

#[test]
fn relief_commits_one_edit_clipped_to_selection() {
    let mut doc = Document::from_pixels(3, 3, 96., emboss_source()).unwrap();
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
    let params = validate(relief().schema(), &[Float(30.)]).unwrap();
    doc.begin_effect(relief(), params).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::Relief
    );
    let mut expected = emboss_source();
    expected.set(0, 0, Color::TRANSPARENT).unwrap();
    for y in 0..3 {
        for x in 0..3 {
            assert_eq!(doc.layers()[0].pixels().get(x, y), expected.get(x, y));
        }
    }
}

fn pixelate() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("distort.pixelate"))
        .unwrap()
}

fn pixelate_source() -> PixelStore {
    let mut src = PixelStore::new(5, 3, Color::TRANSPARENT);
    for y in 0u8..3 {
        for (x, a) in (0u8..5).zip([255, 128, 0, 64, 255]) {
            let color = Color::rgba(40 * x + 10 * y, 200 - 30 * x, 15 * y, a);
            src.set(x.into(), y.into(), color).unwrap();
        }
    }
    src
}

#[test]
fn pixelate_weights_pixels_and_clips_partial_cells() {
    let op = pixelate();
    assert_eq!(op.category(), Category::Distort);
    let params = defaults(op.schema());
    assert_eq!(params.int(0), Some(2));
    let out = render_layer(op, &params, &pixelate_source()).unwrap();
    let top = [
        Color::rgba(18, 190, 8, 192),
        Color::rgba(125, 110, 8, 32),
        Color::rgba(165, 80, 8, 255),
    ];
    let bottom = [
        Color::rgba(33, 190, 30, 192),
        Color::rgba(140, 110, 30, 32),
        Color::rgba(180, 80, 30, 255),
    ];
    for (y, row) in (0..3).zip([top, top, bottom]) {
        for x in 0..5 {
            assert_eq!(out.get(x, y), row[usize::try_from(x / 2).unwrap()]);
        }
    }
}

#[test]
fn pixelate_validates_cell_size_and_preserves_identity_and_uniform_layers() {
    let op = pixelate();
    for n in [0, 101] {
        assert_eq!(
            validate(op.schema(), &[Int(n)]),
            Err(EffectError::InvalidParameter { param: "cell_size" })
        );
    }
    for (n, src) in [
        (1, pixelate_source()),
        (7, PixelStore::new(16, 11, Color::rgba(29, 254, 132, 57))),
    ] {
        let params = validate(op.schema(), &[Int(n)]).unwrap();
        let out = render_layer(op, &params, &src).unwrap();
        for y in 0..src.height() {
            for x in 0..src.width() {
                assert_eq!(out.get(x, y), src.get(x, y));
            }
        }
    }
}

#[test]
fn pixelate_keeps_transparent_white_sparse() {
    let op = pixelate();
    let white = Color::rgba(255, 255, 255, 0);
    let src = PixelStore::new(8192, 8192, white);
    let params = validate(op.schema(), &[Int(100)]).unwrap();
    let out = render_layer(op, &params, &src).unwrap();
    assert!(out.is_uniform());
    assert_eq!(out.background(), white);
}

#[test]
fn pixelate_identity_keeps_maximum_blank_canvas_sparse() {
    use hoshi_core::MAX_DIMENSION;
    let op = pixelate();
    let params = validate(op.schema(), &[Int(1)]).unwrap();
    assert_eq!(op.halo(&params), 0);
    let src = PixelStore::new(MAX_DIMENSION, MAX_DIMENSION, Color::TRANSPARENT);
    let out = render_layer(op, &params, &src).unwrap();
    assert!(out.is_uniform());
    assert_eq!(out.background(), Color::TRANSPARENT);
}

fn direct_pixelate(src: &PixelStore, left: u32, top: u32, n: u32) -> Color {
    use hoshi_core::convert::saturating_u8;
    let mut count = 0.;
    let mut alpha = 0.;
    let mut rgb = [0.; 3];
    for cy in top..(top + n).min(src.height()) {
        for cx in left..(left + n).min(src.width()) {
            count += 1.;
            let c = src.get(cx, cy);
            alpha += f64::from(c.a);
            for (sum, channel) in rgb.iter_mut().zip([c.r, c.g, c.b]) {
                *sum += f64::from(channel) * f64::from(c.a);
            }
        }
    }
    if alpha == 0. {
        return src.get(left, top);
    }
    let [r, g, b] = rgb.map(|v| saturating_u8((v / alpha).round()));
    Color::rgba(r, g, b, saturating_u8((alpha / count).round()))
}

#[test]
fn pixelate_matches_direct_reference_across_tiles() {
    let mut src = PixelStore::new(300, 300, Color::TRANSPARENT);
    for y in 0..300u32 {
        for x in 0..300u32 {
            let [r, g, b, a] = (y * 300 + x).wrapping_mul(2654435761).to_le_bytes();
            let alpha = if x < 100 && y < 100 { 0 } else { a };
            src.set(x, y, Color::rgba(r, g, b, alpha)).unwrap();
        }
    }
    let op = pixelate();
    for n in [2u32, 7, 50, 100] {
        let params = validate(op.schema(), &[Int(n.try_into().unwrap())]).unwrap();
        assert_eq!(op.halo(&params), n);
        let out = render_layer(op, &params, &src).unwrap();
        for top in (0..src.height()).step_by(n as usize) {
            for left in (0..src.width()).step_by(n as usize) {
                let expected = direct_pixelate(&src, left, top, n);
                for y in top..(top + n).min(src.height()) {
                    for x in left..(left + n).min(src.width()) {
                        assert_eq!(out.get(x, y), expected, "n={n} ({x},{y})");
                    }
                }
            }
        }
    }
}

#[test]
fn pixelate_includes_a_single_interior_pixel() {
    let mut src = PixelStore::new(8, 8, Color::rgba(255, 255, 255, 255));
    src.set(4, 4, Color::rgba(255, 0, 0, 255)).unwrap();
    let op = pixelate();
    let params = validate(op.schema(), &[Int(8)]).unwrap();
    let out = render_layer(op, &params, &src).unwrap();
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(out.get(x, y), Color::rgba(255, 251, 251, 255));
        }
    }
}

#[test]
fn pixelate_preserves_hidden_rgb_only_for_fully_transparent_cells() {
    let op = pixelate();
    for hidden in [Color::TRANSPARENT, Color::rgba(240, 100, 33, 0)] {
        let mut src = PixelStore::new(4, 2, hidden);
        src.set(1, 1, Color::rgba(10, 20, 30, 254)).unwrap();
        src.set(3, 1, Color::rgba(1, 2, 3, 0)).unwrap();
        let out = render_layer(op, &defaults(op.schema()), &src).unwrap();
        assert_eq!(out.get(0, 0), Color::rgba(10, 20, 30, 64));
        assert_eq!(out.get(3, 1), hidden);
    }
}

#[test]
fn pixelate_commits_one_edit_clipped_to_selection() {
    let mut doc = Document::from_pixels(5, 3, 96., pixelate_source()).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 1.,
            y: 1.,
            width: 1.,
            height: 1.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let before = doc.undo_len();
    doc.begin_effect(pixelate(), defaults(pixelate().schema()))
        .unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::Pixelate
    );
    let mut expected = pixelate_source();
    expected.set(1, 1, Color::rgba(18, 190, 8, 192)).unwrap();
    for y in 0..3 {
        for x in 0..5 {
            assert_eq!(doc.layers()[0].pixels().get(x, y), expected.get(x, y));
        }
    }
}

fn add_noise() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("noise.add"))
        .unwrap()
}

#[test]
fn add_noise_respects_identity_settings_and_seed() {
    let op = add_noise();
    assert_eq!(op.category(), Category::Noise);
    let gray = Color::rgba(128, 128, 128, 99);
    let src = PixelStore::new(32, 32, gray);
    let render = |intensity, coverage, seed| {
        let params = validate(
            op.schema(),
            &[Int(intensity), Int(100), Float(coverage), Int(seed)],
        )
        .unwrap();
        let out = render_layer(op, &params, &src).unwrap();
        (0..32)
            .flat_map(|y| (0..32).map(move |x| (x, y)))
            .map(|(x, y)| out.get(x, y))
            .collect::<Vec<_>>()
    };
    assert_eq!(render(0, 100., 0), vec![gray; 1024]);
    assert_eq!(render(64, 0., 0), vec![gray; 1024]);
    let first = render(64, 50., 0);
    assert_eq!(first, render(64, 50., 0));
    assert_ne!(first, render(64, 50., 16_777_216));
    assert!(first.contains(&gray));
    assert!(first.iter().any(|&pixel| pixel != gray));
}

#[test]
fn add_noise_adjacent_seeds_do_not_swap_horizontal_neighbors() {
    let op = add_noise();
    let src = PixelStore::new(32, 1, Color::rgba(128, 128, 128, 255));
    let render = |seed| {
        let params = validate(op.schema(), &[Int(64), Int(100), Float(100.), Int(seed)]).unwrap();
        render_layer(op, &params, &src).unwrap()
    };
    let zero = render(0);
    let one = render(1);
    assert!((0..32).any(|x| zero.get(x ^ 1, 0) != one.get(x, 0)));
}

#[test]
fn add_noise_seed_max_round_trips_through_f32() {
    let ParamKind::Int { max, .. } = add_noise().schema()[3].kind else {
        panic!("expected integer seed");
    };
    assert_eq!(max, 16_777_216);
    assert_eq!(i64::from(max), max as f32 as i64);
}

#[test]
fn add_noise_identity_keeps_maximum_blank_canvas_sparse() {
    use hoshi_core::MAX_DIMENSION;
    let op = add_noise();
    let src = PixelStore::new(MAX_DIMENSION, MAX_DIMENSION, Color::TRANSPARENT);
    for (intensity, coverage) in [(0, 100.), (64, 0.)] {
        let values = [Int(intensity), Int(100), Float(coverage), Int(0)];
        let params = validate(op.schema(), &values).unwrap();
        assert_eq!(op.halo(&params), 0);
        let out = render_layer(op, &params, &src).unwrap();
        assert!(out.is_uniform());
        assert_eq!(out.background(), Color::TRANSPARENT);
    }
}

#[test]
fn add_noise_defaults_change_most_pixels_without_bias() {
    let op = add_noise();
    let gray = Color::rgba(128, 128, 128, 255);
    let src = PixelStore::new(256, 256, gray);
    let out = render_layer(op, &defaults(op.schema()), &src).unwrap();
    let mut sums = [0_u32; 3];
    let mut changed = 0;
    for y in 0..256 {
        for x in 0..256 {
            let c = out.get(x, y);
            assert_eq!(c.a, gray.a);
            changed += i32::from(c != gray);
            for (sum, channel) in sums.iter_mut().zip([c.r, c.g, c.b]) {
                *sum += u32::from(channel);
            }
        }
    }
    assert!(changed * 100 >= 95 * 256 * 256);
    for sum in sums {
        assert!((126.0..=130.0).contains(&(f64::from(sum) / 65536.)));
    }
}

#[test]
fn add_noise_without_saturation_preserves_gray_and_all_alpha_values() {
    let op = add_noise();
    let params = validate(op.schema(), &[Int(64), Int(0), Float(100.), Int(0)]).unwrap();
    let mut src = PixelStore::new(32, 256, Color::TRANSPARENT);
    for a in 0..=255 {
        for x in 0..32 {
            src.set(x, u32::from(a), Color::rgba(128, 128, 128, a))
                .unwrap();
        }
    }
    let out = render_layer(op, &params, &src).unwrap();
    for a in 0..=255 {
        let mut changed = false;
        for x in 0..32 {
            let c = out.get(x, u32::from(a));
            assert_eq!(c.a, a);
            assert_eq!((c.r, c.g), (c.g, c.b));
            changed |= c.r != 128;
        }
        assert!(changed);
    }
}

#[test]
fn add_noise_selection_matches_whole_layer_and_commits_once() {
    let op = add_noise();
    let gray = Color::rgba(128, 128, 128, 255);
    let src = PixelStore::new(300, 300, gray);
    let params = defaults(op.schema());
    let full = render_layer(op, &params, &src).unwrap();
    let mut doc = Document::from_pixels(300, 300, 96., src).unwrap();
    doc.select(
        SelectionArea::Rectangle {
            x: 0.,
            y: 0.,
            width: 150.,
            height: 300.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let before = doc.undo_len();
    doc.begin_effect(op, params).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::AddNoise
    );
    let clipped = doc.layers()[0].pixels();
    for y in 0..300 {
        for x in 0..300 {
            let expected = if x < 150 { full.get(x, y) } else { gray };
            assert_eq!(clipped.get(x, y), expected, "({x},{y})");
        }
    }
}

fn motion_blur() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.motion"))
        .unwrap()
}

#[test]
fn motion_blur_defaults_preserve_uniform_color() {
    let blur = motion_blur();
    let params = defaults(blur.schema());
    assert_eq!(blur.category(), Category::Blur);
    assert_eq!(
        params,
        validate(blur.schema(), &[Float(25.), Int(10), Bool(true)]).unwrap()
    );
    assert_eq!(blur.halo(&params), 10);
    for distance in [0, 201] {
        assert_eq!(
            validate(blur.schema(), &[Float(25.), Int(distance), Bool(true)]),
            Err(EffectError::InvalidParameter { param: "distance" })
        );
    }
    for color in [
        Color::rgba(19, 135, 241, 255),
        Color::rgba(19, 135, 241, 97),
        Color::TRANSPARENT,
    ] {
        let src = PixelStore::new(21, 21, color);
        let out = render_layer(blur, &params, &src).unwrap();
        for y in 0..21 {
            for x in 0..21 {
                assert_eq!(out.get(x, y), color, "({x}, {y})");
            }
        }
    }
}

#[test]
fn centered_motion_blur_preserves_pixels_when_all_samples_miss() {
    let blur = motion_blur();
    for (width, height, angle) in [(1, 9, 0.), (9, 1, 90.), (1, 1, 25.)] {
        let mut src = PixelStore::new(width, height, Color::rgba(13, 24, 35, 127));
        src.set(0, 0, Color::rgba(200, 100, 50, 255)).unwrap();
        let params = validate(blur.schema(), &[Float(angle), Int(10), Bool(true)]).unwrap();
        let out = render_layer(blur, &params, &src).unwrap();
        for y in 0..height {
            for x in 0..width {
                assert_eq!(out.get(x, y), src.get(x, y));
            }
        }
    }
}

#[test]
fn centered_motion_blur_keeps_edge_samples_in_both_directions() {
    let blur = motion_blur();
    let mut src = PixelStore::new(7, 3, Color::TRANSPARENT);
    for x in 0..7 {
        src.set(x, 0, Color::rgba(255, 0, 0, 255)).unwrap();
    }
    let render = |angle| {
        let params = validate(blur.schema(), &[Float(angle), Int(4), Bool(true)]).unwrap();
        render_layer(blur, &params, &src).unwrap()
    };
    let forward = render(30.);
    let reverse = render(-150.);
    // The top three samples contribute full, 2/3 and 1/3 opacity before weighting.
    assert_eq!(forward.get(3, 1).a, 47);
    for y in 0..3 {
        for x in 0..7 {
            assert_eq!(forward.get(x, y), reverse.get(x, y), "({x}, {y})");
        }
    }
}

fn direct_motion(
    src: &PixelStore,
    x: u32,
    y: u32,
    offsets: &[(f64, f64)],
    centered: bool,
) -> Color {
    use hoshi_core::convert::{saturating_u8, saturating_u32};
    let mut totals = [0.; 4];
    let mut weight_sum = 0.;
    let intervals = f64::from(u32::try_from(offsets.len() - 1).unwrap());
    for (i, &(dx, dy)) in (0..).zip(offsets) {
        let (u, v) = (f64::from(x) + dx, f64::from(y) + dy);
        if !(0.0..=f64::from(src.width() - 1)).contains(&u)
            || !(0.0..=f64::from(src.height() - 1)).contains(&v)
        {
            continue;
        }
        let (left, top) = (saturating_u32(u.floor()), saturating_u32(v.floor()));
        let right = (left + 1).min(src.width() - 1);
        let bottom = (top + 1).min(src.height() - 1);
        let (fx, fy) = (u.fract(), v.fract());
        let mut sample = [0.; 4];
        for (sy, wy) in [(top, 1. - fy), (bottom, fy)] {
            for (sx, wx) in [(left, 1. - fx), (right, fx)] {
                let c = src.get(sx, sy);
                let a = f64::from(c.a);
                for (sum, channel) in sample.iter_mut().zip([c.r, c.g, c.b]) {
                    *sum += (f64::from(channel) * a / 255.) * (wx * wy);
                }
                sample[3] += a * (wx * wy);
            }
        }
        let t = f64::from(i) / intervals;
        let weight = if centered {
            (-8. * (t - 0.5).powi(2)).exp()
        } else {
            (-2. * t.powi(2)).exp()
        };
        for i in 0..4 {
            totals[i] += weight * sample[i];
        }
        weight_sum += weight;
    }
    if weight_sum == 0. {
        return src.get(x, y);
    }
    if totals[3] == 0. {
        return Color::TRANSPARENT;
    }
    let [r, g, b, a] = totals.map(|sum| sum / weight_sum);
    let [r, g, b] = [r, g, b].map(|c| saturating_u8((c * 255. / a).round()));
    Color::rgba(r, g, b, saturating_u8(a.round()))
}

#[test]
fn motion_blur_samples_left_on_the_same_row_and_commits_once() {
    let blur = motion_blur();
    let params = validate(blur.schema(), &[Float(0.), Int(2), Bool(false)]).unwrap();
    let offsets = [(0., 0.), (-2. / 3., 0.), (-4. / 3., 0.), (-2., 0.)];
    let mut src = PixelStore::new(9, 3, Color::rgba(0, 255, 0, 255));
    for x in 0_u8..9 {
        src.set(x.into(), 1, Color::rgba(30 * x, 0, 120, 31 * x))
            .unwrap();
    }
    let mut doc = Document::from_pixels(9, 3, 96., src.clone()).unwrap();
    let before = doc.undo_len();
    doc.begin_effect(blur, params).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::MotionBlur
    );
    for x in 0..9 {
        assert_eq!(
            doc.layers()[0].pixels().get(x, 1),
            direct_motion(&src, x, 1, &offsets, false)
        );
    }
}

#[test]
fn vertical_motion_blur_preserves_a_single_column_stripe() {
    let blur = motion_blur();
    let params = validate(blur.schema(), &[Float(90.), Int(10), Bool(true)]).unwrap();
    let mut src = PixelStore::new(3, 21, Color::TRANSPARENT);
    let stripe = Color::rgba(71, 35, 210, 255);
    for y in 0..21 {
        src.set(1, y, stripe).unwrap();
    }
    let out = render_layer(blur, &params, &src).unwrap();
    for y in 5..16 {
        assert_eq!(out.get(1, y), stripe);
    }
}

#[test]
fn centered_motion_blur_fades_symmetrically_from_a_white_column() {
    let blur = motion_blur();
    let params = validate(blur.schema(), &[Float(0.), Int(40), Bool(true)]).unwrap();
    let mut src = PixelStore::new(81, 3, Color::rgba(0, 0, 0, 255));
    for y in 0..3 {
        src.set(40, y, Color::rgba(255, 255, 255, 255)).unwrap();
    }
    let out = render_layer(blur, &params, &src).unwrap();
    let intensity = |d| out.get(40 + d, 1).r;
    assert!(intensity(0) > intensity(1));
    assert!(intensity(1) > intensity(10));
    assert!(intensity(10) > intensity(20));
    assert_eq!(intensity(21), 0);
    for d in 0..=40 {
        assert_eq!(out.get(40 - d, 1), out.get(40 + d, 1));
        assert!(intensity(d) <= intensity(0));
        // Samples spaced 2/3 pixel apart alternate between two bilinear
        // alignments. Compare like alignments on each side of the peak.
        if d >= 2 {
            assert!(intensity(d) <= intensity(d - 2), "offset {d}");
        }
    }
}

#[test]
fn motion_blur_matches_bilinear_reference_across_tiles() {
    let blur = motion_blur();
    let mut src = PixelStore::new(300, 300, Color::TRANSPARENT);
    for y in 0..300 {
        for x in 0..300 {
            let byte = |v: u32| u8::try_from(v % 256).unwrap();
            src.set(
                x,
                y,
                Color::rgba(byte(x), byte(y), byte(x * y), byte(3 * x + 7 * y)),
            )
            .unwrap();
        }
    }
    // Centered -135° uses the same line direction as 45°.
    for (angle, distance, centered, direction, count) in [
        (25., 10, true, 205_f64, 16),
        (0., 40, false, 180., 61),
        (-135., 200, true, 225., 301),
    ] {
        let params = validate(
            blur.schema(),
            &[Float(angle), Int(distance), Bool(centered)],
        )
        .unwrap();
        let out = render_layer(blur, &params, &src).unwrap();
        let theta = direction.to_radians();
        let dx = f64::from(distance) * theta.cos();
        let dy = if angle == 0. {
            0.
        } else {
            -f64::from(distance) * theta.sin()
        };
        let offsets = (0..count)
            .map(|i| {
                let t = f64::from(i) / f64::from(count - 1);
                if centered {
                    (t * dx - dx / 2., t * dy - dy / 2.)
                } else {
                    (t * dx, t * dy)
                }
            })
            .collect::<Vec<_>>();
        for y in 0..300 {
            for x in 0..300 {
                assert_eq!(
                    out.get(x, y),
                    direct_motion(&src, x, y, &offsets, centered),
                    "{angle}° at ({x}, {y})"
                );
            }
        }
    }
}

fn median() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.median"))
        .unwrap()
}

fn median_params(radius: i32, percentile: i32) -> Params {
    validate(median().schema(), &[Int(radius), Int(percentile)]).unwrap()
}

#[test]
fn median_schema_and_uniform_layer() {
    let blur = median();
    assert_eq!(blur.category(), Category::Blur);
    let blurs: Vec<_> = effects::effects()
        .iter()
        .filter(|effect| effect.category() == Category::Blur)
        .map(|effect| effect.id())
        .collect();
    assert!(
        blurs
            .windows(3)
            .any(|ids| ids == [gaussian().id(), blur.id(), motion_blur().id()])
    );
    assert_eq!(defaults(blur.schema()), median_params(10, 50));
    assert_eq!(blur.halo(&median_params(200, 100)), 200);
    for (r, p, param) in [
        (0, 50, "radius"),
        (201, 50, "radius"),
        (1, 101, "percentile"),
    ] {
        assert_eq!(
            validate(blur.schema(), &[Int(r), Int(p)]),
            Err(EffectError::InvalidParameter { param })
        );
    }
    let color = Color::rgba(0, 119, 255, 73);
    let src = PixelStore::new(9, 6, color);
    for r in [1, 5, 30] {
        for p in [0, 50, 100] {
            let params = median_params(r, p);
            assert_eq!(blur.halo(&params), r.try_into().unwrap());
            let out = render_layer(blur, &params, &src).unwrap();
            for y in 0..6 {
                for x in 0..9 {
                    assert_eq!(out.get(x, y), color);
                }
            }
        }
    }
}

fn median_source() -> PixelStore {
    let mut src = PixelStore::new(5, 4, Color::TRANSPARENT);
    for y in 0_u8..4 {
        for x in 0_u8..5 {
            let alpha = [255, 128, 0, 255, 64][usize::from((x + y) % 5)];
            let color = Color::rgba(37 * x + 11 * y, 5 * x * x + 3 * y, 200 - 20 * x, alpha);
            src.set(x.into(), y.into(), color).unwrap();
        }
    }
    src
}

#[test]
fn median_selects_white_from_four_black_and_five_white_pixels() {
    let white = Color::rgba(255, 255, 255, 255);
    let mut src = PixelStore::new(3, 3, white);
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        src.set(x, y, Color::rgba(0, 0, 0, 255)).unwrap();
    }
    let out = render_layer(median(), &median_params(1, 50), &src).unwrap();
    assert_eq!(out.get(1, 1), white);
}

#[test]
fn median_commits_independent_rgba_ranks_in_one_step() {
    let mut doc = Document::from_pixels(5, 4, 96., median_source()).unwrap();
    let before = doc.undo_len();
    doc.begin_effect(median(), median_params(1, 50)).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::Median
    );
    let expected = [
        [
            (11, 3, 180, 128),
            (37, 5, 180, 128),
            (74, 20, 160, 64),
            (111, 45, 140, 64),
            (122, 48, 120, 64),
        ],
        [
            (22, 5, 180, 128),
            (48, 8, 180, 128),
            (85, 23, 160, 128),
            (122, 48, 140, 128),
            (133, 51, 120, 128),
        ],
        [
            (33, 8, 180, 64),
            (59, 11, 180, 128),
            (96, 26, 160, 128),
            (133, 51, 140, 128),
            (144, 54, 120, 128),
        ],
        [
            (33, 9, 180, 64),
            (59, 11, 180, 64),
            (96, 26, 160, 128),
            (133, 51, 140, 128),
            (144, 54, 120, 128),
        ],
    ];
    for (y, row) in (0..).zip(expected) {
        for (x, (r, g, b, a)) in (0..).zip(row) {
            assert_eq!(doc.layers()[0].pixels().get(x, y), Color::rgba(r, g, b, a));
        }
    }
}

#[test]
fn median_extreme_percentiles_at_canvas_edge() {
    let src = median_source();
    for (p, expected) in [
        (
            0,
            [
                (0, 0, 160, 0),
                (0, 0, 140, 0),
                (0, 0, 120, 0),
                (37, 5, 120, 0),
                (74, 20, 120, 0),
            ],
        ),
        (
            100,
            [
                (85, 23, 200, 255),
                (122, 48, 200, 255),
                (159, 83, 200, 255),
                (170, 86, 180, 255),
                (170, 86, 160, 255),
            ],
        ),
    ] {
        let out = render_layer(median(), &median_params(2, p), &src).unwrap();
        for (x, (r, g, b, a)) in (0..).zip(expected) {
            assert_eq!(out.get(x, 0), Color::rgba(r, g, b, a));
        }
    }
}

fn direct_histograms(src: &PixelStore, x: u32, y: u32, radius: u32) -> (u32, [[u32; 256]; 4]) {
    direct_weighted_histograms(src, x, y, radius, |_| 1)
}

fn direct_weighted_histograms(
    src: &PixelStore,
    x: u32,
    y: u32,
    radius: u32,
    weight: impl Fn(Color) -> u32,
) -> (u32, [[u32; 256]; 4]) {
    let mut bins = [[0_u32; 256]; 4];
    let mut total = 0_u32;
    let cutoff = ((2 * radius + 1).pow(2) + 2) / 4;
    for sy in y.saturating_sub(radius)..=(y + radius).min(src.height() - 1) {
        for sx in x.saturating_sub(radius)..=(x + radius).min(src.width() - 1) {
            if sx.abs_diff(x).pow(2) + sy.abs_diff(y).pow(2) <= cutoff {
                let c = src.get(sx, sy);
                let w = weight(c);
                bins[0][usize::from(c.r)] += w;
                bins[1][usize::from(c.g)] += w;
                bins[2][usize::from(c.b)] += w;
                bins[3][usize::from(c.a)] += w;
                total += w;
            }
        }
    }
    (total, bins)
}

fn direct_rank(channel: &[u32; 256], rank: u32) -> u8 {
    let mut remaining = rank.max(1);
    for (value, &count) in (0..=255).zip(channel) {
        if count >= remaining {
            return value;
        }
        remaining -= count;
    }
    panic!("missing rank")
}

fn direct_median(src: &PixelStore, x: u32, y: u32, radius: u32) -> Color {
    let (area, bins) = direct_histograms(src, x, y, radius);
    let [r, g, b, a] = bins
        .each_ref()
        .map(|channel| direct_rank(channel, (area * 50).div_ceil(100)));
    Color::rgba(r, g, b, a)
}

fn histogram_tile_source() -> PixelStore {
    let mut src = PixelStore::new(300, 300, Color::TRANSPARENT);
    let mut seed = 42_u32;
    for y in 0..300 {
        for x in 0..300 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let [r, g, b, a] = seed.to_le_bytes();
            src.set(x, y, Color::rgba(r, g, b, a)).unwrap();
        }
    }
    src
}

#[test]
fn median_matches_full_histograms_across_tiles() {
    let src = histogram_tile_source();
    let out = render_layer(median(), &median_params(12, 50), &src).unwrap();
    for y in 0..300 {
        for x in 0..300 {
            assert_eq!(out.get(x, y), direct_median(&src, x, y, 12), "({x}, {y})");
        }
    }
}

fn outline() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("stylize.outline"))
        .unwrap()
}

fn outline_params(thickness: i32, intensity: i32) -> Params {
    validate(outline().schema(), &[Int(thickness), Int(intensity)]).unwrap()
}

#[test]
fn outline_schema_and_uniform_layers() {
    let op = outline();
    assert_eq!(op.category(), Category::Stylize);
    assert!(
        effects::effects()
            .windows(3)
            .any(|group| group
                .iter()
                .map(|e| e.id())
                .eq([emboss().id(), op.id(), relief().id()]))
    );
    assert_eq!(defaults(op.schema()), outline_params(3, 50));
    assert_eq!(op.halo(&outline_params(200, 100)), 200);
    for (t, i, param) in [
        (0, 50, "thickness"),
        (201, 50, "thickness"),
        (1, 101, "intensity"),
    ] {
        assert_eq!(
            validate(op.schema(), &[Int(t), Int(i)]),
            Err(EffectError::InvalidParameter { param })
        );
    }
    for alpha in [255, 128] {
        let src = PixelStore::new(9, 6, Color::rgba(12, 80, 199, alpha));
        for thickness in [1, 10] {
            let out = render_layer(op, &outline_params(thickness, 50), &src).unwrap();
            for y in 0..6 {
                for x in 0..9 {
                    assert_eq!(out.get(x, y), Color::rgba(255, 255, 255, alpha));
                }
            }
        }
    }
}

#[test]
fn outline_commits_channel_ranges_and_upper_alpha_in_one_step() {
    let mut doc = Document::from_pixels(5, 4, 96., median_source()).unwrap();
    let before = doc.undo_len();
    doc.begin_effect(outline(), outline_params(1, 50)).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::Outline
    );
    let expected = [
        [
            (218, 250, 235, 128),
            (207, 247, 235, 128),
            (207, 237, 235, 128),
            (207, 227, 235, 255),
            (218, 220, 235, 255),
        ],
        [
            (218, 249, 235, 128),
            (207, 247, 235, 128),
            (207, 237, 235, 255),
            (207, 227, 235, 255),
            (218, 220, 235, 255),
        ],
        [
            (218, 249, 235, 128),
            (207, 247, 235, 255),
            (207, 237, 235, 255),
            (207, 227, 235, 255),
            (218, 220, 235, 128),
        ],
        [
            (218, 250, 235, 255),
            (207, 247, 235, 255),
            (207, 237, 235, 255),
            (207, 227, 235, 128),
            (218, 220, 235, 128),
        ],
    ];
    for (y, row) in (0..).zip(expected) {
        for (x, (r, g, b, a)) in (0..).zip(row) {
            assert_eq!(doc.layers()[0].pixels().get(x, y), Color::rgba(r, g, b, a));
        }
    }
}

#[test]
fn outline_extreme_intensities_at_canvas_edge() {
    let src = median_source();
    for (i, expected) in [
        (
            100,
            [
                (170, 232, 215, 255),
                (133, 207, 195, 255),
                (96, 172, 175, 255),
                (122, 174, 195, 255),
                (159, 189, 215, 255),
            ],
        ),
        (
            0,
            [
                (255, 255, 255, 128),
                (255, 255, 255, 64),
                (255, 255, 255, 128),
                (255, 255, 255, 64),
                (255, 255, 255, 128),
            ],
        ),
    ] {
        let out = render_layer(outline(), &outline_params(2, i), &src).unwrap();
        for (x, (r, g, b, a)) in (0..).zip(expected) {
            assert_eq!(out.get(x, 0), Color::rgba(r, g, b, a));
        }
    }
}

#[test]
fn outline_matches_full_histograms_across_tiles() {
    let src = histogram_tile_source();
    let out = render_layer(outline(), &outline_params(9, 50), &src).unwrap();
    for y in 0..300 {
        for x in 0..300 {
            let (area, [r, g, b, a]) = direct_histograms(&src, x, y, 9);
            let upper = |channel| direct_rank(channel, 3 * area / 4);
            let edge = |channel| 255 - upper(channel) + direct_rank(channel, area / 4);
            let expected = Color::rgba(edge(&r), edge(&g), edge(&b), upper(&a));
            assert_eq!(out.get(x, y), expected, "({x}, {y})");
        }
    }
}

fn reduce_noise() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("noise.reduce_noise"))
        .unwrap()
}

fn reduce_noise_params(radius: i32, strength: f64) -> Params {
    validate(reduce_noise().schema(), &[Int(radius), Float(strength)]).unwrap()
}

#[test]
fn reduce_noise_schema_and_menu_order() {
    let op = reduce_noise();
    assert_eq!(op.category(), Category::Noise);
    assert!(
        effects::effects()
            .windows(2)
            .any(|pair| { pair[0].id() == add_noise().id() && pair[1].id() == op.id() })
    );
    assert_eq!(defaults(op.schema()), reduce_noise_params(6, 0.4));
    assert_eq!(op.halo(&reduce_noise_params(200, 1.)), 200);
    for (radius, strength, param) in [
        (0, 0.4, "radius"),
        (201, 0.4, "radius"),
        (6, -0.01, "strength"),
        (6, 1.01, "strength"),
    ] {
        assert_eq!(
            validate(op.schema(), &[Int(radius), Float(strength)]),
            Err(EffectError::InvalidParameter { param })
        );
    }
}

#[test]
fn reduce_noise_commits_straight_channels_in_one_step() {
    let mut doc = Document::from_pixels(5, 4, 96., median_source()).unwrap();
    let before = doc.undo_len();
    doc.begin_effect(reduce_noise(), reduce_noise_params(1, 0.4))
        .unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::ReduceNoise
    );
    let expected = [
        [
            (0, 0, 201, 255),
            (36, 4, 180, 128),
            (74, 20, 160, 0),
            (111, 45, 140, 255),
            (149, 81, 120, 64),
        ],
        [
            (10, 3, 200, 128),
            (48, 8, 180, 0),
            (86, 23, 160, 255),
            (122, 48, 140, 64),
            (159, 83, 120, 255),
        ],
        [
            (22, 6, 200, 0),
            (60, 11, 180, 255),
            (96, 26, 160, 64),
            (133, 51, 140, 255),
            (170, 86, 120, 128),
        ],
        [
            (32, 9, 200, 255),
            (69, 14, 180, 64),
            (107, 29, 160, 255),
            (143, 53, 140, 128),
            (181, 89, 120, 0),
        ],
    ];
    for (y, row) in (0..).zip(expected) {
        for (x, (r, g, b, a)) in (0..).zip(row) {
            assert_eq!(doc.layers()[0].pixels().get(x, y), Color::rgba(r, g, b, a));
        }
    }
}

#[test]
fn reduce_noise_zero_strength_copies_pixels_without_a_halo() {
    let src = median_source();
    let params = reduce_noise_params(200, 0.);
    assert_eq!(reduce_noise().halo(&params), 0);
    let out = render_layer(reduce_noise(), &params, &src).unwrap();
    for y in 0..4 {
        for x in 0..5 {
            assert_eq!(out.get(x, y), src.get(x, y));
        }
    }
}

#[test]
fn reduce_noise_preserves_nonzero_strength_results() {
    let mut src = PixelStore::new(2, 2, Color::rgba(30, 220, 50, 255));
    src.set(1, 0, Color::rgba(190, 40, 130, 128)).unwrap();
    src.set(0, 1, Color::rgba(90, 110, 210, 255)).unwrap();
    src.set(1, 1, Color::rgba(10, 20, 30, 0)).unwrap();
    // Captured before the zero-strength shortcut, in row-major order.
    let partial = [
        (29, 222, 49, 255),
        (191, 39, 130, 128),
        (88, 110, 212, 255),
        (10, 20, 30, 0),
    ];
    let full = [
        (26, 224, 46, 255),
        (192, 37, 130, 128),
        (85, 110, 214, 255),
        (10, 20, 30, 0),
    ];
    for (strength, expected) in [(0.4, partial), (1., full)] {
        let params = reduce_noise_params(2, strength);
        let out = render_layer(reduce_noise(), &params, &src).unwrap();
        for (i, (r, g, b, a)) in (0..).zip(expected) {
            assert_eq!(out.get(i % 2, i / 2), Color::rgba(r, g, b, a));
        }
    }
}

#[test]
fn reduce_noise_strength_extremes() {
    let src = median_source();
    let out = render_layer(reduce_noise(), &reduce_noise_params(2, 1.), &src).unwrap();
    let row = [
        (0, 0, 201, 255),
        (37, 3, 181, 128),
        (74, 20, 160, 0),
        (114, 46, 138, 255),
        (149, 82, 119, 64),
    ];
    for (x, (r, g, b, a)) in (0..).zip(row) {
        assert_eq!(out.get(x, 0), Color::rgba(r, g, b, a));
    }
    let unchanged = render_layer(reduce_noise(), &reduce_noise_params(2, 0.), &src).unwrap();
    for y in 0..4 {
        for x in 0..5 {
            assert_eq!(unchanged.get(x, y), src.get(x, y));
        }
    }
}

#[test]
fn reduce_noise_ignores_hidden_rgb_at_visible_edges() {
    let visible = Color::rgba(100, 80, 60, 255);
    for red in [0, 255] {
        let mut src = PixelStore::new(3, 1, Color::rgba(red, 0, 0, 0));
        src.set(1, 0, visible).unwrap();
        let out = render_layer(reduce_noise(), &reduce_noise_params(1, 1.), &src).unwrap();
        assert_eq!(out.get(1, 0), visible);
    }
}

#[test]
fn reduce_noise_preserves_hidden_rgb_with_and_without_visible_neighbors() {
    let hidden = Color::rgba(80, 120, 160, 0);
    let mut src = PixelStore::new(3, 1, hidden);
    src.set(0, 0, Color::rgba(255, 255, 255, 255)).unwrap();
    let out = render_layer(reduce_noise(), &reduce_noise_params(1, 1.), &src).unwrap();
    assert_eq!(out.get(1, 0), hidden);
    assert_eq!(out.get(2, 0), hidden);
}

#[test]
fn reduce_noise_weights_partial_alpha_in_the_rank() {
    let mut src = PixelStore::new(3, 1, Color::rgba(255, 255, 255, 255));
    src.set(1, 0, Color::rgba(128, 128, 128, 255)).unwrap();
    // With half-transparent black the center rank falls from 0.5 to (128 + 255/2) / 638.
    for (alpha, expected) in [(255, 128), (128, 131)] {
        src.set(0, 0, Color::rgba(0, 0, 0, alpha)).unwrap();
        let out = render_layer(reduce_noise(), &reduce_noise_params(1, 1.), &src).unwrap();
        assert_eq!(
            out.get(1, 0),
            Color::rgba(expected, expected, expected, 255)
        );
    }
}

#[test]
fn reduce_noise_preserves_uniform_layers() {
    for color in [
        Color::rgba(0, 0, 0, 255),
        Color::rgba(128, 128, 128, 255),
        Color::rgba(255, 255, 255, 255),
        Color::rgba(13, 183, 240, 72),
        Color::rgba(204, 55, 32, 255),
    ] {
        let src = PixelStore::new(23, 23, color);
        for radius in [3, 10] {
            for strength in [0.4, 1.] {
                let params = reduce_noise_params(radius, strength);
                let out = render_layer(reduce_noise(), &params, &src).unwrap();
                for y in 0..23 {
                    for x in 0..23 {
                        assert_eq!(out.get(x, y), color);
                    }
                }
            }
        }
    }
}

fn local_blue_deviation(src: &PixelStore) -> f64 {
    let mut sum = 0.;
    let mut squares = 0.;
    for y in 246..266 {
        for x in 246..266 {
            let v = f64::from(src.get(x, y).b);
            sum += v;
            squares += v * v;
        }
    }
    (squares / 400. - (sum / 400.).powi(2)).sqrt()
}

#[test]
fn reduce_noise_matches_full_histograms_across_tiles() {
    let mut src = histogram_tile_source();
    // Average independent bytes for noise concentrated around mid-blue.
    for y in 0..300 {
        for x in 0..300 {
            let c = src.get(x, y);
            src.set(
                x,
                y,
                Color {
                    b: c.b.midpoint(c.a),
                    ..c
                },
            )
            .unwrap();
        }
    }
    let out = render_layer(reduce_noise(), &reduce_noise_params(9, 0.4), &src).unwrap();
    for y in 0..300 {
        for x in 0..300 {
            let c = src.get(x, y);
            if c.a == 0 {
                assert_eq!(out.get(x, y), c);
                continue;
            }
            let (total, bins) =
                direct_weighted_histograms(&src, x, y, 9, |pixel| u32::from(pixel.a));
            let [r, g, b] = [c.r, c.g, c.b].map(f64::from);
            let intensity = (0.114 * b + 0.587 * g + 0.299 * r) / 255.;
            let scale = 0.2 * 0.4 * (1. - 0.75 * intensity);
            let channel = |i: usize, value: u8| {
                let below: u32 = bins[i].iter().take(usize::from(value)).sum();
                let equal = bins[i][usize::from(value)];
                let fraction = f64::from(2 * below + equal) / f64::from(2 * total);
                let lo = f64::from(direct_rank(&bins[i], 1));
                let hi = f64::from(direct_rank(&bins[i], total));
                let rank = lo + (hi - lo) * fraction;
                let v = f64::from(value);
                (v + scale * (v - rank)).round().clamp(0., 255.) as u8
            };
            let expected = Color::rgba(channel(0, c.r), channel(1, c.g), channel(2, c.b), c.a);
            assert_eq!(out.get(x, y), expected, "({x}, {y})");
        }
    }
    assert!(local_blue_deviation(&out) < local_blue_deviation(&src));
}

fn sharpen() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("photo.sharpen"))
        .unwrap()
}

fn sharpen_params(amount: i32) -> Params {
    validate(sharpen().schema(), &[Int(amount)]).unwrap()
}

#[test]
fn sharpen_schema_menu_order_and_uniform_image() {
    let op = sharpen();
    assert_eq!(op.category(), Category::Photo);
    let order = [reduce_noise().id(), op.id(), emboss().id()];
    assert!(
        effects::effects()
            .windows(3)
            .any(|group| group.iter().map(|e| e.id()).eq(order))
    );
    assert_eq!(defaults(op.schema()), sharpen_params(2));
    for amount in [0, 21] {
        assert_eq!(
            validate(op.schema(), &[Int(amount)]),
            Err(EffectError::InvalidParameter { param: "amount" })
        );
    }
    let color = Color::rgba(0, 119, 255, 73);
    let src = PixelStore::new(9, 6, color);
    for amount in [1, 20] {
        let params = sharpen_params(amount);
        assert_eq!(op.halo(&params), amount as u32);
        let out = render_layer(op, &params, &src).unwrap();
        for y in 0..6 {
            for x in 0..9 {
                assert_eq!(out.get(x, y), color);
            }
        }
    }
}

#[test]
fn sharpen_commits_straight_rgba_in_one_step() {
    let mut doc = Document::from_pixels(5, 4, 96., median_source()).unwrap();
    let before = doc.undo_len();
    doc.begin_effect(sharpen(), sharpen_params(1)).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(
        doc.history_step(before + 1).unwrap().label,
        HistoryLabel::Sharpen
    );
    let expected = [
        [
            (0, 0, 210, 255),
            (37, 5, 180, 128),
            (74, 20, 160, 0),
            (111, 45, 140, 255),
            (161, 96, 120, 64),
        ],
        [
            (6, 2, 210, 128),
            (48, 8, 180, 0),
            (85, 23, 160, 255),
            (122, 48, 140, 64),
            (172, 99, 120, 255),
        ],
        [
            (17, 5, 210, 0),
            (59, 11, 180, 255),
            (96, 26, 160, 64),
            (133, 51, 140, 255),
            (183, 102, 120, 128),
        ],
        [
            (33, 9, 210, 255),
            (76, 16, 180, 64),
            (113, 31, 160, 255),
            (150, 56, 140, 128),
            (200, 107, 120, 0),
        ],
    ];
    for (y, row) in (0..).zip(expected) {
        for (x, (r, g, b, a)) in (0..).zip(row) {
            assert_eq!(doc.layers()[0].pixels().get(x, y), Color::rgba(r, g, b, a));
        }
    }
}

#[test]
fn sharpen_default_amount_at_canvas_edge() {
    let out = render_layer(sharpen(), &defaults(sharpen().schema()), &median_source()).unwrap();
    let expected = [
        (0, 0, 210, 255),
        (26, 2, 180, 128),
        (69, 19, 160, 0),
        (111, 45, 140, 255),
        (161, 96, 110, 64),
    ];
    for (x, (r, g, b, a)) in (0..).zip(expected) {
        assert_eq!(out.get(x, 0), Color::rgba(r, g, b, a));
    }
}

#[test]
fn sharpen_matches_direct_medians_across_tiles() {
    let src = histogram_tile_source();
    let out = render_layer(sharpen(), &sharpen_params(9), &src).unwrap();
    let channel = |s: u8, m: u8| {
        let s = f64::from(s);
        (s + 0.5 * (s - f64::from(m))).round().clamp(0., 255.) as u8
    };
    for y in 0..300 {
        for x in 0..300 {
            let s = src.get(x, y);
            let m = direct_median(&src, x, y, 9);
            let expected =
                Color::rgba(channel(s.r, m.r), channel(s.g, m.g), channel(s.b, m.b), s.a);
            let actual = out.get(x, y);
            assert_eq!(actual.a, s.a, "({x}, {y})");
            assert_eq!(actual, expected, "({x}, {y})");
        }
    }
}

fn zoom_blur() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.zoom"))
        .unwrap()
}

fn zoom_params(amount: i32, x: f64, y: f64) -> Params {
    validate(zoom_blur().schema(), &[Int(amount), Float(x), Float(y)]).unwrap()
}

#[test]
fn zoom_blur_schema_and_identity() {
    let blur = zoom_blur();
    assert_eq!(blur.category(), Category::Blur);
    assert!(
        effects::effects()
            .windows(5)
            .any(|group| group[0].id() == radial_blur().id()
                && group[1].id() == sketch_blur().id()
                && group[2].id() == square_blur().id()
                && group[3].id() == surface_blur().id()
                && group[4].id() == blur.id())
    );
    assert_eq!(defaults(blur.schema()), zoom_params(10, 0., 0.));
    for amount in [-1, 101] {
        assert!(validate(blur.schema(), &[Int(amount), Float(0.), Float(0.)]).is_err());
    }
    for offset in [-2.01, 2.01] {
        assert!(validate(blur.schema(), &[Int(10), Float(offset), Float(0.)]).is_err());
        assert!(validate(blur.schema(), &[Int(10), Float(0.), Float(offset)]).is_err());
    }
    let params = zoom_params(0, 0., 0.);
    assert_eq!(blur.halo(&params), 0);
    let src = median_source();
    let out = render_layer(blur, &params, &src).unwrap();
    for y in 0..4 {
        for x in 0..5 {
            assert_eq!(out.get(x, y), src.get(x, y));
        }
    }

    let hidden = Color::rgba(42, 17, 9, 0);
    let src = PixelStore::new(3, 1, hidden);
    let out = render_layer(blur, &zoom_params(100, 0., 0.), &src).unwrap();
    for x in 0..3 {
        assert_eq!(out.get(x, 0), hidden);
    }
}

#[test]
fn zoom_blur_averages_alternating_columns_on_long_paths() {
    let mut src = PixelStore::new(1025, 1, Color::rgba(0, 0, 0, 255));
    for x in (0..1025).step_by(2) {
        src.set(x, 0, Color::rgba(255, 255, 255, 255)).unwrap();
    }
    let out = render_layer(zoom_blur(), &zoom_params(100, -1., 0.), &src).unwrap();
    for x in [512, 1024] {
        assert_eq!(out.get(x, 0), Color::rgba(128, 128, 128, 255));
    }
}

fn check_blur(
    blur: &'static dyn effects::Effect,
    label: HistoryLabel,
    params: Params,
    halo: u32,
    expected: [[(u8, u8, u8, u8); 5]; 4],
) {
    assert_eq!(blur.halo(&params), halo);
    let mut doc = Document::from_pixels(5, 4, 96., median_source()).unwrap();
    let before = doc.undo_len();
    doc.begin_effect(blur, params).unwrap();
    assert!(doc.commit_effect().unwrap());
    assert_eq!(doc.undo_len(), before + 1);
    assert_eq!(doc.history_step(before + 1).unwrap().label, label);
    for (y, row) in (0..).zip(expected) {
        for (x, (r, g, b, a)) in (0..).zip(row) {
            assert_eq!(
                doc.layers()[0].pixels().get(x, y),
                Color::rgba(r, g, b, a),
                "({x}, {y})"
            );
        }
    }
}

#[test]
fn zoom_blur_halfway_to_center() {
    check_blur(
        zoom_blur(),
        HistoryLabel::ZoomBlur,
        zoom_params(50, 0., 0.),
        1,
        [
            [
                (7, 1, 197, 144),
                (56, 12, 172, 120),
                (85, 23, 160, 96),
                (106, 40, 145, 203),
                (129, 60, 132, 112),
            ],
            [
                (26, 5, 194, 88),
                (80, 20, 165, 68),
                (85, 23, 160, 231),
                (107, 37, 149, 112),
                (150, 73, 126, 177),
            ],
            [
                (58, 11, 181, 104),
                (63, 13, 177, 203),
                (92, 25, 160, 88),
                (127, 47, 143, 207),
                (146, 64, 132, 174),
            ],
            [
                (45, 10, 191, 203),
                (73, 16, 175, 112),
                (106, 29, 160, 183),
                (133, 48, 144, 148),
                (138, 54, 139, 112),
            ],
        ],
    );
}

#[test]
fn zoom_blur_to_top_left() {
    check_blur(
        zoom_blur(),
        HistoryLabel::ZoomBlur,
        zoom_params(100, -1., -1.),
        1,
        [
            [
                (0, 0, 200, 255),
                (12, 2, 193, 192),
                (12, 2, 193, 128),
                (52, 19, 172, 160),
                (61, 25, 167, 140),
            ],
            [
                (4, 1, 200, 192),
                (4, 1, 198, 128),
                (41, 11, 180, 181),
                (46, 14, 178, 143),
                (80, 35, 160, 167),
            ],
            [
                (4, 1, 200, 128),
                (27, 5, 191, 181),
                (31, 8, 187, 131),
                (70, 24, 168, 179),
                (78, 30, 163, 161),
            ],
            [
                (15, 4, 200, 160),
                (27, 5, 192, 143),
                (54, 13, 181, 179),
                (65, 21, 173, 143),
                (69, 24, 169, 135),
            ],
        ],
    );
}

fn direct_zoom(src: &PixelStore, x: u32, y: u32, dx: f64, dy: f64) -> Color {
    use hoshi_core::convert::saturating_u32;

    let steps = saturating_u32((dx * dx + dy * dy).sqrt().ceil());
    assert!(steps <= 512);
    if steps == 0 {
        return src.get(x, y);
    }
    direct_path(src, src.get(x, y), steps, |i| {
        let axis = |p: u32, d: f64| f64::from(p) + d * f64::from(i) / f64::from(steps);
        (axis(x, dx), axis(y, dy))
    })
}

fn direct_path(
    src: &PixelStore,
    fallback: Color,
    steps: u32,
    point: impl Fn(u32) -> (f64, f64),
) -> Color {
    use hoshi_core::convert::{saturating_u8, saturating_u32};
    let mut sums = [0.; 4];
    for i in 0..=steps {
        let (px, py) = point(i);
        let axis = |pos: f64, size: u32| {
            let pos = pos.clamp(0., f64::from(size - 1));
            let lo = saturating_u32(pos.floor());
            let hi = saturating_u32(pos.ceil());
            [(lo, 1. - pos.fract()), (hi, pos.fract())]
        };
        let mut sample = [0.; 4];
        for (sy, wy) in axis(py, src.height()) {
            for (sx, wx) in axis(px, src.width()) {
                let c = src.get(sx, sy);
                let a = f64::from(c.a);
                for (total, channel) in sample.iter_mut().zip([c.r, c.g, c.b, 255]) {
                    *total += f64::from(channel) * a / 255. * (wx * wy);
                }
            }
        }
        for (total, value) in sums.iter_mut().zip(sample) {
            *total += value;
        }
    }
    let [r, g, b, a] = sums.map(|v| v / f64::from(steps + 1));
    if a == 0. {
        return fallback;
    }
    let [r, g, b] = [r, g, b].map(|v| saturating_u8((v * 255. / a).round()));
    Color::rgba(r, g, b, saturating_u8(a.round()))
}

#[test]
fn zoom_blur_matches_direct_reference_across_tiles() {
    let src = histogram_tile_source();
    let out = render_layer(zoom_blur(), &zoom_params(40, 0.3, -0.6), &src).unwrap();
    for y in 0..300 {
        for x in 0..300 {
            let dx = (149.5 * 1.3 - f64::from(x)) * 40. / 100.;
            let dy = (149.5 * 0.4 - f64::from(y)) * 40. / 100.;
            assert_eq!(out.get(x, y), direct_zoom(&src, x, y, dx, dy), "({x}, {y})");
        }
    }
}

#[test]
fn zoom_blur_clamps_outside_samples_on_long_paths() {
    let mut src = PixelStore::new(301, 1, Color::rgba(0, 0, 0, 255));
    src.set(225, 0, Color::rgba(0, 160, 0, 255)).unwrap();
    src.set(300, 0, Color::rgba(255, 0, 0, 255)).unwrap();
    let out = render_layer(zoom_blur(), &zoom_params(100, 2., -2.), &src).unwrap();
    assert_eq!(out.get(0, 0), direct_zoom(&src, 0, 0, 450., 0.));
}

fn radial_blur() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.radial"))
        .unwrap()
}

fn radial_params(angle: f64, x: f64, y: f64, quality: i32) -> Params {
    validate(
        radial_blur().schema(),
        &[Float(angle), Float(x), Float(y), Int(quality)],
    )
    .unwrap()
}

#[test]
fn radial_blur_schema_and_identity() {
    let blur = radial_blur();
    assert_eq!(blur.category(), Category::Blur);
    assert!(
        effects::effects()
            .windows(2)
            .any(|pair| pair[0].id() == motion_blur().id() && pair[1].id() == blur.id())
    );
    assert_eq!(defaults(blur.schema()), radial_params(2., 0., 0., 2));
    for (angle, quality) in [(360.5, 2), (2., 0), (2., 6)] {
        assert!(
            validate(
                blur.schema(),
                &[Float(angle), Float(0.), Float(0.), Int(quality)]
            )
            .is_err()
        );
    }
    let params = radial_params(0., 0., 0., 2);
    assert_eq!(blur.halo(&params), 0);
    let src = median_source();
    let out = render_layer(blur, &params, &src).unwrap();
    for y in 0..4 {
        for x in 0..5 {
            assert_eq!(out.get(x, y), src.get(x, y));
        }
    }
}

#[test]
fn radial_blur_quarter_turn() {
    check_blur(
        radial_blur(),
        HistoryLabel::RadialBlur,
        radial_params(90., 0., 0., 2),
        1,
        [
            [
                (10, 2, 196, 125),
                (42, 13, 179, 98),
                (88, 33, 153, 102),
                (125, 57, 135, 141),
                (141, 69, 127, 147),
            ],
            [
                (22, 4, 194, 122),
                (63, 13, 175, 101),
                (88, 25, 159, 170),
                (121, 46, 143, 140),
                (143, 69, 128, 177),
            ],
            [
                (26, 6, 195, 102),
                (70, 15, 175, 153),
                (94, 29, 160, 138),
                (127, 47, 144, 177),
                (155, 74, 126, 142),
            ],
            [
                (51, 13, 189, 140),
                (86, 23, 170, 140),
                (106, 32, 159, 176),
                (129, 48, 146, 164),
                (145, 64, 134, 130),
            ],
        ],
    );
}

#[test]
fn radial_blur_around_transparent_corner() {
    check_blur(
        radial_blur(),
        HistoryLabel::RadialBlur,
        radial_params(45., 1., 1., 1),
        1,
        [
            [
                (8, 1, 196, 119),
                (55, 17, 172, 102),
                (114, 48, 138, 67),
                (107, 43, 144, 156),
                (130, 62, 131, 120),
            ],
            [
                (27, 6, 194, 140),
                (52, 11, 186, 45),
                (87, 26, 159, 201),
                (131, 59, 136, 176),
                (153, 77, 124, 181),
            ],
            [
                (29, 7, 198, 118),
                (66, 15, 176, 166),
                (103, 30, 157, 176),
                (137, 55, 138, 183),
                (158, 75, 127, 143),
            ],
            [
                (34, 9, 198, 179),
                (72, 16, 176, 120),
                (110, 32, 157, 181),
                (141, 53, 140, 143),
                (181, 89, 120, 0),
            ],
        ],
    );
}

#[test]
fn radial_blur_matches_direct_reference_across_tiles() {
    use hoshi_core::convert::saturating_u32;
    let src = histogram_tile_source();
    let out = render_layer(radial_blur(), &radial_params(30., -0.4, 0.2, 3), &src).unwrap();
    let (cx, cy) = (149.5 * 0.6, 149.5 * 1.2);
    for y in 0..300 {
        for x in 0..300 {
            let (dx, dy) = (f64::from(x) - cx, f64::from(y) - cy);
            let radius = (dx * dx + dy * dy).sqrt();
            let steps = saturating_u32((radius * std::f64::consts::PI / 4.).ceil());
            let expected = direct_path(&src, src.get(x, y), steps, |i| {
                let theta = (-15. + 30. * f64::from(i) / f64::from(steps)).to_radians();
                (
                    cx + dx * theta.cos() - dy * theta.sin(),
                    cy + dy * theta.cos() + dx * theta.sin(),
                )
            });
            assert_eq!(out.get(x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
fn radial_blur_full_turn_weights_all_four_directions_equally() {
    let mut src = PixelStore::new(3, 3, Color::rgba(0, 0, 0, 255));
    src.set(1, 0, Color::rgba(255, 255, 255, 255)).unwrap();
    let out = render_layer(radial_blur(), &radial_params(360., 0., 0., 1), &src).unwrap();
    for (x, y) in [(1, 0), (2, 1), (1, 2), (0, 1)] {
        assert_eq!(out.get(x, y), Color::rgba(64, 64, 64, 255));
    }
}

#[test]
fn radial_blur_preserves_uniform_hidden_red_through_invert_alpha() {
    let src = PixelStore::new(3, 3, Color::rgba(255, 0, 0, 0));
    let mut doc = Document::from_pixels(3, 3, 96., src).unwrap();
    doc.begin_effect(radial_blur(), radial_params(90., 0., 0., 1))
        .unwrap();
    doc.commit_effect().unwrap();
    let invert = &adjustments()[4];
    doc.begin_effect(invert, defaults(invert.schema())).unwrap();
    assert!(doc.commit_effect().unwrap());
    for y in 0..3 {
        for x in 0..3 {
            assert_eq!(
                doc.layers()[0].pixels().get(x, y),
                Color::rgba(255, 0, 0, 255)
            );
        }
    }
}

#[test]
fn radial_blur_caps_a_full_turn_at_512_samples() {
    let mut src = PixelStore::new(101, 1, Color::rgba(0, 0, 0, 255));
    src.set(100, 0, Color::rgba(255, 255, 255, 255)).unwrap();
    let out = render_layer(radial_blur(), &radial_params(360., -1., 0., 5), &src).unwrap();
    let expected = direct_path(&src, src.get(100, 0), 511, |i| {
        let theta = (f64::from(i) / 256. - 1.) * std::f64::consts::PI;
        (100. * theta.cos(), 100. * theta.sin())
    });
    assert_eq!(out.get(100, 0), expected);
}

#[test]
fn curve_outputs_preserve_identity_and_interpolate_control_points() {
    for (i, output) in (0..=255).zip(CurvePoints::IDENTITY.outputs()) {
        assert_eq!(output, f64::from(i));
    }
    let outputs = CurvePoints::new(&[(0, 0), (128, 200), (255, 255)])
        .unwrap()
        .outputs();
    assert_eq!(outputs[128], 200.);
    assert!(outputs.iter().all(|y| (0.0..=255.).contains(y)));
}

fn bokeh_blur() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.bokeh"))
        .unwrap()
}

#[test]
fn bokeh_blur_schema_and_identity() {
    let blur = bokeh_blur();
    assert_eq!(effects::effects()[0].id(), blur.id());
    assert_eq!(blur.category(), Category::Blur);
    assert_eq!(defaults(blur.schema()), blur_params(10, 0));
    assert!(matches!(
        validate(blur.schema(), &[Int(201), Choice(0)]),
        Err(EffectError::InvalidParameter { param: "radius" })
    ));
    let src = median_source();
    for gamma in [0, 1] {
        let out = render_layer(blur, &blur_params(0, gamma), &src).unwrap();
        for y in 0..4 {
            for x in 0..5 {
                assert_eq!(out.get(x, y), src.get(x, y));
            }
        }
    }
}

#[test]
fn bokeh_blur_linear_light() {
    check_blur(
        bokeh_blur(),
        HistoryLabel::BokehBlur,
        blur_params(2, 0),
        2,
        [
            [
                (54, 11, 183, 128),
                (75, 24, 174, 128),
                (102, 43, 162, 152),
                (126, 57, 143, 133),
                (132, 60, 138, 160),
            ],
            [
                (54, 12, 185, 128),
                (85, 27, 172, 149),
                (109, 45, 160, 142),
                (119, 50, 150, 140),
                (132, 59, 139, 133),
            ],
            [
                (66, 15, 182, 151),
                (86, 27, 174, 140),
                (109, 44, 161, 138),
                (121, 51, 149, 136),
                (129, 55, 143, 157),
            ],
            [
                (71, 17, 182, 128),
                (93, 30, 170, 151),
                (106, 39, 164, 133),
                (121, 51, 151, 157),
                (138, 61, 140, 144),
            ],
        ],
    );
}

#[test]
fn bokeh_blur_encoded() {
    check_blur(
        bokeh_blur(),
        HistoryLabel::BokehBlur,
        blur_params(1, 1),
        1,
        [
            [
                (12, 2, 195, 128),
                (36, 9, 183, 128),
                (89, 30, 155, 117),
                (121, 52, 139, 149),
                (135, 64, 130, 160),
            ],
            [
                (28, 5, 190, 128),
                (45, 10, 181, 121),
                (92, 30, 157, 142),
                (127, 54, 138, 149),
                (139, 64, 131, 170),
            ],
            [
                (42, 9, 191, 117),
                (66, 17, 177, 142),
                (101, 31, 158, 149),
                (126, 50, 143, 156),
                (148, 66, 131, 138),
            ],
            [
                (49, 10, 189, 144),
                (69, 17, 179, 149),
                (103, 32, 159, 170),
                (130, 48, 145, 138),
                (145, 61, 135, 128),
            ],
        ],
    );
}

#[test]
fn bokeh_blur_preserves_hidden_rgb_and_sparse_tiles() {
    let mut src = PixelStore::new(300, 3, Color::rgba(19, 83, 201, 0));
    src.set(1, 1, Color::rgba(255, 0, 0, 0)).unwrap();
    for gamma in [0, 1] {
        let out = render_layer(bokeh_blur(), &blur_params(2, gamma), &src).unwrap();
        assert_eq!(out.to_vec(), src.to_vec());
        assert_eq!(out.allocated_bytes(), src.allocated_bytes());
    }
}

#[test]
fn invert_alpha_reveals_hidden_rgb_after_bokeh_blur() {
    let src = PixelStore::new(3, 3, Color::rgba(19, 83, 201, 0));
    let invert = &adjustments()[4];
    for gamma in [0, 1] {
        let blurred = render_layer(bokeh_blur(), &blur_params(1, gamma), &src).unwrap();
        let out = render_layer(invert, &defaults(invert.schema()), &blurred).unwrap();
        assert_eq!(out.to_vec(), vec![Color::rgba(19, 83, 201, 255); 9]);
    }
}

#[test]
fn bokeh_blur_matches_direct_kernel_across_tiles() {
    let src = histogram_tile_source();
    let rows: Vec<Vec<_>> = (0..300)
        .map(|y| (0..300).map(|x| src.get(x, y)).collect())
        .collect();
    let decode = blur_decode_table();
    let outputs =
        [0, 1].map(|gamma| render_layer(bokeh_blur(), &blur_params(9, gamma), &src).unwrap());
    for y in 0..300 {
        for x in 0..300 {
            assert_eq!(
                outputs.each_ref().map(|out| out.get(x, y)),
                direct_blur(&rows, x as usize, y as usize, 9, &decode, |dx, dy, r| {
                    i64::from(dx * dx + dy * dy <= ((2 * r + 1).pow(2) + 2) / 4)
                }),
                "({x}, {y})"
            );
        }
    }
}

fn square_blur() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.square"))
        .unwrap()
}

#[test]
fn square_blur_schema_and_identity() {
    let blur = square_blur();
    assert_eq!(blur.category(), Category::Blur);
    assert_eq!(defaults(blur.schema()), blur_params(2, 0));
    assert!(matches!(
        validate(blur.schema(), &[Int(201), Choice(0)]),
        Err(EffectError::InvalidParameter { param: "radius" })
    ));
    let src = median_source();
    for gamma in [0, 1] {
        let out = render_layer(blur, &blur_params(0, gamma), &src).unwrap();
        for y in 0..4 {
            for x in 0..5 {
                assert_eq!(out.get(x, y), src.get(x, y));
            }
        }
    }
}

#[test]
fn square_blur_linear_light() {
    check_blur(
        square_blur(),
        HistoryLabel::SquareBlur,
        blur_params(1, 0),
        1,
        [
            [
                (17, 2, 195, 128),
                (52, 11, 184, 128),
                (94, 34, 155, 117),
                (125, 58, 140, 149),
                (137, 67, 130, 160),
            ],
            [
                (37, 5, 190, 128),
                (57, 12, 182, 121),
                (98, 34, 158, 142),
                (131, 59, 139, 149),
                (141, 66, 132, 170),
            ],
            [
                (46, 9, 191, 117),
                (74, 18, 178, 142),
                (105, 35, 159, 149),
                (130, 56, 144, 156),
                (149, 69, 131, 138),
            ],
            [
                (51, 11, 189, 144),
                (76, 19, 179, 149),
                (109, 36, 160, 170),
                (132, 52, 145, 138),
                (146, 63, 135, 128),
            ],
        ],
    );
}

#[test]
fn square_blur_encoded() {
    check_blur(
        square_blur(),
        HistoryLabel::SquareBlur,
        blur_params(2, 1),
        2,
        [
            [
                (45, 10, 181, 121),
                (72, 23, 167, 138),
                (91, 36, 157, 140),
                (110, 44, 147, 144),
                (127, 54, 138, 149),
            ],
            [
                (54, 13, 181, 138),
                (75, 24, 169, 148),
                (89, 33, 161, 140),
                (110, 42, 149, 136),
                (125, 50, 141, 144),
            ],
            [
                (54, 13, 181, 138),
                (75, 24, 169, 148),
                (89, 33, 161, 140),
                (110, 42, 149, 136),
                (125, 50, 141, 144),
            ],
            [
                (66, 17, 177, 142),
                (84, 26, 167, 144),
                (98, 36, 159, 140),
                (114, 43, 150, 144),
                (126, 50, 143, 156),
            ],
        ],
    );
}

#[test]
fn square_blur_matches_direct_kernel_across_tiles() {
    let src = histogram_tile_source();
    let rows: Vec<Vec<_>> = (0..300)
        .map(|y| (0..300).map(|x| src.get(x, y)).collect())
        .collect();
    let decode = blur_decode_table();
    let outputs =
        [0, 1].map(|gamma| render_layer(square_blur(), &blur_params(7, gamma), &src).unwrap());
    for y in 0..300 {
        for x in 0..300 {
            assert_eq!(
                outputs.each_ref().map(|out| out.get(x, y)),
                direct_blur(&rows, x as usize, y as usize, 7, &decode, |_, _, _| 1),
                "({x}, {y})"
            );
        }
    }
}

#[test]
fn square_blur_preserves_hidden_rgb_and_sparse_tiles() {
    let mut src = PixelStore::new(300, 3, Color::rgba(19, 83, 201, 0));
    src.set(1, 1, Color::rgba(255, 0, 0, 0)).unwrap();
    src.set(2, 1, Color::TRANSPARENT).unwrap();
    for gamma in [0, 1] {
        let out = render_layer(square_blur(), &blur_params(2, gamma), &src).unwrap();
        assert_eq!(out.to_vec(), src.to_vec());
        assert_eq!(out.allocated_bytes(), src.allocated_bytes());
    }
}

#[test]
fn square_blur_srgb_rounds_linear_midpoint_up() {
    let mut src = PixelStore::new(2, 1, Color::rgba(9, 9, 9, 255));
    src.set(1, 0, Color::rgba(10, 10, 10, 255)).unwrap();
    let out = render_layer(square_blur(), &blur_params(1, 0), &src).unwrap();
    // Both codes are linear, so the exact midpoint is 9.5.
    assert_eq!(out.to_vec(), vec![Color::rgba(10, 10, 10, 255); 2]);
}

#[test]
fn square_blur_max_radius_matches_direct_kernel_at_clipped_edges() {
    let src = histogram_tile_source();
    let rows: Vec<Vec<_>> = (0..300)
        .map(|y| (0..300).map(|x| src.get(x, y)).collect())
        .collect();
    let decode = blur_decode_table();
    let outputs =
        [0, 1].map(|gamma| render_layer(square_blur(), &blur_params(200, gamma), &src).unwrap());
    for (x, y) in [
        (0, 0),
        (99, 99),
        (128, 127),
        (200, 201),
        (255, 256),
        (299, 299),
    ] {
        assert_eq!(
            outputs.each_ref().map(|out| out.get(x, y)),
            direct_blur(&rows, x as usize, y as usize, 200, &decode, |_, _, _| 1),
            "({x}, {y})"
        );
    }
}

fn fragment() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.fragment"))
        .unwrap()
}

fn fragment_params(count: i32, distance: i32, rotation: f64) -> Params {
    validate(
        fragment().schema(),
        &[Int(count), Int(distance), Float(rotation)],
    )
    .unwrap()
}

#[test]
fn fragment_schema_order_and_identity() {
    let blur = fragment();
    assert_eq!(blur.category(), Category::Blur);
    assert!(
        effects::effects()
            .windows(2)
            .any(|pair| pair[0].id() == blur.id() && pair[1].id() == gaussian().id())
    );
    assert_eq!(defaults(blur.schema()), fragment_params(4, 8, 0.));
    for (count, distance, rotation) in [
        (1, 8, 0.),
        (51, 8, 0.),
        (4, 101, 0.),
        (4, -1, 0.),
        (4, 8, -1.),
        (4, 8, 361.),
    ] {
        assert!(validate(blur.schema(), &[Int(count), Int(distance), Float(rotation)]).is_err());
    }
    assert_eq!(blur.halo(&fragment_params(50, 100, 360.)), 100);
    let params = fragment_params(2, 0, 17.);
    assert_eq!(blur.halo(&params), 0);
    let src = median_source();
    let out = render_layer(blur, &params, &src).unwrap();
    for y in 0..4 {
        for x in 0..5 {
            assert_eq!(out.get(x, y), src.get(x, y));
        }
    }
}

#[test]
fn fragment_splits_an_isolated_pixel_into_four_neighbors() {
    let hidden = Color::rgba(7, 8, 9, 0);
    let mut src = PixelStore::new(5, 5, hidden);
    src.set(2, 2, Color::rgba(200, 40, 20, 255)).unwrap();
    let out = render_layer(fragment(), &fragment_params(4, 1, 0.), &src).unwrap();
    for y in 0..5 {
        for x in 0..5 {
            let expected = match (x, y) {
                (2, 2) => Color::TRANSPARENT,
                (1, 2) | (3, 2) | (2, 1) | (2, 3) => Color::rgba(200, 40, 20, 64),
                _ => hidden,
            };
            assert_eq!(out.get(x, y), expected, "({x}, {y})");
        }
    }
}

#[test]
fn fragment_full_rotation_matches_zero_rotation() {
    let mut src = PixelStore::new(29, 21, Color::TRANSPARENT);
    src.set(18, 10, Color::rgba(200, 40, 20, 255)).unwrap();
    let render = |angle| render_layer(fragment(), &fragment_params(2, 8, angle), &src).unwrap();
    let zero = render(0.);
    let full = render(360.);
    assert_eq!(zero.get(10, 10), Color::rgba(200, 40, 20, 128));
    assert_eq!(zero.get(26, 10), Color::rgba(200, 40, 20, 128));
    for y in 0..src.height() {
        for x in 0..src.width() {
            assert_eq!(full.get(x, y), zero.get(x, y), "({x}, {y})");
        }
    }
}

#[test]
fn fragment_four_neighbors_exclude_the_center() {
    check_blur(
        fragment(),
        HistoryLabel::Fragment,
        fragment_params(4, 1, 0.),
        1,
        [
            [
                (8, 1, 197, 192),
                (12, 2, 193, 96),
                (86, 28, 156, 160),
                (119, 51, 137, 96),
                (138, 67, 128, 160),
            ],
            [
                (4, 1, 200, 96),
                (56, 13, 177, 192),
                (109, 37, 150, 32),
                (122, 51, 140, 255),
                (156, 79, 123, 128),
            ],
            [
                (39, 9, 192, 160),
                (83, 20, 170, 32),
                (96, 29, 160, 255),
                (141, 59, 137, 96),
                (151, 71, 128, 160),
            ],
            [
                (37, 10, 198, 144),
                (67, 16, 180, 207),
                (110, 33, 157, 128),
                (125, 43, 148, 160),
                (157, 70, 130, 64),
            ],
        ],
    );
}

#[test]
fn fragment_three_rotated_samples() {
    check_blur(
        fragment(),
        HistoryLabel::Fragment,
        fragment_params(3, 2, 30.),
        2,
        [
            [
                (4, 1, 198, 96),
                (51, 16, 177, 232),
                (55, 22, 172, 133),
                (114, 45, 146, 138),
                (149, 74, 125, 87),
            ],
            [
                (18, 5, 199, 181),
                (50, 18, 175, 169),
                (73, 24, 168, 197),
                (110, 44, 149, 95),
                (129, 62, 130, 44),
            ],
            [
                (45, 12, 187, 190),
                (57, 17, 178, 102),
                (109, 43, 153, 184),
                (144, 66, 132, 150),
                (128, 57, 137, 153),
            ],
            [
                (46, 12, 191, 123),
                (116, 41, 151, 89),
                (116, 41, 152, 162),
                (115, 44, 151, 153),
                (145, 65, 133, 81),
            ],
        ],
    );
}

#[test]
fn fragment_matches_direct_reference_across_tiles() {
    let src = histogram_tile_source();
    let out = render_layer(fragment(), &fragment_params(5, 12, 17.), &src).unwrap();
    for y in 0..300 {
        for x in 0..300 {
            let fallback = match src.get(x, y) {
                hidden @ Color { a: 0, .. } => hidden,
                _ => Color::TRANSPARENT,
            };
            let expected = direct_path(&src, fallback, 4, |i| {
                let theta = (17. + 72. * f64::from(i)).to_radians();
                (
                    f64::from(x) + 12. * theta.cos(),
                    f64::from(y) - 12. * theta.sin(),
                )
            });
            assert_eq!(out.get(x, y), expected, "({x}, {y})");
        }
    }
}

fn surface_blur() -> &'static dyn effects::Effect {
    *effects::effects()
        .iter()
        .find(|e| e.id() == EffectId("blur.surface"))
        .unwrap()
}

fn surface_params(radius: i32, threshold: i32) -> Params {
    validate(surface_blur().schema(), &[Int(radius), Int(threshold)]).unwrap()
}

#[test]
fn surface_blur_schema_and_identity() {
    let blur = surface_blur();
    assert_eq!(blur.category(), Category::Blur);
    assert_eq!(defaults(blur.schema()), surface_params(5, 15));
    assert_eq!(blur.halo(&surface_params(100, 255)), 100);
    for (radius, threshold) in [(-1, 15), (101, 15), (5, 0), (5, 256)] {
        assert!(validate(blur.schema(), &[Int(radius), Int(threshold)]).is_err());
    }
    let src = median_source();
    let out = render_layer(blur, &surface_params(0, 1), &src).unwrap();
    for y in 0..4 {
        for x in 0..5 {
            assert_eq!(out.get(x, y), src.get(x, y));
        }
    }
}

#[test]
fn surface_blur_preserves_alpha_and_hidden_rgb() {
    check_blur(
        surface_blur(),
        HistoryLabel::SurfaceBlur,
        surface_params(1, 15),
        1,
        [
            [
                (3, 2, 197, 255),
                (30, 7, 183, 128),
                (74, 20, 160, 0),
                (107, 40, 139, 255),
                (153, 79, 126, 64),
            ],
            [
                (8, 5, 194, 128),
                (48, 8, 180, 0),
                (86, 25, 158, 255),
                (122, 45, 139, 64),
                (156, 81, 127, 255),
            ],
            [
                (22, 6, 200, 0),
                (60, 15, 178, 255),
                (96, 27, 159, 64),
                (134, 47, 142, 255),
                (161, 81, 127, 128),
            ],
            [
                (39, 10, 193, 255),
                (65, 15, 179, 64),
                (111, 29, 159, 255),
                (141, 48, 143, 128),
                (181, 89, 120, 0),
            ],
        ],
    );
}

#[test]
fn surface_blur_wider_disk_at_canvas_edges() {
    check_blur(
        surface_blur(),
        HistoryLabel::SurfaceBlur,
        surface_params(2, 60),
        2,
        [
            [
                (32, 9, 184, 255),
                (54, 17, 173, 128),
                (74, 20, 160, 0),
                (119, 49, 141, 255),
                (132, 59, 135, 64),
            ],
            [
                (37, 10, 186, 128),
                (48, 8, 180, 0),
                (95, 32, 157, 255),
                (115, 43, 147, 64),
                (134, 58, 137, 255),
            ],
            [
                (22, 6, 200, 0),
                (67, 20, 173, 255),
                (98, 33, 158, 64),
                (120, 45, 146, 255),
                (132, 55, 140, 128),
            ],
            [
                (54, 15, 183, 255),
                (79, 23, 170, 64),
                (99, 30, 161, 255),
                (122, 44, 148, 128),
                (181, 89, 120, 0),
            ],
        ],
    );
}

fn direct_surface_blur(src: &PixelStore, x: u32, y: u32, radius: u32, threshold: f64) -> Color {
    let center = src.get(x, y);
    if center.a == 0 {
        return center;
    }
    let cutoff = ((2 * radius + 1).pow(2) + 2) / 4;
    let channel = |get: fn(Color) -> u8| {
        let mut total = 0.;
        let mut sum = 0.;
        for sy in y.saturating_sub(radius)..=(y + radius).min(src.height() - 1) {
            for sx in x.saturating_sub(radius)..=(x + radius).min(src.width() - 1) {
                if sx.abs_diff(x).pow(2) + sy.abs_diff(y).pow(2) > cutoff {
                    continue;
                }
                let sample = src.get(sx, sy);
                let difference = (f64::from(get(sample)) - f64::from(get(center))).abs();
                let weight = f64::from(sample.a) * (1. - difference / (2.5 * threshold)).max(0.);
                total += weight;
                sum += weight * f64::from(get(sample));
            }
        }
        (sum / total).round() as u8
    };
    Color::rgba(
        channel(|p| p.r),
        channel(|p| p.g),
        channel(|p| p.b),
        center.a,
    )
}

#[test]
fn surface_blur_matches_direct_disk_across_tiles() {
    let src = histogram_tile_source();
    let out = render_layer(surface_blur(), &surface_params(6, 40), &src).unwrap();
    for y in 0..300 {
        for x in 0..300 {
            assert_eq!(
                out.get(x, y),
                direct_surface_blur(&src, x, y, 6, 40.),
                "({x}, {y})"
            );
        }
    }
}

fn sketch_blur() -> &'static dyn effects::Effect {
    effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("blur.sketch"))
        .unwrap()
}

fn sketch_params(radius: i32, percentile: i32, smoothness: i32) -> Params {
    validate(
        sketch_blur().schema(),
        &[Int(radius), Int(percentile), Int(smoothness)],
    )
    .unwrap()
}

#[test]
fn sketch_blur_schema_and_identity() {
    let blur = sketch_blur();
    assert_eq!(blur.category(), Category::Blur);
    assert_eq!(defaults(blur.schema()), sketch_params(10, 50, 5));
    assert_eq!(blur.halo(&sketch_params(100, 100, 10)), 100);
    for [r, p, s] in [
        [0, 50, 0],
        [2, 50, 11],
        [2, 101, 1],
        [2, -1, 1],
        [-1, 50, 1],
        [101, 50, 1],
    ] {
        assert!(validate(blur.schema(), &[Int(r), Int(p), Int(s)]).is_err());
    }
    for (src, radius) in [
        (median_source(), 0),
        (PixelStore::new(5, 4, Color::rgba(22, 44, 55, 0)), 3),
    ] {
        let out = render_layer(blur, &sketch_params(radius, 0, 10), &src).unwrap();
        for y in 0..4 {
            for x in 0..5 {
                assert_eq!(out.get(x, y), src.get(x, y));
            }
        }
    }
}

#[test]
fn sketch_blur_weights_the_median_by_alpha() {
    let black = Color::rgba(0, 0, 0, 255);
    let mut src = PixelStore::new(3, 3, Color::rgba(255, 255, 255, 1));
    src.set(1, 1, black).unwrap();
    let out = render_layer(sketch_blur(), &sketch_params(1, 50, 10), &src).unwrap();
    assert_eq!(out.get(1, 1), black);
}

#[test]
fn sketch_blur_median_with_eight_candidates() {
    check_blur(
        sketch_blur(),
        HistoryLabel::SketchBlur,
        sketch_params(2, 50, 1),
        2,
        [
            [
                (0, 0, 200, 255),
                (37, 5, 180, 128),
                (74, 20, 160, 0),
                (111, 45, 140, 255),
                (111, 45, 140, 64),
            ],
            [
                (37, 5, 180, 128),
                (48, 8, 180, 0),
                (85, 23, 160, 255),
                (85, 23, 160, 64),
                (85, 23, 160, 255),
            ],
            [
                (22, 6, 200, 0),
                (59, 11, 180, 255),
                (107, 29, 160, 64),
                (133, 51, 140, 255),
                (159, 83, 120, 128),
            ],
            [
                (33, 9, 200, 255),
                (70, 14, 180, 64),
                (107, 29, 160, 255),
                (133, 51, 140, 128),
                (181, 89, 120, 0),
            ],
        ],
    );
}

#[test]
fn sketch_blur_lower_percentile_with_sixteen_candidates() {
    check_blur(
        sketch_blur(),
        HistoryLabel::SketchBlur,
        sketch_params(3, 20, 2),
        3,
        [
            [
                (0, 0, 200, 255),
                (11, 3, 200, 128),
                (74, 20, 160, 0),
                (0, 0, 200, 255),
                (85, 23, 160, 64),
            ],
            [
                (11, 3, 200, 128),
                (48, 8, 180, 0),
                (85, 23, 160, 255),
                (0, 0, 200, 64),
                (133, 51, 140, 255),
            ],
            [
                (22, 6, 200, 0),
                (11, 3, 200, 255),
                (96, 26, 160, 64),
                (107, 29, 160, 255),
                (107, 29, 160, 128),
            ],
            [
                (37, 5, 180, 255),
                (11, 3, 200, 64),
                (107, 29, 160, 255),
                (33, 9, 200, 128),
                (181, 89, 120, 0),
            ],
        ],
    );
}

fn direct_sketch_blur(src: &PixelStore, x: u32, y: u32) -> Color {
    use std::num::Wrapping;
    let center = src.get(x, y);
    if center.a == 0 {
        return center;
    }
    let mut samples = vec![center];
    let step = Wrapping(0x9e3779b97f4a7c15_u64);
    let seed = Wrapping(u64::from(y) * (1 << 32) + u64::from(x)) * step;
    for i in 0..40 {
        let mut z = (seed ^ Wrapping(i)) + step;
        z = (z ^ (z >> 30)) * Wrapping(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)) * Wrapping(0x94d049bb133111eb);
        z ^= z >> 31;
        let dx = (z.0 % 17) as i32 - 8;
        let dy = ((z.0 >> 32) % 17) as i32 - 8;
        if f64::from(dx).hypot(f64::from(dy)) > 8.5 {
            continue;
        }
        let sx = x.wrapping_add_signed(dx);
        let sy = y.wrapping_add_signed(dy);
        if sx < src.width() && sy < src.height() {
            samples.push(src.get(sx, sy));
        }
    }
    let mut ranked: Vec<_> = samples
        .into_iter()
        .enumerate()
        .filter(|(_, c)| c.a != 0)
        .collect();
    ranked.sort_unstable_by_key(|&(i, c)| {
        (
            299 * u32::from(c.r) + 587 * u32::from(c.g) + 114 * u32::from(c.b),
            i,
        )
    });
    let weight: usize = ranked.iter().map(|(_, c)| usize::from(c.a)).sum();
    let c = ranked
        .into_iter()
        .flat_map(|(_, c)| std::iter::repeat_n(c, usize::from(c.a)))
        .nth(weight / 2)
        .unwrap();
    Color::rgba(c.r, c.g, c.b, center.a)
}

#[test]
fn sketch_blur_matches_reference_and_individual_tiles_in_reverse_order() {
    let src = histogram_tile_source();
    let params = sketch_params(8, 50, 5);
    let blur = sketch_blur();
    let whole = render_layer(blur, &params, &src).unwrap();
    let size = hoshi_core::TILE_SIZE;
    for ty in (0..300_u32.div_ceil(size)).rev() {
        for tx in (0..300_u32.div_ceil(size)).rev() {
            let tile = effects::render_tiles(blur, &params, &src, Some(&[(tx, ty)])).unwrap();
            for y in ty * size..((ty + 1) * size).min(300) {
                for x in tx * size..((tx + 1) * size).min(300) {
                    let expected = direct_sketch_blur(&src, x, y);
                    assert_eq!(whole.get(x, y), expected, "whole ({x}, {y})");
                    assert_eq!(tile.get(x, y), expected, "tile ({x}, {y})");
                }
            }
        }
    }
}

fn highlights_shadows(
    shadows: i32,
    highlights: i32,
    radius: i32,
) -> (&'static dyn effects::Effect, Params) {
    let effect = effects::effects()
        .iter()
        .copied()
        .find(|e| e.id() == EffectId("adjust.highlights-shadows"))
        .unwrap();
    let params = validate(
        effect.schema(),
        &[Int(shadows), Int(highlights), Int(radius)],
    )
    .unwrap();
    (effect, params)
}

#[test]
fn highlights_shadows_identity_schedules_only_allocated_tiles() {
    use hoshi_core::{MAX_DIMENSION, TILE_SIZE, effect_tile_positions};

    let (effect, params) = highlights_shadows(0, 0, 30);
    let mut src = PixelStore::new(MAX_DIMENSION, MAX_DIMENSION, Color::TRANSPARENT);
    let positions = effect_tile_positions(effect, &params, &src).unwrap();
    assert!(positions.is_empty());

    src.set(TILE_SIZE, 0, Color::rgba(0, 0, 0, 255)).unwrap();
    let positions = effect_tile_positions(effect, &params, &src).unwrap();
    assert_eq!(positions, [(1, 0)]);
}

#[test]
fn highlights_shadows_identity_and_alpha() {
    let hidden = Color::rgba(10, 20, 30, 0);
    let mut src = PixelStore::new(3, 1, Color::rgba(40, 40, 40, 255));
    src.set(1, 0, Color::rgba(200, 100, 50, 77)).unwrap();
    src.set(2, 0, hidden).unwrap();
    for radius in [1, 30, 100] {
        let (effect, params) = highlights_shadows(0, 0, radius);
        assert_eq!(effect.category(), Category::Adjustment);
        assert_eq!(effect.history_label(), HistoryLabel::HighlightsShadows);
        let out = render_layer(effect, &params, &src).unwrap();
        for x in 0..3 {
            assert_eq!(out.get(x, 0), src.get(x, 0));
        }
    }
    let (effect, params) = highlights_shadows(90, 60, 100);
    let out = render_layer(effect, &params, &src).unwrap();
    assert_eq!(out.get(1, 0).a, 77);
    assert_eq!(out.get(2, 0), hidden);
}

#[test]
fn highlights_shadows_uniform_grays_and_transparent_neighbor() {
    // With M = Y, independent sRGB calculations give 79.930 and 160.063.
    for (gray, shadows, highlights, expected) in [(40, 100, 0, 80), (220, 0, 100, 160)] {
        let (effect, params) = highlights_shadows(shadows, highlights, 30);
        let mut src = PixelStore::new(4, 3, Color::rgba(gray, gray, gray, 255));
        let out = render_layer(effect, &params, &src).unwrap();
        for y in 0..3 {
            for x in 0..4 {
                assert_eq!(
                    out.get(x, y),
                    Color::rgba(expected, expected, expected, 255)
                );
            }
        }
        src.set(3, 0, Color::rgba(255, 255, 255, 0)).unwrap();
        let with_neighbor = render_layer(effect, &params, &src).unwrap();
        assert_eq!(with_neighbor.get(2, 0), out.get(2, 0));
    }
}

#[test]
fn highlights_shadows_target_opposite_halves() {
    let mut src = PixelStore::new(20, 1, Color::rgba(40, 40, 40, 255));
    for x in 10..20 {
        src.set(x, 0, Color::rgba(220, 220, 220, 255)).unwrap();
    }
    for (shadows, highlights) in [(100, 0), (0, 100)] {
        let (effect, params) = highlights_shadows(shadows, highlights, 3);
        let out = render_layer(effect, &params, &src).unwrap();
        let change = |x| i32::from(out.get(x, 0).r) - i32::from(src.get(x, 0).r);
        let dark: i32 = (0..10).map(change).sum();
        let light: i32 = (10..20).map(change).sum();
        if shadows == 100 {
            assert!(dark > 2 * light && light > 0);
        } else {
            assert!(light < dark && dark <= 0);
        }
    }
}

#[test]
fn highlights_shadows_use_the_full_neighborhood_across_tiles() {
    let n = hoshi_core::TILE_SIZE;
    let mut src = PixelStore::new(n + 1, n + 1, Color::rgba(40, 50, 100, 255));
    for i in 0..n {
        src.set(n, i, Color::rgba(220, 100, 80, 77)).unwrap();
        src.set(i, n, Color::rgba(200, 150, 240, 188)).unwrap();
    }
    src.set(n, n, Color::rgba(10, 20, 30, 0)).unwrap();
    let (effect, params) = highlights_shadows(80, 60, 3);
    assert_eq!(effect.halo(&params), 3);
    let whole = render_layer(effect, &params, &src).unwrap();
    // Direct 7x7 Gaussian sums at the seam, extending the last row and column.
    assert_eq!(whole.get(n - 1, n - 1), Color::rgba(62, 76, 146, 255));
    assert_eq!(whole.get(n, n - 1), Color::rgba(255, 141, 114, 77));
    assert_eq!(whole.get(n - 1, n), Color::rgba(253, 191, 255, 188));
    for (tx, ty) in [(1, 1), (0, 1), (1, 0), (0, 0)] {
        let tile = effects::render_tiles(effect, &params, &src, Some(&[(tx, ty)])).unwrap();
        for y in ty * n..((ty + 1) * n).min(n + 1) {
            for x in tx * n..((tx + 1) * n).min(n + 1) {
                assert_eq!(tile.get(x, y), whole.get(x, y));
            }
        }
    }
}
