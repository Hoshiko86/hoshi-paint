use hoshi_core::{
    Anchor, Color, Document, Error, ImageTransform, Resampling, Shape, ShapeKind, ShapeStyle,
};

fn pixel(d: &mut Document, x: i32, y: i32, color: Color) {
    d.begin_shape(Shape {
        kind: ShapeKind::Rectangle,
        x,
        y,
        width: 1,
        height: 1,
        corner_radius: 0.0,
        rotation_degrees: 0,
        flip_horizontal: false,
        flip_vertical: false,
        rendering: hoshi_core::RenderOptions {
            antialias: false,
            ..Default::default()
        },
        style: ShapeStyle::Fill(color),
    })
    .unwrap();
    d.commit_shape().unwrap();
}
fn fixture() -> Document {
    let mut d = Document::new(2, 3).unwrap();
    for i in 0..6 {
        pixel(&mut d, i % 2, i / 2, Color::rgba((i + 1) as u8, 0, 0, 255));
    }
    d
}
#[test]
fn whole_image_transforms_have_exact_pixel_mappings_and_restore_dimensions() {
    for (transform, dimensions, expected) in [
        (
            ImageTransform::FlipHorizontal,
            (2, 3),
            vec![2, 1, 4, 3, 6, 5],
        ),
        (ImageTransform::FlipVertical, (2, 3), vec![5, 6, 3, 4, 1, 2]),
        (
            ImageTransform::RotateClockwise,
            (3, 2),
            vec![5, 3, 1, 6, 4, 2],
        ),
        (
            ImageTransform::RotateCounterClockwise,
            (3, 2),
            vec![2, 4, 6, 1, 3, 5],
        ),
        (ImageTransform::Rotate180, (2, 3), vec![6, 5, 4, 3, 2, 1]),
    ] {
        let mut d = fixture();
        d.set_resolution(300.).unwrap();
        let original = d.composite(false);
        d.transform_image(transform).unwrap();
        assert_eq!((d.width(), d.height()), dimensions);
        assert_eq!(
            d.composite(false).iter().map(|c| c.r).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(d.resolution(), 300.);
        d.undo().unwrap();
        assert_eq!((d.width(), d.height()), (2, 3));
        assert_eq!(d.composite(false), original);
        d.redo().unwrap();
        assert_eq!((d.width(), d.height()), dimensions);
    }
}
#[test]
fn every_canvas_anchor_pads_and_crops_without_scaling_layers() {
    for row in 0..3 {
        for column in 0..3 {
            let mut d = Document::new(2, 2).unwrap();
            let red = Color::rgba(255, 0, 0, 255);
            pixel(&mut d, 0, 0, red);
            d.add_layer("Ink").unwrap();
            pixel(&mut d, 1, 1, Color::rgba(0, 0, 255, 128));
            d.set_layer_properties(1, false, 100).unwrap();
            let original = d
                .layers()
                .iter()
                .map(|l| l.pixels().to_vec())
                .collect::<Vec<_>>();
            let fill = Color::rgba(1, 2, 3, 100);
            let anchor = Anchor { column, row };
            d.resize_canvas(4, 4, anchor, fill).unwrap();
            assert_eq!(
                d.layers()[0].pixels()[row as usize * 4 + column as usize],
                red
            );
            assert_eq!(
                d.layers()[1].pixels()[((row + 1) * 4 + column + 1) as usize],
                Color::rgba(0, 0, 255, 128)
            );
            assert_eq!(d.layers()[1].pixels()[0], Color::TRANSPARENT);
            assert!(!d.layers()[1].visible());
            assert_eq!(d.layers()[1].opacity(), 100);
            d.resize_canvas(2, 2, anchor, Color::TRANSPARENT).unwrap();
            assert_eq!(
                d.layers()
                    .iter()
                    .map(|l| l.pixels().to_vec())
                    .collect::<Vec<_>>(),
                original
            );
            d.undo().unwrap();
            assert_eq!((d.width(), d.height()), (4, 4));
            d.undo().unwrap();
            assert_eq!((d.width(), d.height()), (2, 2));
        }
    }
}
#[test]
fn resizing_is_premultiplied_and_resolution_is_undoable_even_without_resampling() {
    for method in [
        Resampling::Nearest,
        Resampling::Bilinear,
        Resampling::Bicubic,
        Resampling::Lanczos,
    ] {
        let mut d = Document::new(2, 1).unwrap();
        pixel(&mut d, 0, 0, Color::rgba(255, 0, 0, 255));
        d.resize_image(5, 1, 300., method).unwrap();
        for color in d.layers()[0].pixels() {
            if color.a != 0 {
                assert_eq!((color.r, color.g, color.b), (255, 0, 0));
            }
        }
        assert_eq!(d.resolution(), 300.);
        d.undo().unwrap();
        assert_eq!((d.width(), d.height(), d.resolution()), (2, 1, 96.));
        d.redo().unwrap();
        assert_eq!((d.width(), d.height()), (5, 1));
        let pixels = d.composite(false);
        d.resize_image(5, 1, 144., method).unwrap();
        assert_eq!(d.composite(false), pixels);
        d.undo().unwrap();
        assert_eq!(d.resolution(), 300.);
    }
}
#[test]
fn staged_flatten_matches_save_layers_history_and_undo() {
    let layered = || {
        let mut doc = Document::new_with_background(2, 3, 96., Color::TRANSPARENT).unwrap();
        doc.add_layer("Ink").unwrap();
        pixel(&mut doc, 1, 1, Color::rgba(10, 20, 30, 128));
        doc
    };
    let matte = Some(Color::rgba(255, 255, 255, 255));
    let mut direct = layered();
    let mut staged = layered();
    let before = staged.snapshot();
    let pixels = staged.flattened_pixels(matte).unwrap();
    direct.flatten_for_save(matte).unwrap();
    staged.flatten_for_save_with(pixels).unwrap();
    assert_eq!(staged.layers().len(), 1);
    assert_eq!(staged.snapshot(), direct.snapshot());
    assert_eq!(staged.history_steps(), direct.history_steps());
    assert_eq!(
        staged.history_steps().last().unwrap().label,
        hoshi_core::HistoryLabel::FlattenForSave
    );
    assert!(direct.undo().unwrap());
    assert!(staged.undo().unwrap());
    assert_eq!(staged.snapshot(), before);
    assert_eq!(staged.snapshot(), direct.snapshot());
}

#[test]
fn staged_flatten_rejects_wrong_dimensions_without_changing_document() {
    let mut doc = fixture();
    doc.add_layer("Ink").unwrap();
    let before = doc.snapshot();
    let history = doc.history_steps();
    for (width, height) in [(1, 3), (2, 4)] {
        let pixels = hoshi_core::PixelStore::new(width, height, Color::TRANSPARENT);
        assert!(matches!(
            doc.flatten_for_save_with(pixels),
            Err(Error::InvalidDimensions)
        ));
        assert_eq!(doc.snapshot(), before);
        assert_eq!(doc.history_steps(), history);
    }
}

#[test]
fn flatten_preserves_composite_and_undo_restores_hidden_layers_and_properties() {
    let mut d = fixture();
    d.add_layer("Visible ink").unwrap();
    pixel(&mut d, 1, 1, Color::rgba(20, 220, 70, 128));
    d.set_layer_properties(1, true, 90).unwrap();
    d.add_layer("Hidden ink").unwrap();
    pixel(&mut d, 0, 0, Color::rgba(255, 255, 255, 255));
    d.set_layer_properties(2, false, 255).unwrap();
    let expected = d.composite(false);
    d.flatten().unwrap();
    assert_eq!(d.layers().len(), 1);
    assert_eq!(d.composite(false), expected);
    d.undo().unwrap();
    assert_eq!(d.layers().len(), 3);
    assert_eq!(d.selected_layer(), 2);
    assert_eq!(d.layers()[1].opacity(), 90);
    assert!(!d.layers()[2].visible());
    d.redo().unwrap();
    assert_eq!(d.composite(false), expected);
    let length = d.undo_len();
    d.flatten().unwrap();
    assert_eq!(d.undo_len(), length);
}
#[test]
fn invalid_dimensions_and_resolution_leave_pixels_and_history_unchanged() {
    let mut d = fixture();
    let pixels = d.composite(false);
    let history = d.undo_len();
    assert_eq!(
        d.resize_canvas(0, 3, Anchor { row: 1, column: 1 }, Color::TRANSPARENT),
        Err(Error::InvalidDimensions)
    );
    assert!(
        d.resize_image(
            hoshi_core::MAX_DIMENSION + 1,
            65536,
            96.,
            Resampling::Bilinear
        )
        .is_err()
    );
    assert!(d.resize_image(3, 3, f64::NAN, Resampling::Nearest).is_err());
    assert!(d.set_resolution(0.).is_err());
    assert_eq!(d.composite(false), pixels);
    assert_eq!(d.undo_len(), history);
    assert_eq!((d.width(), d.height(), d.resolution()), (2, 3, 96.));
}
#[test]
fn applications_name_new_layers_and_flatten_keeps_the_bottom_name() {
    let d = Document::new(4, 4).unwrap().with_layer_name("Fondo");
    assert_eq!(d.layers()[0].name(), "Fondo");
    assert_eq!(d.undo_len(), 0);
    let mut d = d;
    d.add_layer("Ink").unwrap();
    pixel(&mut d, 1, 1, Color::rgba(20, 220, 70, 255));
    d.flatten().unwrap();
    assert_eq!(d.layers().len(), 1);
    assert_eq!(d.layers()[0].name(), "Fondo");
    // Naming after history would bypass undo, so it is ignored.
    let d = d.with_layer_name("Other");
    assert_eq!(d.layers()[0].name(), "Fondo");
    let mut d = Document::new(4, 4).unwrap().with_layer_name("Paper");
    d.add_layer("Ink").unwrap();
    d.flatten_for_save(Some(Color::rgba(255, 255, 255, 255)))
        .unwrap();
    assert_eq!(d.layers()[0].name(), "Paper");
}

#[test]
fn odd_canvas_changes_place_each_layer_at_the_requested_anchor() {
    let paper = Color::rgba(10, 20, 30, 255);
    let fill = Color::rgba(40, 50, 60, 128);
    let mark = Color::rgba(255, 0, 0, 255);
    let ink = Color::rgba(0, 0, 255, 255);
    // Hand-count leading padding for three extra columns and five extra rows.
    // The trailing side takes the unmatched pixel when centered.
    for (column, left) in [(0, 0), (1, 1), (2, 3)] {
        for (row, top) in [(0, 0), (1, 2), (2, 5)] {
            let anchor = Anchor { column, row };
            let mut d = Document::new_with_background(2, 2, 123.456, paper).unwrap();
            assert_eq!(d.resolution(), 123.456);
            assert_eq!(d.undo_len(), 0);
            pixel(&mut d, 0, 0, mark);
            d.add_layer("Ink").unwrap();
            pixel(&mut d, 1, 1, ink);

            d.resize_canvas(5, 7, anchor, fill).unwrap();
            let mut bottom = [fill; 35];
            let mut upper = [Color::TRANSPARENT; 35];
            let start = top * 5 + left;
            bottom[start] = mark;
            for offset in [1, 5, 6] {
                bottom[start + offset] = paper;
            }
            upper[start + 6] = ink;
            assert_eq!(d.layers()[0].pixels().to_vec(), bottom, "{anchor:?}");
            assert_eq!(d.layers()[1].pixels().to_vec(), upper, "{anchor:?}");

            // Cropping with the same anchor must remove exactly the padding.
            d.resize_canvas(2, 2, anchor, fill).unwrap();
            assert_eq!(d.layers()[0].pixels().to_vec(), [mark, paper, paper, paper]);
            assert_eq!(d.layers()[1].pixels()[3], ink);
        }
    }
}

#[test]
fn image_size_limits_include_the_last_representable_canvas() {
    use hoshi_core::MAX_DIMENSION as MAX;
    for (w, h) in [(MAX, 1), (1, MAX)] {
        assert_eq!(Document::validate_image_size(w, h), Ok(()));
    }
    for (w, h) in [(0, 1), (1, 0), (MAX + 1, 1), (1, MAX + 1)] {
        assert_eq!(
            Document::validate_image_size(w, h),
            Err(Error::InvalidDimensions)
        );
    }
    // On 64-bit targets both axes hit their limits before RGBA byte capacity.
    #[cfg(target_pointer_width = "64")]
    assert_eq!(Document::validate_image_size(MAX, MAX), Ok(()));
    // On 32-bit targets (2^15 - 1)(2^15 + 1) = 2^30 - 1 RGBA pixels.
    #[cfg(target_pointer_width = "32")]
    {
        assert_eq!(Document::validate_image_size(32767, 32769), Ok(()));
        assert_eq!(
            Document::validate_image_size(32768, 32768),
            Err(Error::InvalidDimensions)
        );
    }
}

#[test]
fn flatten_bakes_opacity_and_excludes_hidden_pixels() {
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let mut d = Document::new_with_background(2, 1, 96., red).unwrap();
    d.add_layer("Ink").unwrap();
    pixel(&mut d, 0, 0, blue);
    d.set_layer_properties(1, true, 128).unwrap();
    d.add_layer("Hidden").unwrap();
    pixel(&mut d, 1, 0, blue);
    d.set_layer_properties(2, false, 255).unwrap();
    d.flatten().unwrap();
    // Blue contributes 128/255, leaving 127/255 of the opaque red.
    let blended = Color::rgba(127, 0, 128, 255);
    assert_eq!(d.layers()[0].pixels().to_vec(), [blended, red]);

    // A lone translucent layer still needs its opacity baked into alpha.
    d.set_layer_properties(0, true, 100).unwrap();
    d.flatten().unwrap();
    assert_eq!(d.layers()[0].opacity(), 255);
    assert_eq!(d.layers()[0].pixels()[1], Color::rgba(255, 0, 0, 100));
}

#[test]
fn layer_transforms_keep_selection_and_neighbors_and_undo_in_one_step() {
    use hoshi_core::{HistoryLabel, LayerTransform, SelectionArea, SelectionMode};

    let mut d = Document::new(2, 3).unwrap();
    pixel(&mut d, 1, 0, Color::rgba(0, 0, 255, 255));
    d.add_layer("Ink").unwrap();
    for i in 0..6 {
        pixel(&mut d, i % 2, i / 2, Color::rgba((i + 1) as u8, 0, 0, 255));
    }
    d.add_layer("Overlay").unwrap();
    pixel(&mut d, 0, 2, Color::rgba(0, 255, 0, 128));
    d.select_layer(1).unwrap();
    d.select(
        SelectionArea::Rectangle {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 2.,
        },
        SelectionMode::Replace,
    )
    .unwrap();
    let original = d.layers().to_vec();
    let selection = d.selection_contours();
    assert!(!selection.is_empty());
    let before = d.undo_len();

    for (transform, label, expected) in [
        (
            LayerTransform::FlipHorizontal,
            HistoryLabel::FlipLayerHorizontal,
            [2, 1, 4, 3, 6, 5],
        ),
        (
            LayerTransform::FlipVertical,
            HistoryLabel::FlipLayerVertical,
            [5, 6, 3, 4, 1, 2],
        ),
        (
            LayerTransform::Rotate180,
            HistoryLabel::RotateLayer180,
            [6, 5, 4, 3, 2, 1],
        ),
    ] {
        d.transform_layer(transform).unwrap();
        assert_eq!(d.undo_len(), before + 1);
        assert_eq!(d.history_steps().last().unwrap().label, label);
        assert_eq!((d.width(), d.height()), (2, 3));
        assert_eq!(d.selected_layer(), 1);
        assert_eq!(d.selection_contours(), selection);
        assert_eq!(d.layers()[0], original[0]);
        assert_eq!(d.layers()[2], original[2]);
        assert_eq!(
            d.layers()[1].pixels().to_vec(),
            expected.map(|r| Color::rgba(r, 0, 0, 255))
        );

        d.undo().unwrap();
        assert_eq!(d.layers(), original);
        assert_eq!(d.selection_contours(), selection);
        assert_eq!(d.undo_len(), before);
    }
}

#[test]
fn flipping_a_sparse_layer_preserves_its_tile_budget() {
    let mut d = Document::new(262_144, 262_144).unwrap();
    d.add_layer("Ink").unwrap();
    let ink = Color::rgba(10, 20, 30, 255);
    pixel(&mut d, 3, 7, ink);
    let bytes = d.layers()[1].pixels().allocated_bytes();
    d.transform_layer(hoshi_core::LayerTransform::FlipHorizontal)
        .unwrap();
    let pixels = d.layers()[1].pixels();
    assert_eq!(pixels.get(262_140, 7), ink);
    assert_eq!(pixels.get(3, 7), Color::TRANSPARENT);
    assert_eq!(pixels.allocated_bytes(), bytes);
    assert_eq!(d.layers()[0].pixels().allocated_bytes(), 0);
}
