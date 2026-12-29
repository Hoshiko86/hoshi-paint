//! Bind the context bar to shared tool settings.
use crate::{
    AppWindow, FloodModeChoice, FloodSamplingChoice, GradientKindChoice, GradientModeChoice,
    GradientRepeatChoice, PickerAfterClickChoice, PickerSamplingChoice, PickerSizeChoice,
    SelectModeChoice, ShapeKindChoice, SharedController, ToolOptionsState, shape_rendering::FILLS,
    update_workspace, workspace::Workspace,
};
use hoshi_controller::{
    AfterClick, ControllerError, FillPattern, FloodSettings, GradientSettings, PickerSampling,
    PickerSettings, SampleSize, SelectSettings, SelectSize, ToolSettings,
};
use hoshi_core::{
    FloodMode, FloodSampling, GradientKind, GradientMode, GradientRepeat, Resampling, ShapeKind,
    Tolerance,
};
use slint::ComponentHandle;

// Match the Resize Image dialog and the Move Pixels choice list.
const PIXEL_RESAMPLING: [Resampling; 8] = [
    Resampling::Bicubic,
    Resampling::BicubicSmooth,
    Resampling::Bilinear,
    Resampling::BilinearLowQuality,
    Resampling::AdaptiveSharp,
    Resampling::Lanczos,
    Resampling::Fant,
    Resampling::Nearest,
];

/// Project controller settings while retaining the session's screen source.
pub(super) fn refresh(ui: &AppWindow, state: &Workspace) {
    let options = ui.global::<ToolOptionsState>();
    let settings = state.settings();
    options.set_pixel_resampling(
        PIXEL_RESAMPLING
            .iter()
            .position(|&method| method == settings.pixel_resampling)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(0),
    );
    let brush = settings.brush;
    options.set_brush_hardness(i32::from(brush.hardness.get()));
    options.set_brush_spacing(i32::from(brush.spacing.get()));
    options.set_brush_fill(fill_index(brush.fill));
    options.set_brush_smoothing(brush.smoothing);
    options.set_shape_kind(shape_choice(state.shape_kind()));
    options.set_corner_radius(hoshi_controller::convert::unit_f32(state.corner_radius()));
    // Update only the active pair so each fixed mode retains its last valid values.
    options.set_select_mode(match settings.select.size() {
        SelectSize::Normal => SelectModeChoice::Normal,
        SelectSize::FixedRatio { width, height } => {
            options.set_select_ratio_width(width.to_string().into());
            options.set_select_ratio_height(height.to_string().into());
            SelectModeChoice::FixedRatio
        }
        SelectSize::FixedSize { width, height } => {
            options.set_select_size_width(width.to_string().into());
            options.set_select_size_height(height.to_string().into());
            SelectModeChoice::FixedSize
        }
    });
    let flood = settings.flood;
    options.set_flood_fill(fill_index(flood.fill));
    options.set_flood_mode(match flood.mode {
        FloodMode::Contiguous => FloodModeChoice::Contiguous,
        FloodMode::Global => FloodModeChoice::Global,
    });
    options.set_flood_sampling(match flood.sampling {
        FloodSampling::Layer => FloodSamplingChoice::Layer,
        FloodSampling::Image => FloodSamplingChoice::Image,
    });
    // Tolerance exposes only construction and equality over the 101 percentages.
    if let Some(percent) = (0..=100).find(|&n| Tolerance::new(n).ok() == Some(flood.tolerance)) {
        options.set_flood_tolerance(i32::from(percent));
    }
    refresh_gradient(&options, settings.gradient);
    let picker = settings.picker;
    options.set_picker_sampling(if ui.get_picker_screen_sampling() {
        PickerSamplingChoice::Screen
    } else {
        sampling_choice(picker.sampling)
    });
    options.set_picker_size(size_choice(picker.size));
    options.set_picker_after_click(after_choice(picker.after_click));
}

