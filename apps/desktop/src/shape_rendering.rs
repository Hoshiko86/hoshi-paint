//! Bind rendering controls without putting renderer decisions in the UI layer.
use crate::{AppWindow, SharedController, update_workspace, workspace::Workspace};
use hoshi_controller::{FillPattern, LineSettings, LineStyle, ToolSettings};
use hoshi_core::{CurveKind, LineCap};
use slint::ComponentHandle;

// Dropdown order is a presentation detail; all editor APIs use named variants.
const KINDS: [CurveKind; 3] = [CurveKind::Straight, CurveKind::Spline, CurveKind::Bezier];
const CAPS: [LineCap; 4] = [
    LineCap::Flat,
    LineCap::Rounded,
    LineCap::Arrow,
    LineCap::FilledArrow,
];
const LINES: [LineStyle; 5] = [
    LineStyle::Solid,
    LineStyle::Dash,
    LineStyle::Dot,
    LineStyle::DashDot,
    LineStyle::DashDotDot,
];
/// Fill patterns in the shared dropdown order.
pub(super) const FILLS: [FillPattern; 8] = [
    FillPattern::Solid,
    FillPattern::Horizontal,
    FillPattern::Vertical,
    FillPattern::ForwardDiagonal,
    FillPattern::BackwardDiagonal,
    FillPattern::Cross,
    FillPattern::DiagonalCross,
    FillPattern::Checkerboard,
];
pub(super) fn refresh(ui: &AppWindow, state: &Workspace) {
    let settings = state.settings();
    ui.set_stroke_width_pixels(settings.brush.width.get() as f32);
    ui.set_shape_antialiasing(settings.antialias);
    ui.set_line_kind(
        KINDS
            .iter()
            .position(|v| *v == settings.line.kind)
            .unwrap_or(0) as i32,
    );
    ui.set_line_start_cap(
        CAPS.iter()
            .position(|v| *v == settings.line.start_cap)
            .unwrap_or(0) as i32,
    );
    ui.set_line_end_cap(
        CAPS.iter()
            .position(|v| *v == settings.line.end_cap)
            .unwrap_or(0) as i32,
    );
    ui.set_line_style(
        LINES
            .iter()
            .position(|v| *v == settings.shape.line_style)
            .unwrap_or(0) as i32,
    );
    ui.set_fill_pattern(FILLS.iter().position(|v| *v == settings.fill).unwrap_or(0) as i32);
}
pub(super) fn bind(ui: &AppWindow, state: SharedController) {
    bind_line(ui, &state);
    let (weak, controller) = (ui.as_weak(), state.clone());
    ui.on_edit_stroke_width_pixels(move |width| {
        // Slint transports floats as f32. Its shortest decimal representation
        // preserves entries such as 0.01 instead of exposing binary-rounding
        // noise to the controller's canonical f64 range validation.
        let width = width.to_string().parse::<f64>().unwrap_or(f64::NAN);
        update_workspace(&weak, &controller, |w| {
            w.edit_tool(|c| c.set_stroke_width_pixels(width))
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    ui.on_adjust_outline_width(move |delta| {
        update_workspace(&weak, &controller, |w| {
            w.edit_tool(|c| {
                c.set_stroke_width_pixels(
                    (c.stroke_width_pixels() + f64::from(delta)).clamp(0.01, 65536.),
                )
            })
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    ui.on_toggle_shape_antialiasing(move |enabled| {
        update_workspace(&weak, &controller, |w| {
            w.edit_tool(|c| c.set_antialiasing(enabled))
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    ui.on_select_line_style(move |index| {
        if let Some(style) = LINES.get(index as usize).copied() {
            update_workspace(&weak, &controller, |w| {
                w.edit_tool(|c| c.set_line_style(style))
            });
        }
    });
    let weak = ui.as_weak();
    ui.on_select_fill_pattern(move |index| {
        if let Some(pattern) = FILLS.get(index as usize).copied() {
            update_workspace(&weak, &state, |w| {
                w.edit_tool(|c| c.set_fill_pattern(pattern))
            });
        }
    });
}

fn bind_line(ui: &AppWindow, state: &SharedController) {
    let (weak, controller) = (ui.as_weak(), state.clone());
    ui.on_select_line_kind(move |index| {
        if let Some(kind) = KINDS.get(index as usize).copied() {
            update_workspace(&weak, &controller, |w| {
                w.edit_tool(|c| {
                    c.set_settings(ToolSettings {
                        line: LineSettings {
                            kind,
                            ..c.settings().line
                        },
                        ..c.settings()
                    })
                })
            });
        }
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    ui.on_select_line_start_cap(move |index| {
        if let Some(start_cap) = CAPS.get(index as usize).copied() {
            update_workspace(&weak, &controller, |w| {
                w.edit_tool(|c| {
                    c.set_settings(ToolSettings {
                        line: LineSettings {
                            start_cap,
                            ..c.settings().line
                        },
                        ..c.settings()
                    })
                })
            });
        }
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    ui.on_select_line_end_cap(move |index| {
        if let Some(end_cap) = CAPS.get(index as usize).copied() {
            update_workspace(&weak, &controller, |w| {
                w.edit_tool(|c| {
                    c.set_settings(ToolSettings {
                        line: LineSettings {
                            end_cap,
                            ..c.settings().line
                        },
                        ..c.settings()
                    })
                })
            });
        }
    });
}
