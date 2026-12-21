use hoshi_controller::{Color, Controller, Tool};

#[test]
fn caller_owned_previews_match_legacy_previews() {
    use hoshi_controller::PreviewImage;

    let mut c = Controller::new(64, 48).unwrap();
    c.set_primary_color(Color::rgba(240, 30, 20, 255)).unwrap();
    c.pointer_down(10., 10.).unwrap();
    c.pointer_move(24., 24.).unwrap();
    c.pointer_up().unwrap();
    c.pan(5., 7.).unwrap();
    c.zoom_at(0., 0., 2.).unwrap();

    for scale in [1., 2.] {
        let expected = c.render_viewport(60, 60, scale);
        let direct = c.render_viewport_into::<PreviewImage>(60, 60, scale);
        assert_eq!(
            (direct.width, direct.height),
            (expected.width, expected.height)
        );
        assert_eq!(direct.rgba, expected.rgba);
        assert!(direct.rgba.as_chunks::<4>().0.contains(&[240, 30, 20, 255]));
    }
    let expected = c.thumbnail(40, 40);
    let direct = c.thumbnail_into::<PreviewImage>(40, 40);
    assert_eq!(
        (direct.width, direct.height),
        (expected.width, expected.height)
    );
    assert_eq!(direct.rgba, expected.rgba);
}

#[test]
fn short_preview_buffers_fill_only_complete_pixels() {
    use hoshi_controller::PreviewBuffer;

    struct ShortBuffer([u8; 22]);

    impl PreviewBuffer for ShortBuffer {
        fn with_size(width: u32, height: u32) -> Self {
            assert_eq!((width, height), (4, 4));
            Self([0; 22])
        }

        fn rgba_mut(&mut self) -> &mut [u8] {
            &mut self.0
        }
    }

    let c = Controller::new(4, 4).unwrap();
    for buffer in [
        c.render_viewport_into::<ShortBuffer>(4, 4, 1.),
        c.thumbnail_into::<ShortBuffer>(4, 4),
    ] {
        assert_eq!(&buffer.0[..20], &[224, 224, 224, 255].repeat(5));
        assert_eq!(&buffer.0[20..], &[0, 0]);
    }
}

#[test]
fn large_canvas_previews_are_bounded_and_respect_pan_zoom_and_transparency() {
    let mut c = Controller::new(262_144, 262_144).unwrap();
    let preview = c.render_viewport(160, 100, 2.);
    assert_eq!((preview.width, preview.height), (320, 200));
    assert_eq!(preview.rgba.len(), 320 * 200 * 4);
    assert_eq!(&preview.rgba[..4], &[224, 224, 224, 255]);
    let thumb = c.thumbnail(40, 32);
    assert_eq!((thumb.width, thumb.height), (40, 32));
    assert_eq!(thumb.rgba.len(), 40 * 32 * 4);
    assert_eq!(
        &thumb.rgba[..4],
        &[0, 0, 0, 0],
        "aspect-preserving thumbnail margins"
    );
    let (pw, ph) = c.preview_size();
    assert_eq!((pw, ph), (1024, 1024));
    assert_eq!(c.preview_rgba().len(), 1024 * 1024 * 4);
    // A small preview shape on a huge canvas must be visible without a full composite.
    c.set_primary_color(Color::rgba(240, 30, 20, 255)).unwrap();
    c.pointer_down(10., 10.).unwrap();
    c.pointer_move(30., 30.).unwrap();
    c.pointer_up().unwrap();
    let image = c.render_viewport(64, 64, 1.);
    let index = (15 * 64 + 15) * 4;
    assert_eq!(&image.rgba[index..index + 4], &[240, 30, 20, 255]);
    c.pan(10., 20.).unwrap();
    let image = c.render_viewport(64, 64, 1.);
    assert_eq!(
        &image.rgba[..4],
        &[0, 0, 0, 0],
        "outside the image is transparent workspace"
    );
    let index = (35 * 64 + 25) * 4;
    assert_eq!(&image.rgba[index..index + 4], &[240, 30, 20, 255]);
    c.zoom_at(0., 0., 2.).unwrap();
    let viewport = c.viewport();
    let x = ((15. * viewport.zoom + viewport.offset_x) * 2.).floor() as usize;
    let y = ((15. * viewport.zoom + viewport.offset_y) * 2.).floor() as usize;
    let image = c.render_viewport(128, 128, 2.);
    let index = (y * image.width as usize + x) * 4;
    assert_eq!(&image.rgba[index..index + 4], &[240, 30, 20, 255]);
}

