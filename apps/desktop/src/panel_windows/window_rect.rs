use super::super::FloatRect;
use super::{
    AppWindow, Window,
    geometry::{screen_units_per_pixel, to_screen},
};
use hoshi_controller::convert::{saturating_i32, saturating_u32, unit_f32};
use slint::winit_030::{
    WinitWindowAccessor,
    winit::{dpi, window::Window as NativeWindow},
};

pub(super) fn workspace_origin(ui: &AppWindow) -> Point {
    (
        ui.get_canvas_left() - ui.get_canvas_layout_x(),
        ui.get_canvas_top() - ui.get_canvas_layout_y(),
    )
}

pub(super) fn screen_rect(window: &Window, logical: FloatRect) -> Option<FloatRect> {
    window
        .with_winit_window(|native| {
            Some(to_screen(
                native.inner_position().ok()?,
                native.scale_factor(),
                cfg!(target_os = "macos"),
                logical,
            ))
        })
        .flatten()
}

pub(super) fn outer_rect(window: &Window) -> Option<FloatRect> {
    window
        .with_winit_window(|native| {
            let position = native.outer_position().ok()?;
            let size = native.outer_size();
            let units = screen_units_per_pixel(native.scale_factor(), cfg!(target_os = "macos"));
            Some(FloatRect {
                x: unit_f32(f64::from(position.x)) * units,
                y: unit_f32(f64::from(position.y)) * units,
                width: unit_f32(f64::from(size.width)) * units,
                height: unit_f32(f64::from(size.height)) * units,
            })
        })
        .flatten()
}

fn frame_size(native: &NativeWindow) -> (u32, u32) {
    let outer = native.outer_size();
    let inner = native.inner_size();
    (
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    )
}

type Point = (f32, f32);

pub(super) fn pointer_geometry(
    window: &Window,
    point: Point,
    minimum: Point,
) -> Option<(Point, Point)> {
    window
        .with_winit_window(|native| {
            let origin = native.inner_position().ok()?;
            let scale = native.scale_factor();
            let units = screen_units_per_pixel(scale, cfg!(target_os = "macos"));
            let frame = frame_size(native);
            let rect = to_screen(
                origin,
                scale,
                cfg!(target_os = "macos"),
                FloatRect {
                    x: point.0,
                    y: point.1,
                    width: minimum.0,
                    height: minimum.1,
                },
            );
            Some((
                (rect.x, rect.y),
                (
                    rect.width + unit_f32(f64::from(frame.0)) * units,
                    rect.height + unit_f32(f64::from(frame.1)) * units,
                ),
            ))
        })
        .flatten()
}

pub(super) fn apply_rect(window: &Window, rect: &FloatRect, resize: bool) {
    window.with_winit_window(|native| {
        let to_physical =
            screen_units_per_pixel(native.scale_factor(), cfg!(target_os = "macos")).recip();
        let physical = |value: f32| f64::from((value * to_physical).round());
        if resize {
            let frame = frame_size(native);
            let width = saturating_u32(physical(rect.width)).saturating_sub(frame.0);
            let height = saturating_u32(physical(rect.height)).saturating_sub(frame.1);
            let size = dpi::PhysicalSize::new(width.max(1), height.max(1));
            if native.inner_size() != size {
                let _ = native.request_inner_size(size);
            }
        }
        let position = dpi::PhysicalPosition::new(
            saturating_i32(physical(rect.x)),
            saturating_i32(physical(rect.y)),
        );
        if native.outer_position().ok() != Some(position) {
            native.set_outer_position(position);
        }
    });
}
