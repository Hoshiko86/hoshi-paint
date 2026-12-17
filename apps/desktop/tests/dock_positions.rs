use hoshi_desktop::PanelPlacement;
use hoshi_desktop::create_app_with_colors;
use slint::{ComponentHandle, LogicalSize};

#[derive(Clone, Copy, Debug)]
struct Bounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn separated(a: Bounds, b: Bounds) -> bool {
    a.x + a.width <= b.x + 0.5
        || b.x + b.width <= a.x + 0.5
        || a.y + a.height <= b.y + 0.5
        || b.y + b.height <= a.y + 0.5
}

#[test]
fn colors_can_dock_on_every_edge_without_covering_canvas() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state, picker) = create_app_with_colors().unwrap();
    picker.invoke_set_expanded(true);
    ui.window().set_size(LogicalSize::new(1400.0, 1100.0));
    ui.show().unwrap();
    ui.invoke_pointer_down(40.0, 40.0);
    ui.invoke_pointer_move(140.0, 100.0);
    ui.invoke_pointer_up(140.0, 100.0);
    let shape = state.borrow().document().active_shape();
    ui.invoke_show_colors();
    for placement in [
        PanelPlacement::Left,
        PanelPlacement::Right,
        PanelPlacement::Top,
        PanelPlacement::Bottom,
    ] {
        ui.invoke_set_colors_placement(placement);
        ui.window().take_snapshot().unwrap();
        assert_eq!(ui.get_colors_placement(), placement);
        assert!(ui.get_colors_docked() && ui.get_colors_visible());
        assert!(!picker.window().is_visible());
        let canvas = Bounds {
            x: ui.get_canvas_left(),
            y: ui.get_canvas_top(),
            width: ui.get_canvas_width(),
            height: ui.get_canvas_height(),
        };
        let colors = Bounds {
            x: ui.get_colors_host_left(),
            y: ui.get_colors_host_top(),
            width: ui.get_colors_host_width(),
            height: ui.get_colors_host_height(),
        };
        assert!(
            canvas.width >= 239.0 && canvas.height >= 199.0,
            "canvas must remain usable: {canvas:?}"
        );
        assert!(
            separated(canvas, colors),
            "Colors overlaps canvas on edge {placement:?}: {canvas:?} {colors:?}"
        );
        match placement {
            PanelPlacement::Left => {
                assert!(colors.x + colors.width <= canvas.x)
            }
            PanelPlacement::Right => {
                assert!(colors.x >= canvas.x + canvas.width)
            }
            PanelPlacement::Top => assert!(colors.y + colors.height <= canvas.y),
            PanelPlacement::Bottom => assert!(colors.y >= canvas.y + canvas.height),
            PanelPlacement::Floating => unreachable!(),
        }
        assert_eq!(state.borrow().document().active_shape(), shape);
        assert_eq!(state.borrow().document().undo_len(), 0);
    }
    ui.invoke_set_colors_placement(PanelPlacement::Floating);
    assert_eq!(ui.get_colors_placement(), PanelPlacement::Floating);
    assert!(picker.window().is_visible());
    ui.invoke_set_colors_placement(PanelPlacement::Bottom);
    assert_eq!(ui.get_colors_placement(), PanelPlacement::Bottom);
    assert!(!picker.window().is_visible());
    ui.invoke_set_colors_placement(PanelPlacement::Top);
    ui.window().set_size(LogicalSize::new(1120.0, 760.0));
    ui.window().take_snapshot().unwrap();
    assert!(ui.get_canvas_height() >= 199.0);
    assert!(ui.get_colors_host_height() > 56.0);
    assert_eq!(state.borrow().document().active_shape(), shape);
    ui.invoke_set_colors_placement(PanelPlacement::Left);
    ui.window().take_snapshot().unwrap();
    assert_eq!(ui.get_colors_placement(), PanelPlacement::Left);
    ui.invoke_set_colors_placement(PanelPlacement::Floating);
    assert!(!ui.get_colors_docked());
    assert!(picker.window().is_visible());
    assert_eq!(state.borrow().document().active_shape(), shape);
    ui.invoke_close_colors();
}

#[test]
fn every_colors_placement_round_trips() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, _, picker) = create_app_with_colors().unwrap();
    picker.invoke_set_expanded(true);
    ui.window().set_size(LogicalSize::new(1400., 1100.));
    ui.show().unwrap();
    ui.invoke_show_colors();
    for placement in [
        PanelPlacement::Floating,
        PanelPlacement::Left,
        PanelPlacement::Right,
        PanelPlacement::Top,
        PanelPlacement::Bottom,
    ] {
        ui.invoke_set_colors_placement(placement);
        assert_eq!(ui.get_colors_placement(), placement);
        assert_eq!(
            picker.window().is_visible(),
            placement == PanelPlacement::Floating
        );
    }
    ui.invoke_close_colors();
}

#[test]
fn more_less_changes_dock_width() {
    use hoshi_desktop::Translations;
    use i_slint_backend_testing::ElementHandle;
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let (ui, state, picker) = create_app_with_colors().unwrap();
    ui.window().set_size(LogicalSize::new(2000., 1200.));
    ui.show().unwrap();
    ui.invoke_set_colors_placement(PanelPlacement::Right);
    ui.window().take_snapshot().unwrap();
    let compact = ui.get_colors_host_width();
    for expanded in [true, false] {
        let text = ui.global::<Translations>();
        let label = if expanded {
            text.get_colors_more()
        } else {
            text.get_colors_less()
        };
        ElementHandle::find_by_accessible_label(&ui, &label)
            .next()
            .unwrap()
            .mock_single_click(slint::platform::PointerEventButton::Left);
        ui.window().take_snapshot().unwrap();
        assert_eq!(ui.get_colors_expanded(), expanded);
        assert_eq!(picker.get_expanded(), expanded);
        if expanded {
            assert!(ui.get_colors_host_width() > compact);
        } else {
            assert_eq!(ui.get_colors_host_width(), compact);
        }
        assert_eq!(state.borrow().document().undo_len(), 0);
    }
    picker.hide().unwrap();
    ui.hide().unwrap();
}
