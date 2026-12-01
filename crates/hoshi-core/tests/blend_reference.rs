use hoshi_core::{BlendMode, Color, blend_pixel};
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