#[test]
fn viewport_upload_budget_is_independent_of_canvas_or_window_size() {
    let c = Controller::new(262_144, 2).unwrap();
    let preview = c.render_viewport(20_000, 10_000, 4.);
    assert!(preview.width <= 4096 && preview.height <= 4096);
    assert!(u64::from(preview.width) * u64::from(preview.height) <= 4_194_304);
    assert_eq!(
        preview.rgba.len(),
        preview.width as usize * preview.height as usize * 4
    );
}

#[test]
fn canvas_picker_freezes_only_a_sparse_snapshot_including_the_preview() {
    let mut c = Controller::new(262_144, 262_144).unwrap();
    c.set_primary_color(Color::rgba(200, 80, 20, 128)).unwrap();
    c.pointer_down(10., 10.).unwrap();
    c.pointer_move(30., 30.).unwrap();
    c.pointer_up().unwrap();
    c.set_tool(Tool::Eyedropper).unwrap();
    c.pointer_down(15., 15.).unwrap();
    let first = c.primary_color();
    c.pointer_move(16., 16.).unwrap();
    assert_eq!(
        c.primary_color(),
        first,
        "sampling must not feed recolored preview pixels back into the drag"
    );
    c.pointer_up().unwrap();
}

#[test]
fn fit_view_makes_the_maximum_canvas_accessible_and_keeps_zoom_anchored() {
    let mut c = Controller::new(262_144, 262_144).unwrap();
    c.fit_viewport(1000., 700.).unwrap();
    let view = c.viewport();
    assert!(view.zoom < 0.01);
    assert!(view.offset_x >= 0. && view.offset_y >= 0.);
    assert!(262_144. * view.zoom + view.offset_x <= 1000.);
    assert!(262_144. * view.zoom + view.offset_y <= 700.);
    let point = view.to_document(500., 350.);
    c.zoom_at(500., 350., 2.).unwrap();
    let next = c.viewport().to_document(500., 350.);
    assert!((next.0 - point.0).abs() < 1e-6 && (next.1 - point.1).abs() < 1e-6);
    c.fit_viewport(240., 200.).unwrap();
    assert!(262_144. * c.viewport().zoom + c.viewport().offset_y <= 200.);
    let before = c.viewport();
    assert!(c.fit_viewport(f64::NAN, 500.).is_err());
    assert_eq!(c.viewport(), before);
}

#[test]
fn center_view_keeps_one_to_one_zoom_and_places_the_document_in_the_workspace() {
    let mut c = Controller::new(320, 200).unwrap();
    c.center_viewport(1000., 700.).unwrap();
    let view = c.viewport();
    assert_eq!(view.zoom, 1.);
    assert_eq!(view.offset_x, 340.);
    assert_eq!(view.offset_y, 250.);

    let before = view;
    assert!(c.center_viewport(0., 700.).is_err());
    assert_eq!(c.viewport(), before);
}

