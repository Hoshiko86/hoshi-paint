use hoshi_core::{
    Color, Gradient, GradientKind, GradientMode, GradientRepeat, geometry::Point,
    gradient::threshold,
};

const BLACK: Color = Color::rgba(0, 0, 0, 255);
const WHITE: Color = Color::rgba(255, 255, 255, 255);
const LINEAR: Gradient = Gradient {
    start: Point::new(8.5, 8.5),
    end: Point::new(16.5, 8.5),
    kind: GradientKind::Linear,
    repeat: GradientRepeat::None,
    mode: GradientMode::Color,
    colors: [BLACK, WHITE],
};

#[test]
fn distances_are_measured_in_the_drag_frame() {
    use GradientKind::*;
    for (kind, expected) in [
        (Linear, [0.0, 0.375, 0.0]),
        (LinearReflected, [0.375, 0.375, 0.0]),
        (Diamond, [0.875, 0.875, 0.5]),
        (Radial, [0.625, 0.625, 0.5]),
    ] {
        let g = Gradient { kind, ..LINEAR };
        for ((x, y), t) in [(5, 12), (11, 4), (8, 12)].into_iter().zip(expected) {
            assert_eq!(g.position(x, y), Some(t));
        }
    }
    let diagonal = Gradient {
        kind: Diamond,
        end: Point::new(12.5, 12.5),
        ..LINEAR
    };
    assert_eq!(diagonal.position(10, 8), Some(0.5));
    assert_eq!(diagonal.position(10, 10), Some(0.5));
}

#[test]
fn repeat_extends_signed_progress() {
    for (repeat, expected) in [
        (GradientRepeat::None, [0.0, 0.5, 1.0, 1.0]),
        (GradientRepeat::Wrapped, [0.75, 0.5, 0.25, 0.5]),
        (GradientRepeat::Reflected, [0.25, 0.5, 0.75, 0.5]),
    ] {
        let g = Gradient { repeat, ..LINEAR };
        for (x, t) in [6, 12, 18, 28].into_iter().zip(expected) {
            assert_eq!(g.position(x, 8), Some(t));
        }
    }
}

#[test]
fn angular_gradients_ignore_repeat() {
    use GradientKind::*;
    for repeat in [
        GradientRepeat::None,
        GradientRepeat::Wrapped,
        GradientRepeat::Reflected,
    ] {
        for (kind, expected) in [
            (Conical, [0.0, 0.5, 0.5, 1.0, 0.0]),
            (SpiralClockwise, [0.5, 0.25, 0.75, 0.0, 0.0]),
            (SpiralAnticlockwise, [0.5, 0.75, 0.25, 0.0, 0.0]),
        ] {
            let g = Gradient {
                kind,
                repeat,
                ..LINEAR
            };
            for ((x, y), t) in [(12, 8), (8, 12), (8, 4), (4, 8), (8, 8)]
                .into_iter()
                .zip(expected)
            {
                assert_eq!(g.position(x, y), Some(t));
            }
        }
    }
}

#[test]
fn no_drag_zero_coverage_and_zero_alpha_preserve_hidden_rgb() {
    let under = Color::rgba(10, 25, 30, 0);
    let click = Gradient {
        end: LINEAR.start,
        ..LINEAR
    };
    assert_eq!(click.position(10, 8), None);
    assert_eq!(click.render_pixel(10, 8, under, 1.0), under);
    assert_eq!(LINEAR.render_pixel(10, 8, under, 0.0), under);
    let clear = Gradient {
        colors: [Color::TRANSPARENT; 2],
        ..LINEAR
    };
    assert_eq!(clear.render_pixel(10, 8, under, 1.0), under);
}

#[test]
fn whole_channels_are_exact_for_every_dither_offset() {
    // For an interior integer n, truncating n + d gives n exactly iff 0 <= d < 1.
    let color = Color::rgba(32, 64, 128, 127);
    let g = Gradient {
        colors: [color; 2],
        ..LINEAR
    };
    for y in 0..64 {
        for x in 0..4096 {
            assert_eq!(g.render_pixel(x, y, Color::TRANSPARENT, 1.0), color);
        }
    }
}

fn check_windows(errors: &[[f64; 3]], tolerance: f64) {
    for (start, window) in errors.windows(64).enumerate() {
        for k in 0..3 {
            let bias = window.iter().map(|error| error[k]).sum::<f64>() / 64.0;
            assert!(
                bias.abs() <= tolerance,
                "window {start}, channel {k}, bias {bias}"
            );
        }
    }
}