/// Write new context-bar choices through the workspace update boundary.
pub(super) fn bind(ui: &AppWindow, state: SharedController) {
    let options = ui.global::<ToolOptionsState>();
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_shape_kind(move |value| {
        update_workspace(&weak, &controller, |w| w.set_shape_kind(shape(value)));
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_cycle_shape_kind(move |reverse| {
        update_workspace(&weak, &controller, |w| w.cycle_shape_kind(reverse));
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_edit_corner_radius(move |text| {
        update_workspace(&weak, &controller, |w| {
            let radius = text
                .trim()
                .parse::<f64>()
                .map_err(|_| ControllerError::InvalidInput)?;
            w.set_corner_radius(radius)
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_picker_sampling(move |value| {
        if let Some(ui) = weak.upgrade() {
            ui.set_picker_screen_sampling(value == PickerSamplingChoice::Screen);
        }
        update_workspace(&weak, &controller, |w| {
            let s = w.settings();
            w.set_settings(ToolSettings {
                picker: PickerSettings {
                    sampling: sampling(value),
                    ..s.picker
                },
                ..s
            })
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_picker_size(move |value| {
        update_workspace(&weak, &controller, |w| {
            let s = w.settings();
            w.set_settings(ToolSettings {
                picker: PickerSettings {
                    size: size(value),
                    ..s.picker
                },
                ..s
            })
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_pixel_resampling(move |index| {
        update_workspace(&weak, &controller, |w| {
            let index = usize::try_from(index).map_err(|_| ControllerError::InvalidInput)?;
            let pixel_resampling = *PIXEL_RESAMPLING
                .get(index)
                .ok_or(ControllerError::InvalidInput)?;
            w.set_settings(ToolSettings {
                pixel_resampling,
                ..w.settings()
            })
        });
    });
    bind_select(ui, state.clone());
    bind_flood(ui, state.clone());
    bind_gradient(ui, state.clone());
    bind_brush(ui, state.clone());
    let weak = ui.as_weak();
    options.on_select_picker_after_click(move |value| {
        update_workspace(&weak, &state, |w| {
            let s = w.settings();
            w.set_settings(ToolSettings {
                picker: PickerSettings {
                    after_click: after(value),
                    ..s.picker
                },
                ..s
            })
        });
    });
}

fn bind_select(ui: &AppWindow, state: SharedController) {
    let weak = ui.as_weak();
    ui.global::<ToolOptionsState>()
        .on_edit_select(move |mode, width, height| {
            update_workspace(&weak, &state, |w| {
                let size = match mode {
                    SelectModeChoice::Normal => SelectSize::Normal,
                    SelectModeChoice::FixedRatio => SelectSize::FixedRatio {
                        width: parse_dimension(&width)?,
                        height: parse_dimension(&height)?,
                    },
                    SelectModeChoice::FixedSize => SelectSize::FixedSize {
                        width: parse_dimension(&width)?,
                        height: parse_dimension(&height)?,
                    },
                };
                w.set_settings(ToolSettings {
                    select: SelectSettings::new(size)?,
                    ..w.settings()
                })
            });
        });
}

fn parse_dimension<T: std::str::FromStr>(text: &str) -> Result<T, ControllerError> {
    text.trim()
        .parse()
        .map_err(|_| ControllerError::InvalidInput)
}

fn fill_index(pattern: FillPattern) -> i32 {
    FILLS
        .iter()
        .position(|&fill| fill == pattern)
        .and_then(|index| i32::try_from(index).ok())
        .unwrap_or(0)
}

fn fill_pattern(value: i32) -> Result<FillPattern, ControllerError> {
    let index = usize::try_from(value).map_err(|_| ControllerError::InvalidInput)?;
    FILLS
        .get(index)
        .copied()
        .ok_or(ControllerError::InvalidInput)
}

fn bind_flood(ui: &AppWindow, state: SharedController) {
    let options = ui.global::<ToolOptionsState>();
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_flood_mode(move |value| {
        update_workspace(&weak, &controller, |w| {
            let mut settings = w.settings();
            settings.flood.mode = match value {
                FloodModeChoice::Contiguous => FloodMode::Contiguous,
                FloodModeChoice::Global => FloodMode::Global,
            };
            w.set_settings(settings)
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_flood_sampling(move |value| {
        update_workspace(&weak, &controller, |w| {
            let mut settings = w.settings();
            settings.flood.sampling = match value {
                FloodSamplingChoice::Layer => FloodSampling::Layer,
                FloodSamplingChoice::Image => FloodSampling::Image,
            };
            w.set_settings(settings)
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_flood_fill(move |value| {
        update_workspace(&weak, &controller, |w| {
            let fill = fill_pattern(value)?;
            let settings = w.settings();
            w.set_settings(ToolSettings {
                flood: FloodSettings {
                    fill,
                    ..settings.flood
                },
                ..settings
            })
        });
    });
    let weak = ui.as_weak();
    options.on_edit_flood_tolerance(move |value| {
        update_workspace(&weak, &state, |w| {
            let mut settings = w.settings();
            let percent = u8::try_from(value).map_err(|_| ControllerError::InvalidInput)?;
            settings.flood.tolerance = Tolerance::new(percent).map_err(ControllerError::from)?;
            w.set_settings(settings)
        });
    });
}

fn refresh_gradient(options: &ToolOptionsState<'_>, gradient: GradientSettings) {
    options.set_gradient_kind(match gradient.kind {
        GradientKind::Linear => GradientKindChoice::Linear,
        GradientKind::LinearReflected => GradientKindChoice::LinearReflected,
        GradientKind::Diamond => GradientKindChoice::Diamond,
        GradientKind::Radial => GradientKindChoice::Radial,
        GradientKind::Conical => GradientKindChoice::Conical,
        GradientKind::SpiralClockwise => GradientKindChoice::SpiralClockwise,
        GradientKind::SpiralAnticlockwise => GradientKindChoice::SpiralAnticlockwise,
    });
    options.set_gradient_mode(match gradient.mode {
        GradientMode::Color => GradientModeChoice::Color,
        GradientMode::Transparency => GradientModeChoice::Transparency,
    });
    options.set_gradient_repeat(match gradient.repeat {
        GradientRepeat::None => GradientRepeatChoice::None,
        GradientRepeat::Wrapped => GradientRepeatChoice::Wrapped,
        GradientRepeat::Reflected => GradientRepeatChoice::Reflected,
    });
}

fn bind_gradient(ui: &AppWindow, state: SharedController) {
    let options = ui.global::<ToolOptionsState>();
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_gradient_kind(move |value| {
        update_workspace(&weak, &controller, |w| {
            let settings = w.settings();
            let kind = match value {
                GradientKindChoice::Linear => GradientKind::Linear,
                GradientKindChoice::LinearReflected => GradientKind::LinearReflected,
                GradientKindChoice::Diamond => GradientKind::Diamond,
                GradientKindChoice::Radial => GradientKind::Radial,
                GradientKindChoice::Conical => GradientKind::Conical,
                GradientKindChoice::SpiralClockwise => GradientKind::SpiralClockwise,
                GradientKindChoice::SpiralAnticlockwise => GradientKind::SpiralAnticlockwise,
            };
            w.set_settings(ToolSettings {
                gradient: GradientSettings {
                    kind,
                    ..settings.gradient
                },
                ..settings
            })
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_gradient_mode(move |value| {
        update_workspace(&weak, &controller, |w| {
            let settings = w.settings();
            let mode = match value {
                GradientModeChoice::Color => GradientMode::Color,
                GradientModeChoice::Transparency => GradientMode::Transparency,
            };
            w.set_settings(ToolSettings {
                gradient: GradientSettings {
                    mode,
                    ..settings.gradient
                },
                ..settings
            })
        });
    });
    let (weak, controller) = (ui.as_weak(), state);
    options.on_select_gradient_repeat(move |value| {
        update_workspace(&weak, &controller, |w| {
            let settings = w.settings();
            let repeat = match value {
                GradientRepeatChoice::None => GradientRepeat::None,
                GradientRepeatChoice::Wrapped => GradientRepeat::Wrapped,
                GradientRepeatChoice::Reflected => GradientRepeat::Reflected,
            };
            w.set_settings(ToolSettings {
                gradient: GradientSettings {
                    repeat,
                    ..settings.gradient
                },
                ..settings
            })
        });
    });
}

fn bind_brush(ui: &AppWindow, state: SharedController) {
    let options = ui.global::<ToolOptionsState>();
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_edit_brush_hardness(move |value| {
        update_workspace(&weak, &controller, |w| {
            let value = u8::try_from(value).map_err(|_| ControllerError::InvalidInput)?;
            w.edit_tool(|c| c.set_brush_hardness(value))
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_edit_brush_spacing(move |value| {
        update_workspace(&weak, &controller, |w| {
            let value = u16::try_from(value).map_err(|_| ControllerError::InvalidInput)?;
            w.edit_tool(|c| c.set_brush_spacing(value))
        });
    });
    let (weak, controller) = (ui.as_weak(), state.clone());
    options.on_select_brush_fill(move |value| {
        update_workspace(&weak, &controller, |w| {
            let fill = fill_pattern(value)?;
            w.edit_tool(|c| {
                c.set_brush_fill(fill);
                Ok(())
            })
        });
    });
    let weak = ui.as_weak();
    options.on_toggle_brush_smoothing(move |value| {
        update_workspace(&weak, &state, |w| {
            w.edit_tool(|c| {
                c.set_path_smoothing(value);
                Ok(())
            })
        });
    });
}

fn shape(value: ShapeKindChoice) -> ShapeKind {
    match value {
        ShapeKindChoice::Rectangle => ShapeKind::Rectangle,
        ShapeKindChoice::RoundedRectangle => ShapeKind::RoundedRectangle,
        ShapeKindChoice::Ellipse => ShapeKind::Ellipse,
        ShapeKindChoice::Diamond => ShapeKind::Diamond,
        ShapeKindChoice::Trapezoid => ShapeKind::Trapezoid,
        ShapeKindChoice::Parallelogram => ShapeKind::Parallelogram,
        ShapeKindChoice::Triangle => ShapeKind::Triangle,
        ShapeKindChoice::RightTriangle => ShapeKind::RightTriangle,
        ShapeKindChoice::Pentagon => ShapeKind::Pentagon,
        ShapeKindChoice::Hexagon => ShapeKind::Hexagon,
        ShapeKindChoice::Heptagon => ShapeKind::Heptagon,
        ShapeKindChoice::Octagon => ShapeKind::Octagon,
        ShapeKindChoice::ThreePointStar => ShapeKind::ThreePointStar,
        ShapeKindChoice::FourPointStar => ShapeKind::FourPointStar,
        ShapeKindChoice::FivePointStar => ShapeKind::FivePointStar,
        ShapeKindChoice::SixPointStar => ShapeKind::SixPointStar,
        ShapeKindChoice::Arrow => ShapeKind::Arrow,
        ShapeKindChoice::NotchedArrow => ShapeKind::NotchedArrow,
        ShapeKindChoice::PentagonArrow => ShapeKind::PentagonArrow,
        ShapeKindChoice::ChevronArrow => ShapeKind::ChevronArrow,
    }
}
fn shape_choice(value: ShapeKind) -> ShapeKindChoice {
    match value {
        ShapeKind::Rectangle => ShapeKindChoice::Rectangle,
        ShapeKind::RoundedRectangle => ShapeKindChoice::RoundedRectangle,
        ShapeKind::Ellipse => ShapeKindChoice::Ellipse,
        ShapeKind::Diamond => ShapeKindChoice::Diamond,
        ShapeKind::Trapezoid => ShapeKindChoice::Trapezoid,
        ShapeKind::Parallelogram => ShapeKindChoice::Parallelogram,
        ShapeKind::Triangle => ShapeKindChoice::Triangle,
        ShapeKind::RightTriangle => ShapeKindChoice::RightTriangle,
        ShapeKind::Pentagon => ShapeKindChoice::Pentagon,
        ShapeKind::Hexagon => ShapeKindChoice::Hexagon,
        ShapeKind::Heptagon => ShapeKindChoice::Heptagon,
        ShapeKind::Octagon => ShapeKindChoice::Octagon,
        ShapeKind::ThreePointStar => ShapeKindChoice::ThreePointStar,
        ShapeKind::FourPointStar => ShapeKindChoice::FourPointStar,
        ShapeKind::FivePointStar => ShapeKindChoice::FivePointStar,
        ShapeKind::SixPointStar => ShapeKindChoice::SixPointStar,
        ShapeKind::Arrow => ShapeKindChoice::Arrow,
        ShapeKind::NotchedArrow => ShapeKindChoice::NotchedArrow,
        ShapeKind::PentagonArrow => ShapeKindChoice::PentagonArrow,
        ShapeKind::ChevronArrow => ShapeKindChoice::ChevronArrow,
    }
}
fn sampling(value: PickerSamplingChoice) -> PickerSampling {
    match value {
        PickerSamplingChoice::Layer => PickerSampling::Layer,
        PickerSamplingChoice::Image | PickerSamplingChoice::Screen => PickerSampling::Image,
    }
}
fn sampling_choice(value: PickerSampling) -> PickerSamplingChoice {
    match value {
        PickerSampling::Layer => PickerSamplingChoice::Layer,
        PickerSampling::Image => PickerSamplingChoice::Image,
    }
}
fn size(value: PickerSizeChoice) -> SampleSize {
    match value {
        PickerSizeChoice::Single => SampleSize::Single,
        PickerSizeChoice::Square3 => SampleSize::Square3,
        PickerSizeChoice::Square5 => SampleSize::Square5,
        PickerSizeChoice::Square11 => SampleSize::Square11,
        PickerSizeChoice::Square31 => SampleSize::Square31,
        PickerSizeChoice::Square51 => SampleSize::Square51,
    }
}
fn size_choice(value: SampleSize) -> PickerSizeChoice {
    match value {
        SampleSize::Single => PickerSizeChoice::Single,
        SampleSize::Square3 => PickerSizeChoice::Square3,
        SampleSize::Square5 => PickerSizeChoice::Square5,
        SampleSize::Square11 => PickerSizeChoice::Square11,
        SampleSize::Square31 => PickerSizeChoice::Square31,
        SampleSize::Square51 => PickerSizeChoice::Square51,
    }
}
fn after(value: PickerAfterClickChoice) -> AfterClick {
    match value {
        PickerAfterClickChoice::DoNotSwitch => AfterClick::DoNotSwitch,
        PickerAfterClickChoice::PreviousTool => AfterClick::PreviousTool,
        PickerAfterClickChoice::SwitchToPencil => AfterClick::SwitchToPencil,
    }
}
fn after_choice(value: AfterClick) -> PickerAfterClickChoice {
    match value {
        AfterClick::DoNotSwitch => PickerAfterClickChoice::DoNotSwitch,
        AfterClick::PreviousTool => PickerAfterClickChoice::PreviousTool,
        AfterClick::SwitchToPencil => PickerAfterClickChoice::SwitchToPencil,
    }
}