#[test]
fn very_thin_images_remain_visible_in_thumbnails_and_fit_view() {
    for (width, height) in [(262_144, 1), (1, 262_144)] {
        let mut c = Controller::new(width, height).unwrap();
        let preview = c.thumbnail(40, 32);
        assert!(preview.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        let preview = c.preview_rgba();
        assert!(preview.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        c.fit_viewport(1000., 700.).unwrap();
        let preview = c.render_viewport(1000, 700, 1.);
        assert!(preview.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
    }
}

#[test]
fn layer_thumbnail_samples_committed_pixels_even_when_hidden() {
    use hoshi_controller::PreviewImage;

    let mut c = Controller::new(24, 24).unwrap();
    c.set_primary_color(Color::rgba(0, 0, 255, 255)).unwrap();
    c.pointer_down(0., 0.).unwrap();
    c.pointer_move(24., 24.).unwrap();
    c.pointer_up().unwrap();
    c.commit().unwrap();

    let layer = c.add_layer("Red square").unwrap();
    c.set_primary_color(Color::rgba(255, 0, 0, 255)).unwrap();
    c.pointer_down(8., 8.).unwrap();
    c.pointer_move(18., 18.).unwrap();
    c.pointer_up().unwrap();
    let pixel =
        |image: &PreviewImage, x, y| image.rgba.as_chunks::<4>().0[y * image.width as usize + x];
    let live = c
        .layer_thumbnail_into::<PreviewImage>(layer, 24, 24)
        .unwrap();
    assert_eq!(pixel(&live, 12, 12), [224, 224, 224, 255]);
    c.commit().unwrap();

    let committed = c
        .layer_thumbnail_into::<PreviewImage>(layer, 24, 24)
        .unwrap();
    assert_eq!(pixel(&committed, 12, 12), [255, 0, 0, 255]);
    assert_eq!(pixel(&committed, 2, 2), [224, 224, 224, 255]);
    c.set_layer_properties(layer, false, 0).unwrap();
    let hidden = c
        .layer_thumbnail_into::<PreviewImage>(layer, 24, 24)
        .unwrap();
    assert_eq!(hidden.rgba, committed.rgba);
    assert!(
        c.layer_thumbnail_into::<PreviewImage>(layer + 1, 24, 24)
            .is_none()
    );
}

#[test]
fn very_wide_layer_thumbnail_has_bounded_storage() {
    use hoshi_controller::PreviewImage;

    let c = Controller::new(262_144, 1).unwrap();
    let thumbnail = c.layer_thumbnail_into::<PreviewImage>(0, 48, 36).unwrap();
    assert_eq!((thumbnail.width, thumbnail.height), (48, 36));
    assert_eq!(thumbnail.rgba.len(), 48 * 36 * 4);
    assert!(
        thumbnail
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] == 255)
    );
}

fn check_cache(c: &mut Controller) {
    use hoshi_controller::PreviewImage;
    let expected = c.thumbnail(c.document().width(), c.document().height());
    let actual = c.cached_document_into::<PreviewImage>();
    assert_eq!(
        (actual.width, actual.height),
        (expected.width, expected.height)
    );
    assert!(actual.rgba == expected.rgba);
    for factor in [1., 2.25] {
        c.zoom_at(0., 0., factor).unwrap();
        c.pan(-13.5, 5.25).unwrap();
        let expected = c.render_viewport(321, 198, 1.5);
        let actual = c.cached_viewport_into::<PreviewImage>(321, 198, 1.5);
        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height)
        );
        assert!(actual.rgba == expected.rgba);
        c.reset_view();
    }
}