fn check_ramp(end: Point, coordinates: impl Fn(u32, u32) -> (u32, u32)) {
    let g = Gradient {
        start: Point::new(0.0, 0.0),
        end,
        colors: [BLACK, Color::rgba(8, 8, 8, 255)],
        ..LINEAR
    };
    let sample = |i, j| {
        let (x, y) = coordinates(i, j);
        g.render_pixel(x, y, Color::TRANSPARENT, 1.0)
    };
    let error = |i: u32, pixel: Color| {
        let exact = (f64::from(i) + 0.5) / 512.0;
        [pixel.r, pixel.g, pixel.b].map(|c| f64::from(c) - exact)
    };

    // Work in ramp coordinates so the long axis is always i.
    let mut column_bias = vec![[0.0_f64; 3]; 4096];
    for j in 0..64 {
        let row: Vec<_> = (0..4096).map(|i| sample(i, j)).collect();
        assert!(row.chunk_by(|a, b| a == b).all(|run| run.len() <= 160));
        // Disjoint 64-px window means never step down along the ramp.
        let sums: Vec<u32> = row
            .chunks(64)
            .map(|chunk| chunk.iter().map(|pixel| u32::from(pixel.r)).sum())
            .collect();
        assert!(sums.windows(2).all(|pair| pair[0] <= pair[1]));
        let errors: Vec<_> = (0..).zip(row).map(|(i, pixel)| error(i, pixel)).collect();
        check_windows(&errors, 0.25);
        for (column, e) in column_bias.iter_mut().zip(errors) {
            for (mean, value) in column.iter_mut().zip(e) {
                *mean += value / 64.0;
            }
        }
    }
    for column in &column_bias {
        assert!(column.iter().all(|bias| bias.abs() <= 0.25));
    }
    // Each window of 64 column means covers one 64×64 square.
    check_windows(&column_bias, 0.01);
    for divisor in [1, 8] {
        let path: Vec<_> = (0..4096)
            .map(|i| error(i, sample(i, i / divisor)))
            .collect();
        check_windows(&path, 0.25);
    }
}

#[test]
fn slow_ramp_preserves_window_means_and_breaks_up_bands() {
    check_ramp(Point::new(4096.0, 0.0), |i, j| (i, j));
    check_ramp(Point::new(0.0, 4096.0), |i, j| (j, i));
}

#[test]
fn solid_and_endpoint_colors_are_exact() {
    let a = Color::rgba(1, 93, 254, 17);
    let b = Color::rgba(121, 0, 229, 197);
    let g = Gradient {
        colors: [a, b],
        ..LINEAR
    };
    let solid = Gradient {
        colors: [a, a],
        ..LINEAR
    };
    for y in 0..64 {
        assert_eq!(g.render_pixel(8, y, Color::TRANSPARENT, 1.0), a);
        assert_eq!(g.render_pixel(16, y, Color::TRANSPARENT, 1.0), b);
        for x in 0..64 {
            assert_eq!(solid.render_pixel(x, y, Color::TRANSPARENT, 1.0), a);
        }
    }
}

#[test]
fn document_coordinates_determine_bytes_in_any_order() {
    let g = Gradient {
        kind: GradientKind::SpiralClockwise,
        colors: [Color::rgba(153, 27, 66, 198), Color::rgba(9, 40, 255, 20)],
        ..LINEAR
    };
    let sample = |i| g.render_pixel(i % 256, i / 256, Color::TRANSPARENT, 1.0);
    let area = 0_u32..256 * 256;
    let mut reverse: Vec<_> = area.clone().rev().map(sample).collect();
    reverse.reverse();
    assert!(area.map(sample).eq(reverse));
}

#[test]
fn fading_to_transparent_has_no_dark_fringe() {
    let g = Gradient {
        end: Point::new(4104.5, 8.5),
        colors: [Color::rgba(255, 0, 0, 255), Color::TRANSPARENT],
        ..LINEAR
    };
    for x in 8..=4104 {
        let pixel = g.render_pixel(x, 8, Color::TRANSPARENT, 1.0);
        if pixel.a > 0 {
            assert!(pixel.r >= 254);
        }
    }
    assert!(
        g.render_pixel(2056, 8, Color::TRANSPARENT, 1.0)
            .a
            .abs_diff(128)
            <= 1
    );
}

#[test]
fn transparency_inverts_secondary_alpha_and_preserves_rgb() {
    let g = Gradient {
        mode: GradientMode::Transparency,
        ..LINEAR
    };
    let under = Color::rgba(12, 45, 89, 255);
    assert_eq!(g.render_pixel(8, 8, under, 1.0), under);
    assert_eq!(g.render_pixel(16, 8, under, 1.0), Color { a: 0, ..under });
    let partial = g.render_pixel(16, 8, under, 0.5);
    assert!(partial.a.abs_diff(128) <= 1);
    assert_eq!(
        partial,
        Color {
            a: partial.a,
            ..under
        }
    );
    let g = Gradient {
        colors: [Color { a: 51, ..BLACK }, Color { a: 85, ..WHITE }],
        ..g
    };
    assert_eq!(g.render_pixel(8, 8, under, 1.0).a, 51);
    assert_eq!(g.render_pixel(16, 8, under, 1.0).a, 170);
}

