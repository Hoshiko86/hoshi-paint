use hoshi_core::{BlendMode, Color, Document, PixelStore, TILE_SIZE, blend_pixel};
use std::io::Cursor;

const SIZE: usize = 512;
const OPAQUE_QUADRANT: usize = 256;

fn rgba_pixels(bytes: &[u8]) -> Vec<Color> {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut buffer).unwrap();
    assert_eq!((frame.width, frame.height), (SIZE as u32, SIZE as u32));
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    assert_eq!(frame.bit_depth, png::BitDepth::Eight);
    buffer[..frame.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| Color::rgba(r, g, b, a))
        .collect()
}

#[test]
fn all_modes_match_paint_net_52() {
    use BlendMode::{
        Additive, ColorBurn, ColorDodge, Darken, Difference, Glow, Lighten, Multiply, Negation,
        Normal, Overlay, Reflect, Screen, Xor,
    };

    let backdrop = rgba_pixels(include_bytes!("fixtures/blend/bottom.png"));
    let source = rgba_pixels(include_bytes!("fixtures/blend/top.png"));
    macro_rules! reference {
        ($mode:ident, $file:literal, $opacity:literal) => {
            (
                $mode,
                $opacity,
                include_bytes!(concat!("fixtures/blend/paintnet/pdn-", $file, ".png")).as_slice(),
            )
        };
    }
    let references = [
        reference!(Normal, "normal", 255),
        reference!(Multiply, "multiply", 255),
        reference!(Additive, "additive", 255),
        reference!(ColorBurn, "color-burn", 255),
        reference!(ColorDodge, "color-dodge", 255),
        reference!(Reflect, "reflect", 255),
        reference!(Glow, "glow", 255),
        reference!(Overlay, "overlay", 255),
        reference!(Difference, "difference", 255),
        reference!(Negation, "negation", 255),
        reference!(Lighten, "lighten", 255),
        reference!(Darken, "darken", 255),
        reference!(Screen, "screen", 255),
        reference!(Xor, "xor", 255),
        reference!(Normal, "normal-o128", 128),
        reference!(Multiply, "multiply-o128", 128),
        reference!(Screen, "screen-o128", 128),
        reference!(Overlay, "overlay-o128", 128),
    ];
    for (mode, opacity, png) in references {
        let expected = rgba_pixels(png);
        for (index, ((&backdrop, &source), expected)) in
            backdrop.iter().zip(&source).zip(expected).enumerate()
        {
            let (x, y) = (index % SIZE, index / SIZE);
            let actual = blend_pixel(mode, backdrop, source, opacity);
            if opacity == 255 && x < OPAQUE_QUADRANT && y < OPAQUE_QUADRANT {
                assert_eq!(actual, expected, "{mode:?} at ({x}, {y})");
            } else {
                assert!(
                    actual.a.abs_diff(expected.a) <= 1
                        && (expected.a == 0
                            || (actual.r.abs_diff(expected.r) <= 1
                                && actual.g.abs_diff(expected.g) <= 1
                                && actual.b.abs_diff(expected.b) <= 1)),
                    "{mode:?} at ({x}, {y}), opacity {opacity}: expected {expected:?}, got {actual:?}"
                );
            }
        }
    }
}

#[test]
fn three_normal_layers_match_paint_net_52() {
    let size = u32::try_from(SIZE).unwrap();
    let layer = |png| PixelStore::from_vec(size, size, rgba_pixels(png)).unwrap();
    let bottom = layer(include_bytes!("fixtures/blend/bottom.png"));
    let mut doc = Document::from_pixels(size, size, 96., bottom).unwrap();
    doc.import_layer(
        &layer(include_bytes!("fixtures/blend/middle.png")),
        "middle",
    )
    .unwrap();
    doc.import_layer(&layer(include_bytes!("fixtures/blend/top.png")), "top")
        .unwrap();

    for (opacity, png) in [
        (
            255,
            include_bytes!("fixtures/blend/paintnet/pdn3-normal-normal.png").as_slice(),
        ),
        (
            128,
            include_bytes!("fixtures/blend/paintnet/pdn3-normal-normal-o128.png").as_slice(),
        ),
    ] {
        doc.set_layer_properties(1, true, opacity).unwrap();
        doc.set_layer_properties(2, true, opacity).unwrap();
        let reference = rgba_pixels(png);
        let sampler = doc.sampler(false);
        for ty in 0..size.div_ceil(TILE_SIZE) {
            for tx in 0..size.div_ceil(TILE_SIZE) {
                let width = TILE_SIZE.min(size - tx * TILE_SIZE);
                let height = TILE_SIZE.min(size - ty * TILE_SIZE);
                let mut tile = vec![Color::TRANSPARENT; usize::try_from(width * height).unwrap()];
                doc.composite_tile(tx, ty, &mut tile).unwrap();
                for (i, actual) in (0..).zip(tile) {
                    let x = tx * TILE_SIZE + i % width;
                    let y = ty * TILE_SIZE + i / width;
                    let expected = reference[usize::try_from(y * size + x).unwrap()];
                    assert_eq!(actual, sampler.pixel(x, y), "({x}, {y}), opacity {opacity}");
                    if opacity == 255 {
                        // Paint.NET preserves hidden RGB at zero alpha. Our output is canonical.
                        let expected = if expected.a == 0 {
                            Color::TRANSPARENT
                        } else {
                            expected
                        };
                        assert_eq!(actual, expected, "({x}, {y})");
                    } else {
                        assert!(
                            actual.a.abs_diff(expected.a) <= 1
                                && (expected.a == 0
                                    || (actual.r.abs_diff(expected.r) <= 1
                                        && actual.g.abs_diff(expected.g) <= 1
                                        && actual.b.abs_diff(expected.b) <= 1)),
                            "({x}, {y}), opacity {opacity}: expected {expected:?}, got {actual:?}"
                        );
                    }
                }
            }
        }
    }
}