#[test]
fn cached_previews_track_edits_and_history() {
    use hoshi_controller::Anchor;
    use hoshi_core::{Document, SelectionArea, SelectionMode};
    for (w, h) in [(300, 200), (100, 100), (129, 257), (1500, 1000)] {
        let mut c = Controller::new(w, h).unwrap();
        c.add_layer("middle").unwrap();
        let top = c.add_layer("top").unwrap();
        check_cache(&mut c);
        c.set_tool(Tool::Brush).unwrap();
        c.pointer_down(12., 12.).unwrap();
        c.pointer_move(55., 55.).unwrap();
        c.pointer_up().unwrap();
        check_cache(&mut c);
        assert!(c.undo().unwrap());
        check_cache(&mut c);
        assert!(c.redo().unwrap());
        check_cache(&mut c);
        c.set_layer_visible(top, false).unwrap();
        check_cache(&mut c);
        c.set_layer_properties(top, true, 123).unwrap();
        check_cache(&mut c);
        c.move_layer_down().unwrap();
        check_cache(&mut c);
        c.set_tool(Tool::Rectangle).unwrap();
        c.pointer_down(15., 15.).unwrap();
        c.pointer_move(140., 90.).unwrap();
        check_cache(&mut c);
        c.pointer_up().unwrap();
        assert!(c.commit().unwrap());
        check_cache(&mut c);
        c.set_tool(Tool::Brush).unwrap();
        c.pointer_down(20., 50.).unwrap();
        c.pointer_move(145., 40.).unwrap();
        check_cache(&mut c);
        c.pointer_up().unwrap();
        c.select(
            SelectionArea::Rectangle {
                x: 10.,
                y: 10.,
                width: 60.,
                height: 60.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
        c.set_tool(Tool::MovePixels).unwrap();
        c.pointer_down(25., 40.).unwrap();
        check_cache(&mut c);
        c.pointer_move(78., 64.).unwrap();
        check_cache(&mut c);
        c.pointer_up().unwrap();
        assert!(c.document().has_floating());
        check_cache(&mut c);
        c.resize_canvas(
            w + 5,
            h + 8,
            Anchor { row: 1, column: 1 },
            Color::TRANSPARENT,
        )
        .unwrap();
        check_cache(&mut c);
        c.replace_document(Document::new(w + 5, h + 8).unwrap());
        check_cache(&mut c);
    }
}

#[test]
fn cache_leaves_room_for_a_stroke() {
    use hoshi_controller::PreviewImage;
    use hoshi_core::{configure_memory_budget, memory_usage};

    // Isolate the process-wide memory budget from other tests.
    if std::env::var_os("HOSHI_STROKE_BUDGET_CHILD").is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "large_preview::cache_leaves_room_for_a_stroke"])
                .env("HOSHI_STROKE_BUDGET_CHILD", "1")
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    const BUDGET: u64 = 64 * 1024 * 1024;
    configure_memory_budget(BUDGET).unwrap();
    let mut c = Controller::new(4000, 4000).unwrap();
    let before = memory_usage();
    c.cached_document_into::<PreviewImage>();
    assert!((1..=BUDGET / 4).contains(&(memory_usage() - before)));
    c.set_tool(Tool::Brush).unwrap();
    c.set_primary_color(Color::rgba(200, 10, 30, 255)).unwrap();
    c.pointer_down(30., 30.).unwrap();
    c.pointer_move(50., 50.).unwrap();
    c.pointer_up().unwrap();
    assert!(c.undo().unwrap());
}

#[test]
fn cached_viewports_match_direct_sampling_across_live_tile_edges() {
    use hoshi_controller::PreviewImage;
    use hoshi_core::{Document, TILE_SIZE};

    let (w, h) = (TILE_SIZE + 19, TILE_SIZE + 13);
    // Distinct coordinates expose wrong rows, columns and partial-tile strides.
    let pixels = (0..h)
        .flat_map(|y| (0..w).map(move |x| Color::rgba(x as u8, y as u8, 42, 255)))
        .collect();
    let mut c = Controller::new(w, h).unwrap();
    c.replace_document(Document::from_rgba(w, h, 96., pixels).unwrap());
    let edge = f64::from(TILE_SIZE);
    c.set_primary_color(Color::rgba(255, 0, 0, 255)).unwrap();
    c.set_antialiasing(false).unwrap();

    // Warm the committed cache, then compare against the uncached renderer
    // with a live fill straddling the intersection of four tiles.
    for live in [false, true] {
        if live {
            c.pointer_down(edge - 9., edge - 7.).unwrap();
            c.pointer_move(edge + 8., edge + 6.).unwrap();
            c.pointer_up().unwrap();
            assert!(c.document().active_shape().is_some());
        }
        for (zoom, dx, dy, scale) in [
            (1., 0., 0., 1.),
            (0.5, 4.25, -2.5, 2.),
            (1. / 32., 0.5, 0.5, 1.),
            (3., -2.5 * edge, -2.25 * edge, 1.5),
        ] {
            c.zoom_at(0., 0., zoom).unwrap();
            c.pan(dx, dy).unwrap();
            let view = c.viewport();
            assert_eq!((view.zoom, view.offset_x, view.offset_y), (zoom, dx, dy));
            let direct = c.render_viewport_into::<PreviewImage>(163, 151, scale);
            let cached = c.cached_viewport_into::<PreviewImage>(163, 151, scale);
            assert_eq!((cached.width, cached.height), (direct.width, direct.height));
            assert!(cached.rgba == direct.rgba, "live={live}, zoom={zoom}");
            if live && zoom == 1. {
                for y in [TILE_SIZE - 1, TILE_SIZE] {
                    for x in [TILE_SIZE - 1, TILE_SIZE] {
                        let i = (y * cached.width + x) as usize;
                        assert_eq!(cached.rgba.as_chunks::<4>().0[i], [255, 0, 0, 255]);
                    }
                }
            }
            c.reset_view();
        }
    }
}

