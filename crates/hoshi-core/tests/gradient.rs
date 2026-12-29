use hoshi_core::{
    Color, Gradient, GradientKind, GradientMode, GradientRepeat, geometry::Point, gradient::bayer,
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
fn bayer_tile_is_a_permutation() {
    assert_eq!(
        [bayer(0, 0), bayer(1, 0), bayer(0, 1), bayer(1, 1)],
        [0, 2048, 3072, 1024]
    );
    let mut indices: Vec<_> = (0..64)
        .flat_map(|y| (0..64).map(move |x| bayer(x, y)))
        .collect();
    indices.sort_unstable();
    assert!(indices.into_iter().eq(0..4096));
}

#[test]
fn slow_ramp_preserves_window_means_and_breaks_up_bands() {
    let g = Gradient {
        start: Point::new(0.0, 0.0),
        end: Point::new(4096.0, 0.0),
        colors: [BLACK, Color::rgba(8, 8, 8, 255)],
        ..LINEAR
    };
    // Follow a shallow diagonal to sample both axes of the Bayer tile.
    // The linear projection still advances by exactly one pixel per sample.
    let ramp: Vec<_> = (0..4096)
        .map(|x| g.render_pixel(x, x / 8, Color::TRANSPARENT, 1.0))
        .collect();
    assert!(ramp.chunk_by(|a, b| a == b).all(|run| run.len() <= 128));
    let mut previous = [0.0; 3];
    for (x, window) in (0..).zip(ramp.windows(64)) {
        let exact = (f64::from(x) + 32.0) / 512.0;
        let mut means = [0.0; 3];
        for pixel in window {
            for (mean, channel) in means.iter_mut().zip([pixel.r, pixel.g, pixel.b]) {
                *mean += f64::from(channel) / 64.0;
            }
        }
        for (mean, last) in means.into_iter().zip(previous) {
            assert!((mean - exact).abs() <= 0.05);
            assert!(mean >= last);
        }
        previous = means;
    }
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
fn each_channel_uses_its_shifted_bayer_threshold() {
    let g = Gradient {
        colors: [WHITE; 2],
        ..LINEAR
    };
    // At (12, 8) the four indices are 144, 1899, 354 and 1641.
    // Only green and alpha round 63.75 up to 64.
    for (x, y) in [(12, 8), (76, 72)] {
        assert_eq!(
            g.render_pixel(x, y, BLACK, 0.25),
            Color::rgba(63, 64, 63, 255)
        );
        assert_eq!(g.render_pixel(x, y, Color::TRANSPARENT, 0.25).a, 64);
    }
}
