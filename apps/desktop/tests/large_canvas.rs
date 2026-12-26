use hoshi_controller::Color;
use hoshi_desktop::{create_app, refresh_workspace};
use slint::{ComponentHandle, LogicalSize};

#[test]
fn huge_document_uses_a_viewport_texture_and_updates_when_window_resizes() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    for (width, height, large) in [(127, 93, false), (1200, 900, true)] {
        state
            .borrow_mut()
            .new_image(width, height, 96., Color::rgba(42, 90, 200, 120))
            .unwrap();
        refresh_workspace(&ui, &state);
        assert_eq!(ui.get_viewport_preview(), large);
        let expected = if large {
            state.borrow().render_viewport(
                ui.get_canvas_width().ceil().max(1.) as u32,
                ui.get_canvas_height().ceil().max(1.) as u32,
                f64::from(ui.window().scale_factor()),
            )
        } else {
            state.borrow().thumbnail(width, height)
        };
        let actual = ui.get_canvas_image().to_rgba8().unwrap();
        assert_eq!(
            (actual.width(), actual.height()),
            (expected.width, expected.height)
        );
        assert!(actual.as_bytes() == expected.rgba);
        if !large {
            state
                .borrow_mut()
                .active_mut()
                .unwrap()
                .zoom_at(0., 0., 0.5)
                .unwrap();
            refresh_workspace(&ui, &state);
            assert!(ui.get_viewport_preview());
            state.borrow_mut().reset_view();
            refresh_workspace(&ui, &state);
            assert!(!ui.get_viewport_preview());
        }
    }
    state
        .borrow_mut()
        .new_image(262_144, 262_144, 96., Color::rgba(255, 255, 255, 255))
        .unwrap();
    refresh_workspace(&ui, &state);
    ui.window().take_snapshot().unwrap();
    assert!(ui.get_viewport_preview());
    let size = ui.get_canvas_image().size();
    assert!(u64::from(size.width) * u64::from(size.height) <= 4_194_304);
    assert!(size.width < 2000 && size.height < 2000);
    assert_eq!(
        (ui.get_image_width(), ui.get_image_height()),
        (262_144, 262_144)
    );
    ui.window().set_size(LogicalSize::new(1400., 1000.));
    ui.window().take_snapshot().unwrap();
    let larger = ui.get_canvas_image().size();
    assert!(larger.width > size.width);
    assert!(larger.height > size.height);
    ui.invoke_fit_canvas();
    assert!(state.borrow().viewport().zoom < 0.01);
    assert!(!ui.get_status().contains(" · 0%"));
    ui.window().take_snapshot().unwrap();
    state.borrow_mut().reset_view();
    ui.invoke_close_tools();
    // Pan exposes ordinary workspace outside the image, with no stretched stale texture.
    state.borrow_mut().pan(60., 50.).unwrap();
    refresh_workspace(&ui, &state);
    let snapshot = ui.window().take_snapshot().unwrap();
    let x = ui.get_canvas_left() as usize + 10;
    let y = ui.get_canvas_top() as usize + 10;
    let pixel = snapshot.as_slice()[y * snapshot.width() as usize + x];
    assert_eq!(
        slint::Color::from_rgb_u8(pixel.r, pixel.g, pixel.b),
        ui.get_pasteboard_color()
    );
    ui.hide().unwrap();
}

#[test]
fn selection_timer_updates_only_the_overlay_until_deselected() {
    use i_slint_backend_testing::mock_elapsed_time;
    use std::time::Duration;

    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    mock_elapsed_time(Duration::ZERO);
    ui.invoke_close_tools();

    state
        .borrow_mut()
        .active_mut()
        .unwrap()
        .select_all()
        .unwrap();
    refresh_workspace(&ui, &state);
    let first = ui.get_selection_image().to_rgba8().unwrap();
    assert!(first.as_slice().iter().any(|pixel| pixel.a == 255));
    let canvas = ui.get_canvas_image().to_rgba8().unwrap();

    mock_elapsed_time(Duration::from_millis(150));
    let next = ui.get_selection_image().to_rgba8().unwrap();
    assert_ne!(first.as_slice(), next.as_slice());
    let after_tick = ui.get_canvas_image().to_rgba8().unwrap();
    assert!(std::ptr::eq(canvas.as_slice(), after_tick.as_slice()));

    ui.hide().unwrap();
    mock_elapsed_time(Duration::from_millis(150));
    let hidden = ui.get_selection_image().to_rgba8().unwrap();
    assert!(std::ptr::eq(next.as_slice(), hidden.as_slice()));
    ui.show().unwrap();
    mock_elapsed_time(Duration::from_millis(150));
    assert_ne!(
        hidden.as_slice(),
        ui.get_selection_image().to_rgba8().unwrap().as_slice()
    );

    state
        .borrow_mut()
        .active_mut()
        .unwrap()
        .deselect_all()
        .unwrap();
    refresh_workspace(&ui, &state);
    assert_eq!(ui.get_selection_image().size().width, 0);
    mock_elapsed_time(Duration::from_millis(150));
    assert_eq!(ui.get_selection_image().size().width, 0);
    assert_eq!(ui.get_selection_phase(), 0);
    ui.hide().unwrap();
}

#[test]
fn pixel_grid_menu_toggles_only_the_overlay_and_remembers_low_zoom() {
    use hoshi_desktop::MenusText;
    use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
    use slint::platform::PointerEventButton;
    use std::time::Duration;

    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state) = create_app().unwrap();
    ui.window().set_size(LogicalSize::new(1120., 850.));
    ui.show().unwrap();
    ui.window().take_snapshot().unwrap();
    mock_elapsed_time(Duration::ZERO);
    ui.invoke_close_tools();
    let zoom = |factor| {
        let mut workspace = state.borrow_mut();
        let controller = workspace.active_mut().unwrap();
        controller.reset_view();
        controller.zoom_at(0., 0., factor).unwrap();
        drop(workspace);
        refresh_workspace(&ui, &state);
        ui.window().take_snapshot().unwrap();
    };
    let toggle = || {
        let text = ui.global::<MenusText>();
        for label in [text.get_menu_view(), text.get_menu_pixel_grid()] {
            ElementHandle::find_by_accessible_label(&ui, &label)
                .next()
                .unwrap()
                .mock_single_click(PointerEventButton::Left);
            ui.window().take_snapshot().unwrap();
        }
    };

    zoom(8.);
    assert!(!ui.get_pixel_grid());
    let canvas = ui.get_canvas_image().to_rgba8().unwrap();
    toggle();
    assert!(ui.get_pixel_grid());
    let grid = ui.get_selection_image().to_rgba8().unwrap();
    assert!(grid.as_slice().iter().any(|p| p.a > 0));
    assert!(std::ptr::eq(
        canvas.as_slice(),
        ui.get_canvas_image().to_rgba8().unwrap().as_slice()
    ));
    mock_elapsed_time(Duration::from_millis(150));
    assert!(std::ptr::eq(
        grid.as_slice(),
        ui.get_selection_image().to_rgba8().unwrap().as_slice()
    ));
    zoom(3.);
    assert!(ui.get_pixel_grid());
    assert_eq!(ui.get_selection_image().size().width, 0);
    zoom(4.);
    assert!(ui.get_selection_image().size().width > 0);
    toggle();
    assert!(!ui.get_pixel_grid());
    assert_eq!(ui.get_selection_image().size().width, 0);
    ui.hide().unwrap();
}
