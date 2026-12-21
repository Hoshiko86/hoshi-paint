//! Slint desktop adapter around the UI-independent controller (ADR 0006).

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss
    )
)]

use hoshi_controller::{Controller, ControllerError, ShapeMode, ToolId, ZoomStep, convert};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};
use tool_keys::{tool_for, tool_key};
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod color_library;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod color_wheel;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod colors;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
pub mod documents;
mod error_text;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
pub mod files;
mod floating_hosts;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod history;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod image_settings;
mod input;
#[cfg(not(feature = "test-support"))]
mod key_position;
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod key_position;
mod layer_properties;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod layers;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod layout;
mod localization;
pub mod palette_store;
mod panel_hosts;
#[cfg_attr(
    all(not(test), any(target_os = "windows", target_os = "macos")),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
#[cfg_attr(
    all(not(test), target_os = "windows"),
    expect(
        clippy::cast_possible_wrap,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod panel_windows;
mod platform;
mod resources;
/// Native screen sampling (public so every platform build sees its full error type).
#[cfg_attr(
    all(
        not(test),
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ),
    expect(
        clippy::cast_possible_truncation,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
#[cfg_attr(
    all(not(test), any(target_os = "linux", target_os = "macos")),
    expect(
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
pub mod screen_pick;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod selection_overlay;
mod shape_bounds;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod shape_rendering;
mod shortcuts;
mod snap;
mod theme;
mod tool_keys;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod tool_options;
mod tools_panel;
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "cast ratchet: fixed module by module (CLEAN-7 follow-ups)"
    )
)]
mod view_model;
pub(crate) use view_model::refresh;
pub mod workspace;

// Slint emits its own assertions and invariant checks into OUT_DIR.
#[cfg_attr(
    not(test),
    expect(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "generated Slint code"
    )
)]
mod generated_ui {
    slint::include_modules!();
}
pub use generated_ui::*;

pub type SharedController = Rc<RefCell<workspace::Workspace>>;

/// The user-facing message for a workspace error in the system locale.
pub fn describe_error(error: &workspace::WorkspaceError) -> String {
    let text = localization::Localizer::new(&localization::system_selection());
    error_text::workspace(&text, error)
}

/// The user-facing message for a workspace error in the first supported
/// locale of `preferred` (BCP 47 tags such as `"es-ES"`), falling back to en-US.
pub fn describe_error_in(error: &workspace::WorkspaceError, preferred: &[&str]) -> String {
    let text =
        localization::Localizer::new(&localization::select_preferred(preferred.iter().copied()));
    error_text::workspace(&text, error)
}

/// Command-line help in the system locale.
pub fn usage_text() -> String {
    localization::Localizer::new(&localization::system_selection())
        .text("cli_usage")
        .to_owned()
}

pub fn refresh_workspace(ui: &AppWindow, state: &SharedController) {
    refresh(ui, &state.borrow());
}

struct CanvasPixels(slint::SharedPixelBuffer<slint::Rgba8Pixel>);

impl hoshi_controller::PreviewBuffer for CanvasPixels {
    fn with_size(width: u32, height: u32) -> Self {
        Self(slint::SharedPixelBuffer::new(width, height))
    }

    fn rgba_mut(&mut self) -> &mut [u8] {
        self.0.make_mut_bytes()
    }
}