#[test]
fn thumbnail_samples_pixel_centers_and_centers_the_fitted_image() {
    use hoshi_core::Document;

    let mut c = Controller::new(3, 2).unwrap();
    let colors = (1..=6).map(|r| Color::rgba(r, 0, 0, 255)).collect();
    c.replace_document(Document::from_rgba(3, 2, 96., colors).unwrap());
    let check = |w, h, samples: &[u8]| {
        let thumb = c.thumbnail(w, h);
        assert_eq!((thumb.width, thumb.height), (w, h));
        let expected: Vec<_> = samples
            .iter()
            .flat_map(|&r| if r == 0 { [0; 4] } else { [r, 0, 0, 255] })
            .collect();
        assert_eq!(thumb.rgba, expected);
    };
    // Hand sampled: each source pixel fills a 2x2 block at double size.
    check(
        6,
        4,
        &[
            1, 1, 2, 2, 3, 3, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 4, 4, 5, 5, 6, 6,
        ],
    );
    // The centered 1.5x1 footprint samples (0.5, 1) and (2.5, 1).
    check(2, 1, &[4, 6]);
    // At native scale the two extra columns or rows are transparent.
    check(5, 2, &[0, 1, 2, 3, 0, 0, 4, 5, 6, 0]);
    check(3, 4, &[0, 0, 0, 1, 2, 3, 4, 5, 6, 0, 0, 0]);
}

#[test]
fn whole_image_preview_preserves_native_area_then_fits_the_long_side() {
    // 2048 * 512 is exactly 2^20; 61681 * 17 is exactly 2^20 + 1.
    // One extra column or row also exercises rounding on the short side.
    for (w, h, expected) in [
        (2048, 512, (2048, 512)),
        (61681, 17, (1024, 1)),
        (2049, 512, (1024, 256)),
        (512, 2049, (256, 1024)),
        (2048, 513, (1024, 257)),
    ] {
        assert_eq!(Controller::new(w, h).unwrap().preview_size(), expected);
    }
}

#[test]
fn viewport_dimensions_obey_device_side_and_area_limits() {
    // Record the allocation request without sampling millions of pixels.
    #[derive(Debug, PartialEq)]
    struct Size(u32, u32);
    impl hoshi_controller::PreviewBuffer for Size {
        fn with_size(width: u32, height: u32) -> Self {
            Self(width, height)
        }
        fn rgba_mut(&mut self) -> &mut [u8] {
            &mut []
        }
    }

    let c = Controller::new(1, 1).unwrap();
    // Hand computed: constrain both axes by the same factor, then floor.
    // 2113 * 1985 is one device pixel over the 2^22 area budget.
    for (w, h, scale, expected) in [
        (4096, 32, 1., Size(4096, 32)),
        (4097, 32, 1., Size(4096, 31)),
        (16, 2048, 2., Size(32, 4096)),
        (16, 2049, 2., Size(31, 4096)),
        (2048, 2048, 1., Size(2048, 2048)),
        (2113, 1985, 1., Size(2112, 1984)),
        (1024, 1024, 2., Size(2048, 2048)),
        (1025, 1024, 2., Size(2048, 2047)),
    ] {
        assert_eq!(c.render_viewport_into::<Size>(w, h, scale), expected);
    }
}