#[test]
fn fractional_coverage_scales_source_before_compositing() {
    let under = Color::rgba(10, 20, 30, 255);
    let full = LINEAR.render_pixel(12, 8, under, 1.0);
    let half = LINEAR.render_pixel(12, 8, under, 0.5);
    for (start, end, actual) in [
        (under.r, full.r, half.r),
        (under.g, full.g, half.g),
        (under.b, full.b, half.b),
    ] {
        assert!(actual.abs_diff(start.midpoint(end)) <= 1);
    }
    assert_eq!(half.a, 255);
    let g = Gradient {
        colors: [Color::rgba(255, 0, 0, 255), Color::TRANSPARENT],
        ..LINEAR
    };
    let pixel = g.render_pixel(12, 8, Color::rgba(0, 0, 255, 170), 0.5);
    // Red contributes 1/4 and blue contributes (1 - 1/4) * 2/3 = 1/2.
    assert_eq!((pixel.r, pixel.g, pixel.b), (85, 0, 170));
    assert!(pixel.a.abs_diff(191) <= 1);
}

#[test]
fn thresholds_are_a_blue_noise_permutation_offset_per_channel() {
    let mut seen = vec![false; 4096];
    for y in 0..64 {
        for x in 0..64 {
            let d = threshold(x, y, 0);
            assert!((0.0..1.0).contains(&d));
            let rank = (d * 4096.0 - 0.5).round();
            assert_eq!(rank, d * 4096.0 - 0.5, "ranks are whole numbers");
            let index = hoshi_core::convert::saturating_usize(rank);
            assert!(!seen[index], "rank {rank} repeats");
            seen[index] = true;
        }
    }
    assert_eq!(threshold(70, 130, 0), threshold(6, 2, 0), "the table wraps");
    for k in 0..4 {
        assert_eq!(threshold(5, 9, k), threshold(5 + 17 * k, 9 + 31 * k, 0));
    }
    let g = Gradient {
        colors: [WHITE; 2],
        ..LINEAR
    };
    for (x, y) in [(0, 0), (12, 8), (76, 72), (4095, 63)] {
        let expected = |k: u32| if threshold(x, y, k) >= 0.25 { 64 } else { 63 };
        // Quarter coverage yields 63.75 for RGB over black and alpha over clear.
        assert_eq!(
            g.render_pixel(x, y, BLACK, 0.25),
            Color::rgba(expected(0), expected(1), expected(2), 255)
        );
        assert_eq!(
            g.render_pixel(x, y, Color::TRANSPARENT, 0.25).a,
            expected(3)
        );
    }
}

#[test]
fn angled_ramp_has_no_bias_or_tint() {
    let g = Gradient {
        start: Point::new(0.5, 0.5),
        end: Point::new(255.5, 447.5),
        colors: [BLACK, WHITE],
        ..LINEAR
    };
    let (dx, dy) = (255.0, 447.0);
    let length2 = dx * dx + dy * dy;
    for by in 0..4 {
        for bx in 0..4 {
            let mut sums = [0.0_f64; 3];
            let mut exact = 0.0;
            for y in by * 64..by * 64 + 64 {
                for x in bx * 64..bx * 64 + 64 {
                    let (px, py) = (f64::from(x), f64::from(y));
                    let t = ((px * dx + py * dy) / length2).clamp(0.0, 1.0);
                    exact += 255.0 * t;
                    let pixel = g.render_pixel(x, y, Color::TRANSPARENT, 1.0);
                    for (sum, c) in sums.iter_mut().zip([pixel.r, pixel.g, pixel.b]) {
                        *sum += f64::from(c);
                    }
                }
            }
            let means = sums.map(|sum| sum / 4096.0);
            let exact = exact / 4096.0;
            for mean in means {
                assert!(
                    (mean - exact).abs() <= 0.03,
                    "block {bx},{by}: {means:?} vs {exact}"
                );
            }
            let spread = means.iter().copied().fold(f64::MIN, f64::max)
                - means.iter().copied().fold(f64::MAX, f64::min);
            assert!(spread <= 0.03, "block {bx},{by} tint: {means:?}");
        }
    }
}

#[test]
fn equal_translucent_colors_keep_their_mean_over_black() {
    let color = Color::rgba(1, 1, 1, 128);
    let g = Gradient {
        colors: [color; 2],
        ..LINEAR
    };
    let exact = 128.0 / 255.0;
    let mut sums = [0.0_f64; 3];
    for y in 0..64 {
        for x in 0..64 {
            let pixel = g.render_pixel(x, y, BLACK, 1.0);
            assert_eq!(pixel.a, 255);
            for (sum, c) in sums.iter_mut().zip([pixel.r, pixel.g, pixel.b]) {
                *sum += f64::from(c);
            }
        }
    }
    for sum in sums {
        assert!((sum / 4096.0 - exact).abs() <= 0.01, "{sums:?}");
    }
}