fn render_canvas(ui: &AppWindow, controller: Option<&Controller>) {
    selection_overlay::refresh(ui, controller);
    let Some(controller) = controller else {
        ui.set_canvas_image(slint::Image::default());
        return;
    };
    let document = controller.document();
    let large = u64::from(document.width()) * u64::from(document.height()) > 1_048_576;
    ui.set_viewport_preview(large);
    let pixels = if large {
        controller.cached_viewport_into::<CanvasPixels>(
            convert::saturating_u32(f64::from(ui.get_canvas_width().ceil().max(1.))),
            convert::saturating_u32(f64::from(ui.get_canvas_height().ceil().max(1.))),
            f64::from(ui.window().scale_factor()),
        )
    } else {
        controller.cached_document_into::<CanvasPixels>()
    };
    ui.set_canvas_image(slint::Image::from_rgba8(pixels.0));
}
fn bind_rendering(ui: &AppWindow, state: SharedController) {
    let weak = ui.as_weak();
    let center_state = state.clone();
    ui.on_initialize_canvas_view(move || {
        let weak = weak.clone();
        let center_state = center_state.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade()
                && ui.window().is_visible()
                && let Ok(mut state) = center_state.try_borrow_mut()
                && let Some(controller) = state.active_mut()
            {
                let _ = controller.center_viewport(
                    f64::from(ui.get_canvas_width()),
                    f64::from(ui.get_canvas_height()),
                );
                refresh(&ui, &state);
            }
        });
    });
    let weak = ui.as_weak();
    let fit_state = state.clone();
    ui.on_fit_canvas(move || {
        if let Some(ui) = weak.upgrade()
            && !ui.get_modal_visible()
            && let Ok(mut state) = fit_state.try_borrow_mut()
            && let Some(controller) = state.active_mut()
        {
            let result = controller.fit_viewport(
                f64::from(ui.get_canvas_width()),
                f64::from(ui.get_canvas_height()),
            );
            refresh(&ui, &state);
            if let Err(error) = result {
                ui.set_status(error_text::controller(state.text(), &error).into());
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_render_viewport(move || {
        if let Some(ui) = weak.upgrade()
            && let Ok(state) = state.try_borrow()
        {
            render_canvas(&ui, state.active());
        }
    });
}

fn update(
    ui: &slint::Weak<AppWindow>,
    controller: &SharedController,
    action: impl FnOnce(&mut Controller) -> Result<(), ControllerError>,
) {
    if let Some(ui) = ui.upgrade() {
        if ui.get_modal_visible() {
            return;
        }
        let (result, message) = {
            let mut controller = controller.borrow_mut();
            let result = controller.active_mut().map_or(Ok(()), action);
            refresh(&ui, &controller);
            // Errors carry no user copy; the locale catalogs supply it (#86).
            let message = result
                .as_ref()
                .err()
                .map(|error| error_text::controller(controller.text(), error));
            (result, message)
        };
        if let (Err(error), Some(message)) = (result, message) {
            if matches!(
                error,
                ControllerError::Core(
                    hoshi_core::Error::HistoryIo | hoshi_core::Error::HistoryCorrupt
                )
            ) {
                panel_hosts::close_adjustment_panels(&ui);
                ui.set_file_error(message.as_str().into());
            }
            ui.set_status(message.into());
        }
    }
}

fn update_workspace(
    ui: &slint::Weak<AppWindow>,
    controller: &SharedController,
    action: impl FnOnce(&mut workspace::Workspace) -> Result<(), workspace::WorkspaceError>,
) {
    if let Some(ui) = ui.upgrade() {
        if ui.get_modal_visible() {
            return;
        }
        let error = {
            let mut state = controller.borrow_mut();
            let result = action(&mut state);
            refresh(&ui, &state);
            result.err().map(|error| {
                let message = error_text::workspace(state.text(), &error);
                (error, message)
            })
        };
        if let Some((error, message)) = error {
            if matches!(
                error,
                workspace::WorkspaceError::Controller(ControllerError::Core(
                    hoshi_core::Error::HistoryIo | hoshi_core::Error::HistoryCorrupt
                ))
            ) {
                panel_hosts::close_adjustment_panels(&ui);
                ui.set_file_error(message.as_str().into());
            }
            ui.set_status(message.into());
        }
    }
}

pub fn create_app() -> Result<(AppWindow, SharedController), slint::PlatformError> {
    let (ui, controller, _) = create_app_with_colors()?;
    ui.set_in_window_panels(panel_windows::FLOATING == panel_windows::FloatingMode::InWindow);
    Ok((ui, controller))
}

pub fn create_app_with_colors()
-> Result<(AppWindow, SharedController, Rc<ColorPickerWindow>), slint::PlatformError> {
    let (ui, controller, colors, _) = create_app_with_panels()?;
    Ok((ui, controller, colors))
}

/// Handles to the main window and its reusable adjustment-panel hosts.
pub struct AppPanels {
    pub ui: AppWindow,
    pub controller: SharedController,
    pub colors: Rc<ColorPickerWindow>,
    pub history: Rc<HistoryWindow>,
    /// Shared floating Layers host.
    pub layers: Rc<LayersWindow>,
    /// The floating host for the shared Tools panel.
    pub tools: Rc<ToolsWindow>,
}
pub fn create_app_with_dialogs(
    dialogs: Rc<dyn documents::FileDialogs>,
) -> Result<(AppWindow, SharedController), slint::PlatformError> {
    let app = create_panels(Some(dialogs), None)?;
    Ok((app.ui, app.controller))
}
/// Creates the desktop and the shared Layers host for interaction tests.
pub fn create_app_with_layers()
-> Result<(AppWindow, SharedController, Rc<LayersWindow>), slint::PlatformError> {
    let app = create_panels(None, default_palette_root())?;
    Ok((app.ui, app.controller, app.layers))
}
pub fn create_app_with_all_panels() -> Result<AppPanels, slint::PlatformError> {
    create_panels(None, default_palette_root())
}
pub fn create_app_with_panels() -> Result<
    (
        AppWindow,
        SharedController,
        Rc<ColorPickerWindow>,
        Rc<HistoryWindow>,
    ),
    slint::PlatformError,
> {
    let app = create_panels(None, default_palette_root())?;
    Ok((app.ui, app.controller, app.colors, app.history))
}
pub fn create_app_with_palette_root(
    root: Option<std::path::PathBuf>,
) -> Result<AppPanels, slint::PlatformError> {
    create_panels(None, root)
}
/// Enables layout persistence before showing the app. A missing root disables it.
pub fn enable_layout_persistence(ui: &AppWindow, root: Option<std::path::PathBuf>) {
    layout::enable(ui, root);
}

/// Returns the settings folder used by the desktop executable.
pub fn config_root() -> Option<std::path::PathBuf> {
    documents::config_root()
}

fn default_palette_root() -> Option<std::path::PathBuf> {
    documents::recent_store_path().and_then(|path| path.parent().map(std::path::Path::to_path_buf))
}
fn create_panels(
    dialogs: Option<Rc<dyn documents::FileDialogs>>,
    palette_root: Option<std::path::PathBuf>,
) -> Result<AppPanels, slint::PlatformError> {
    resources::initialize();
    let ui = AppWindow::new()?;
    let scheme = theme::system_scheme(&ui);
    let locale = localization::system_selection();
    let text = localization::Localizer::new(&locale);
    localization::apply(&ui, &text);
    history::install(&ui, &text);
    layers::install(&ui);
    tools_panel::install(&ui);
    let recent_store = if dialogs.is_some() {
        None
    } else {
        documents::recent_store_path()
    };
    let controller = Rc::new(RefCell::new(workspace::Workspace::with_recent_store(
        recent_store,
    )));
    controller.borrow_mut().set_text(text.clone());
    image_settings::bind(&ui, controller.clone(), &text);
    selection_overlay::bind(&ui, controller.clone());
    bind_rendering(&ui, controller.clone());
    floating_hosts::bind(&ui);
    shortcuts::bind(&ui, controller.clone());
    refresh(&ui, &controller.borrow());
    input::bind(&ui, controller.clone());
    shape_rendering::bind(&ui, controller.clone());
    tool_options::bind(&ui, controller.clone());
    shape_bounds::bind(&ui, controller.clone());
    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_choose_tool(move |tool| {
        if let Some(tool) = ToolId::from_key(tool.as_str()).and_then(tool_for) {
            update(&weak, &state, |c| c.set_tool(tool));
        }
    });
    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_edit_brush_width(move |width| {
        let width = width.to_string().parse::<f64>().unwrap_or(f64::NAN);
        update_workspace(&weak, &state, |w| w.edit_tool(|c| c.set_brush_width(width)));
    });
    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_choose_color(move |color| {
        update(&weak, &state, |c| {
            c.set_selected_color(match color {
                1 => hoshi_controller::Color::rgba(232, 104, 92, 255),
                2 => hoshi_controller::Color::rgba(54, 167, 140, 255),
                _ => hoshi_controller::Color::rgba(72, 136, 240, 255),
            })
        })
    });
    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_rename(move |name| update(&weak, &state, |c| c.rename_layer(&name)));
    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_select_shape_mode(move |mode| {
        let mode = match mode {
            1 => ShapeMode::Outline,
            2 => ShapeMode::Both,
            _ => ShapeMode::Fill,
        };
        update_workspace(&weak, &state, |w| w.edit_tool(|c| c.set_shape_mode(mode)));
    });

    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_zoom_step(move |x, y, zoom_in| {
        let direction = if zoom_in { ZoomStep::In } else { ZoomStep::Out };
        update(&weak, &state, |c| {
            c.zoom_step_at(x.into(), y.into(), direction)
        })
    });
    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_zoom_at(move |x, y, delta| {
        update(&weak, &state, |c| {
            c.zoom_at(x.into(), y.into(), 1.2_f64.powf(delta.into()))
        })
    });
    let (weak, state) = (ui.as_weak(), controller.clone());
    ui.on_action(move |action| {
        let canvas_size = weak.upgrade().map(|ui| {
            (
                f64::from(ui.get_canvas_width()),
                f64::from(ui.get_canvas_height()),
            )
        });
        update(&weak, &state, |c| match action {
            0 => c.undo().map(|_| ()),
            1 => c.redo().map(|_| ()),
            2 => c.commit().map(|_| ()),
            3 => {
                c.cancel();
                Ok(())
            }
            4 => {
                c.reset_view();
                canvas_size.map_or(Ok(()), |(width, height)| c.center_viewport(width, height))
            }
            5 => c.nudge_shape(-1, 0),
            6 => c.nudge_shape(1, 0),
            7 => c.nudge_shape(0, -1),
            8 => c.nudge_shape(0, 1),
            9 | 10 => {
                let s = c
                    .document()
                    .active_shape()
                    .ok_or(ControllerError::NoActiveShape)?;
                let size = |n: u32| {
                    if action == 9 {
                        n.saturating_sub(8).max(1)
                    } else {
                        n.saturating_add(8)
                    }
                };
                c.set_shape_bounds(s.x, s.y, size(s.width), size(s.height))
            }
            _ => Ok(()),
        })
    });
    let picker = colors::bind_picker(&ui, controller.clone(), palette_root, &text)?;
    localization::apply_colors(&picker, &text);
    let history = history::bind_window(&ui, controller.clone(), &text)?;
    layers::bind(&ui, controller.clone(), &text);
    let layers = layers::bind_window(&ui, &text)?;
    let tools = tools_panel::bind_window(&ui, &text)?;
    panel_windows::bind_alpha(&ui, &picker, &history, &layers, &tools);
    layer_properties::bind(&ui, controller.clone(), &layers);
    if let Ok(theme) = theme::builtin(scheme) {
        theme::apply(&theme, &ui, &history, &picker, &layers, &tools);
    }
    documents::bind(&ui, controller.clone(), dialogs, text);
    picker.on_shortcut(shortcuts::forward(ui.as_weak()));
    history.on_shortcut(shortcuts::forward(ui.as_weak()));
    layers.on_shortcut(shortcuts::forward(ui.as_weak()));
    panel_hosts::bind(&ui);
    Ok(AppPanels {
        ui,
        controller,
        colors: picker,
        history,
        layers,
        tools,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoshi_controller::Tool;

    #[test]
    fn toolbar_settings_without_tabs_are_inherited_by_new_documents() {
        i_slint_backend_testing::init_no_event_loop();
        let app = create_app_with_palette_root(None).unwrap();
        let ui = &app.ui;
        let state = &app.controller;
        let id = state.borrow().active_id().unwrap();
        ui.invoke_close_document(convert::saturating_i32(f64::from(id)));
        assert!(!ui.get_has_document());

        ui.invoke_edit_brush_hardness(40);
        ui.invoke_select_line_style(1);
        ui.invoke_select_picker_size(PickerSizeChoice::Square5);
        assert_eq!(ui.get_brush_hardness(), 40);
        assert_eq!(ui.get_line_style(), 1);
        assert_eq!(ui.get_picker_size(), PickerSizeChoice::Square5);

        ui.invoke_file_action(FileAction::New);
        ui.invoke_edit_image_setting(ImageField::Width, "4".into());
        ui.invoke_edit_image_setting(ImageField::Height, "4".into());
        ui.invoke_apply_image_settings();
        let workspace = state.borrow();
        let settings = workspace.active_tab().unwrap().controller.settings();
        assert_eq!(settings.brush.hardness.get(), 40);
        assert_eq!(settings.shape.line_style, hoshi_controller::LineStyle::Dash);
        assert_eq!(settings.picker.size, hoshi_controller::SampleSize::Square5);
    }

    #[test]
    fn document_actions_with_and_without_an_active_tab() {
        i_slint_backend_testing::init_no_event_loop();
        let app = create_app_with_palette_root(None).unwrap();
        let ui = &app.ui;
        let mut colors = app.controller.borrow().colors();
        colors.primary = hoshi_controller::Color::rgba(12, 34, 56, 255);
        app.controller.borrow_mut().set_colors(colors).unwrap();

        ui.invoke_rename("renamed".into());
        assert_eq!(ui.get_layer_name(), "renamed");
        assert!(ui.get_can_undo());
        ui.invoke_action(0);
        assert!(ui.get_can_redo());
        assert_ne!(ui.get_layer_name(), "renamed");

        let id = app.controller.borrow().active_id().unwrap();
        ui.invoke_close_document(convert::saturating_i32(f64::from(id)));
        let status = ui.get_status();
        let title = ui.get_document_title();
        let layer = ui.get_layer_name();
        let file_error = ui.get_file_error();
        assert_eq!(
            status,
            app.controller.borrow().text().text("status_no_image")
        );
        assert_eq!(title, "Hoshi Paint");
        ui.invoke_action(0);
        let mut called = false;
        update(&ui.as_weak(), &app.controller, |_| {
            called = true;
            Err(ControllerError::InvalidInput)
        });
        assert!(!called);
        ui.invoke_pointer_down(40., 50.);
        assert!(app.controller.borrow().active().is_none());
        assert!(!ui.get_has_document());
        assert!(!ui.get_can_undo());
        assert!(!ui.get_can_redo());
        assert!(!ui.get_can_flatten());
        assert!(!ui.get_has_shape());
        assert_eq!(ui.get_status(), status);
        assert_eq!(ui.get_document_title(), title);
        assert_eq!(ui.get_layer_name(), layer);
        assert_eq!(ui.get_file_error(), file_error);
        assert_eq!(
            ui.get_workspace_primary(),
            slint::Color::from_rgb_u8(12, 34, 56)
        );
    }

    #[test]
    fn unknown_and_unmapped_tool_keys_preserve_the_current_tool_and_drag() {
        slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
            i_slint_backend_testing::TestingBackendOptions {
                mock_time: true,
                threading: false,
                renderer_name: Some("software".into()),
            },
        )))
        .unwrap();
        let app = create_app_with_palette_root(None).unwrap();
        app.ui.invoke_choose_tool(ToolId::Paintbrush.key().into());
        assert_eq!(
            app.controller.borrow().active().unwrap().tool(),
            Tool::Brush
        );
        app.ui.invoke_pointer_down(40., 50.);
        assert!(app.controller.borrow().active().unwrap().is_dragging());
        for key in ["unknown-tool", "", ToolId::Zoom.key(), "screen-picker"] {
            app.ui.invoke_choose_tool(key.into());
            assert_eq!(
                app.controller.borrow().active().unwrap().tool(),
                Tool::Brush
            );
            assert_eq!(app.ui.get_selected_tool(), ToolId::Paintbrush.key());
            assert!(app.controller.borrow().active().unwrap().is_dragging());
        }
        app.ui.invoke_pointer_up(40., 50.);
    }
}
