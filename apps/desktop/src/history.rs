//! One history model is shared by the owned and in-window floating hosts.
use crate::{
    AppWindow, HistoryRow, HistoryWindow, SharedController, localization, update,
    workspace::Workspace,
};
use hoshi_core::HistoryLabel;
use slint::{ComponentHandle, Model, ModelNotify, ModelTracker};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// Only row labels are cached. Current/redo flags are computed for visible rows;
/// pointer motion does not walk the retained timeline or recreate its model.
#[derive(Default)]
struct TimelineRows {
    labels: Vec<HistoryLabel>,
    generation: u64,
    structure_generation: u64,
    position: usize,
}
struct HistoryModel {
    timelines: RefCell<HashMap<u32, TimelineRows>>,
    active: Cell<Option<u32>>,
    notify: ModelNotify,
    text: localization::Localizer,
}

/// Catalog key for each core history label (#111). The core holds no text.
fn label_key(label: HistoryLabel) -> &'static str {
    match label {
        HistoryLabel::OldestAvailableState => "history_oldest",
        HistoryLabel::AddLayer => "history_add_layer",
        HistoryLabel::DuplicateLayer => "history_duplicate_layer",
        HistoryLabel::DeleteLayer => "history_delete_layer",
        HistoryLabel::RenameLayer => "history_rename_layer",
        HistoryLabel::LayerProperties => "history_layer_properties",
        HistoryLabel::ReorderLayer => "history_reorder_layer",
        HistoryLabel::Rectangle => "history_rectangle",
        HistoryLabel::RoundedRectangle => "history_rounded_rectangle",
        HistoryLabel::Ellipse => "history_ellipse",
        HistoryLabel::Diamond => "history_diamond",
        HistoryLabel::Trapezoid => "history_trapezoid",
        HistoryLabel::Parallelogram => "history_parallelogram",
        HistoryLabel::Triangle => "history_triangle",
        HistoryLabel::RightTriangle => "history_right_triangle",
        HistoryLabel::Pentagon => "history_pentagon",
        HistoryLabel::Hexagon => "history_hexagon",
        HistoryLabel::Heptagon => "history_heptagon",
        HistoryLabel::Octagon => "history_octagon",
        HistoryLabel::ThreePointStar => "history_three_point_star",
        HistoryLabel::FourPointStar => "history_four_point_star",
        HistoryLabel::FivePointStar => "history_five_point_star",
        HistoryLabel::SixPointStar => "history_six_point_star",
        HistoryLabel::Arrow => "history_arrow",
        HistoryLabel::NotchedArrow => "history_notched_arrow",
        HistoryLabel::PentagonArrow => "history_pentagon_arrow",
        HistoryLabel::ChevronArrow => "history_chevron_arrow",
        HistoryLabel::Gradient => "history_gradient",
        HistoryLabel::LineCurve => "history_line_curve",
        HistoryLabel::Brush => "history_brush",
        HistoryLabel::Pencil => "history_pencil",
        HistoryLabel::CloneStamp => "history_clone_stamp",
        HistoryLabel::Eraser => "history_eraser",
        HistoryLabel::Resolution => "history_resolution",
        HistoryLabel::CanvasSize => "history_canvas_size",
        HistoryLabel::Resize => "history_resize",
        HistoryLabel::FlipHorizontal => "history_flip_horizontal",
        HistoryLabel::FlipVertical => "history_flip_vertical",
        HistoryLabel::RotateClockwise => "history_rotate_clockwise",
        HistoryLabel::RotateCounterClockwise => "history_rotate_counter_clockwise",
        HistoryLabel::Rotate180 => "history_rotate_180",
        HistoryLabel::FlipLayerHorizontal => "history_flip_layer_horizontal",
        HistoryLabel::FlipLayerVertical => "history_flip_layer_vertical",
        HistoryLabel::RotateLayer180 => "history_rotate_layer_180",
        HistoryLabel::Flatten => "history_flatten",
        HistoryLabel::FlattenForSave => "history_flatten_for_save",
        HistoryLabel::RectangleSelect => "history_rectangle_select",
        HistoryLabel::EllipseSelect => "history_ellipse_select",
        HistoryLabel::LassoSelect => "history_lasso_select",
        HistoryLabel::MagicWand => "history_magic_wand",
        HistoryLabel::PaintBucket => "history_paint_bucket",
        HistoryLabel::InvertAlpha => "history_invert_alpha",
        HistoryLabel::InvertColors => "history_invert_colors",
        HistoryLabel::Levels => "history_levels",
        HistoryLabel::Curves => "history_curves",
        HistoryLabel::Exposure => "history_exposure",
        HistoryLabel::HighlightsShadows => "history_highlights_shadows",
        HistoryLabel::TemperatureTint => "history_temperature_tint",
        HistoryLabel::Posterize => "history_posterize",
        HistoryLabel::Sepia => "history_sepia",
        HistoryLabel::BokehBlur => "history_bokeh_blur",
        HistoryLabel::Fragment => "history_fragment",
        HistoryLabel::GaussianBlur => "history_gaussian_blur",
        HistoryLabel::Median => "history_median",
        HistoryLabel::MotionBlur => "history_motion_blur",
        HistoryLabel::RadialBlur => "history_radial_blur",
        HistoryLabel::SketchBlur => "history_sketch_blur",
        HistoryLabel::SquareBlur => "history_square_blur",
        HistoryLabel::SurfaceBlur => "history_surface_blur",
        HistoryLabel::ZoomBlur => "history_zoom_blur",
        HistoryLabel::HueSaturation => "history_hue_saturation",
        HistoryLabel::Pixelate => "history_pixelate",
        HistoryLabel::AddNoise => "history_add_noise",
        HistoryLabel::ReduceNoise => "history_reduce_noise",
        HistoryLabel::Sharpen => "history_sharpen",
        HistoryLabel::Emboss => "history_emboss",
        HistoryLabel::Outline => "history_outline",
        HistoryLabel::Relief => "history_relief",
        HistoryLabel::AutoLevel => "history_auto_level",
        HistoryLabel::BlackAndWhite => "history_black_and_white",
        HistoryLabel::BrightnessContrast => "history_brightness_contrast",
        HistoryLabel::SelectAll => "history_select_all",
        HistoryLabel::DeselectAll => "history_deselect_all",
        HistoryLabel::InvertSelection => "history_invert_selection",
        HistoryLabel::EraseSelection => "history_erase_selection",
        HistoryLabel::FillSelection => "history_fill_selection",
        HistoryLabel::Cut => "history_cut",
        HistoryLabel::Paste => "history_paste",
        HistoryLabel::PasteIntoNewLayer => "history_paste_into_new_layer",
        HistoryLabel::PasteSelection => "history_paste_selection",
        HistoryLabel::ImportFromFile => "history_import_from_file",
        HistoryLabel::CropToSelection => "history_crop_to_selection",
        HistoryLabel::MovePixels => "history_move_pixels",
        HistoryLabel::MoveSelection => "history_move_selection",
        HistoryLabel::FinishPixels => "history_finish_pixels",
        HistoryLabel::MergeLayerDown => "history_merge_layer_down",
    }
}

impl HistoryModel {
    fn new(text: localization::Localizer) -> Self {
        Self {
            timelines: RefCell::default(),
            active: Cell::default(),
            notify: ModelNotify::default(),
            text,
        }
    }

    fn sync(&self, workspace: &Workspace) -> Result<(), ()> {
        let active = workspace.active_id();
        let mut changed = self.active.replace(active) != active;
        {
            let mut timelines = self.timelines.borrow_mut();
            timelines.retain(|id, _| workspace.tabs().iter().any(|tab| tab.id == *id));
            if let Some(tab) = workspace.active_tab() {
                let id = tab.id;
                let document = tab.controller.document();
                let length = document.history_len();
                let rows = timelines.entry(id).or_default();
                let generation = document.history_generation();
                let structure = document.history_structure_generation();
                let position = document.history_position();
                if rows.generation != generation
                    || rows.labels.len() != length
                    || rows.position != position
                    || rows.structure_generation != structure
                {
                    let rebuild =
                        rows.structure_generation != structure || rows.labels.len() > length;
                    let first = if rebuild { 0 } else { rows.labels.len() };
                    rows.labels
                        .try_reserve(length.saturating_sub(rows.labels.len()))
                        .map_err(|_| ())?;
                    if rebuild {
                        rows.labels.clear();
                    }
                    for index in first..length {
                        rows.labels
                            .push(document.history_step(index).ok_or(())?.label);
                    }
                    rows.generation = generation;
                    rows.structure_generation = structure;
                    rows.position = position;
                    changed = true;
                }
            }
        }
        if changed {
            self.notify.reset();
        }
        Ok(())
    }
}
impl Model for HistoryModel {
    type Data = HistoryRow;
    fn row_count(&self) -> usize {
        self.active
            .get()
            .and_then(|id| {
                self.timelines
                    .borrow()
                    .get(&id)
                    .map(|rows| rows.labels.len())
            })
            .unwrap_or(0)
    }
    fn row_data(&self, index: usize) -> Option<HistoryRow> {
        let active = self.active.get()?;
        let timelines = self.timelines.borrow();
        let rows = timelines.get(&active)?;
        Some(HistoryRow {
            label: self.text.text(label_key(*rows.labels.get(index)?)).into(),
            index: i32::try_from(index).ok()?,
            current: index == rows.position,
            redo: index > rows.position,
        })
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

// Both halves are exact in f64, so only the final addition rounds.
fn u64_f64(value: u64) -> f64 {
    let hi = u32::try_from(value >> 32).unwrap_or(u32::MAX);
    let lo = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    f64::from(hi) * 4_294_967_296.0 + f64::from(lo)
}

fn disk_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", u64_f64(bytes) / 1024.)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", u64_f64(bytes) / (1024. * 1024.))
    } else {
        format!("{:.2} GiB", u64_f64(bytes) / (1024. * 1024. * 1024.))
    }
}

/// Installs the shared history model with the window's locale. Call once,
/// before the first `refresh`.
pub(super) fn install(ui: &AppWindow, text: &localization::Localizer) {
    ui.set_history_rows(Rc::new(HistoryModel::new(text.clone())).into());
}

pub(super) fn refresh(ui: &AppWindow, workspace: &Workspace) {
    let old = ui.get_history_rows();
    let model;
    let rows = if let Some(rows) = old.as_any().downcast_ref::<HistoryModel>() {
        rows
    } else {
        // Only reached if `install` was skipped; use the system locale.
        model = Rc::new(HistoryModel::new(localization::Localizer::new(
            &localization::system_selection(),
        )));
        ui.set_history_rows(model.clone().into());
        model.as_ref()
    };
    let text = &rows.text;
    if rows.sync(workspace).is_err() {
        rows.active.set(None);
        rows.notify.reset();
        ui.set_history_can_jump(false);
        ui.set_history_position(0);
        ui.set_history_status(text.text("history_status_no_memory").into());
        ui.invoke_sync_history();
        return;
    }
    let Some(active) = workspace.active() else {
        ui.set_history_can_jump(false);
        ui.set_history_position(0);
        ui.set_history_status(text.text("history_status_no_image").into());
        ui.invoke_sync_history();
        return;
    };
    let document = active.document();
    let live_edit = document.active_shape().is_some()
        || document.active_line().is_some()
        || document.active_gradient().is_some();
    ui.set_history_can_jump(!live_edit);
    ui.set_history_position(i32::try_from(document.history_position()).unwrap_or(i32::MAX));
    let hint = text.text(if live_edit {
        "history_status_commit_first"
    } else {
        "history_status_select_step"
    });
    ui.set_history_status({
        let (undo, redo) = (
            document.undo_len().to_string(),
            document.redo_len().to_string(),
        );
        let size = disk_size(document.history_storage_bytes());
        text.format(
            if document.history_cleanup_pending() {
                "history_status_cleanup"
            } else {
                "history_status"
            },
            &[
                ("undo", &undo),
                ("redo", &redo),
                ("size", &size),
                ("hint", hint),
            ],
        )
        .into()
    });
    ui.invoke_sync_history();
}

fn sync(ui: &AppWindow, window: &HistoryWindow) {
    window.set_rows(ui.get_history_rows());
    window.set_current_index(ui.get_history_position());
    window.set_can_jump(ui.get_history_can_jump());
    window.set_status_text(ui.get_history_status());
    window.set_can_undo(ui.get_can_undo() || ui.get_has_shape());
    window.set_can_redo(ui.get_can_redo() && !ui.get_has_shape());
    window.set_has_shape(ui.get_has_shape());
}

pub(super) fn bind_window(
    ui: &AppWindow,
    controller: SharedController,
    text: &localization::Localizer,
) -> Result<Rc<HistoryWindow>, slint::PlatformError> {
    let window = Rc::new(HistoryWindow::new()?);
    crate::panel_windows::bind_chrome!(window);
    localization::apply_history(window.as_ref(), text);
    sync(ui, &window);
    let (main, history) = (ui.as_weak(), window.as_weak());
    ui.on_sync_history(move || {
        if let (Some(ui), Some(window)) = (main.upgrade(), history.upgrade()) {
            sync(&ui, &window);
        }
    });
    let (main, history) = (ui.as_weak(), window.clone());
    let state = controller.clone();
    ui.on_show_history(move || {
        if let Some(ui) = main.upgrade() {
            if ui.get_modal_visible() {
                return;
            }
            update(&main, &state, |c| {
                c.pointer_up()?;
                c.set_aspect_lock(false)
            });
            ui.set_history_visible(true);
            if !ui.get_in_window_panels() {
                let _ = history.show();
                crate::panel_windows::attach(history.window(), ui.window());
            }
        }
    });
    let (main, history) = (ui.as_weak(), window.as_weak());
    ui.on_close_history(move || {
        if let Some(ui) = main.upgrade() {
            ui.set_history_visible(false);
        }
        if let Some(window) = history.upgrade() {
            let _ = window.hide();
        }
    });
    let main = ui.as_weak();
    window.on_close_panel(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_history();
        }
    });
    let main = ui.as_weak();
    window.window().on_close_requested(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_history();
        }
        slint::CloseRequestResponse::HideWindow
    });
    let (main, state) = (ui.as_weak(), controller);
    ui.on_history_jump(move |index| {
        if let Ok(index) = usize::try_from(index) {
            update(&main, &state, |c| c.go_to_history_step(index).map(|_| ()));
        }
    });
    let main = ui.as_weak();
    window.on_jump(move |index| {
        if let Some(ui) = main.upgrade() {
            ui.invoke_history_jump(index);
        }
    });
    let main = ui.as_weak();
    ui.on_history_undo(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_action(0);
        }
    });
    let main = ui.as_weak();
    ui.on_history_redo(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_action(1);
        }
    });
    let main = ui.as_weak();
    window.on_undo(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_action(0);
        }
    });
    let main = ui.as_weak();
    window.on_redo(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_action(1);
        }
    });
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::label_key;
    use crate::localization::{Localizer, REQUIRED_KEYS, select_preferred};
    use hoshi_core::HistoryLabel;

    #[test]
    fn live_gradient_and_line_disable_history_jumps_and_request_commit() {
        use hoshi_controller::Tool;

        i_slint_backend_testing::init_no_event_loop();
        let ui = super::AppWindow::new().unwrap();
        let text = Localizer::new(&select_preferred(["en-US"]));
        super::install(&ui, &text);
        for tool in [Tool::Gradient, Tool::LineCurve] {
            let mut workspace = super::Workspace::default();
            super::refresh(&ui, &workspace);
            assert!(ui.get_history_can_jump());
            let controller = workspace.active_mut().unwrap();
            controller.set_tool(tool).unwrap();
            controller.pointer_down(4., 16.).unwrap();
            controller.pointer_move(60., 16.).unwrap();
            controller.pointer_up().unwrap();

            super::refresh(&ui, &workspace);
            assert!(!ui.get_history_can_jump());
            assert!(
                ui.get_history_status()
                    .contains(text.text("history_status_commit_first"))
            );
        }
    }

    #[test]
    fn every_history_label_has_a_catalog_key() {
        for label in HistoryLabel::ALL {
            assert!(
                REQUIRED_KEYS.contains(&label_key(label)),
                "{label:?} has no catalog key"
            );
        }
    }

    #[test]
    fn history_rows_and_status_follow_the_selected_locale() {
        let english = Localizer::new(&select_preferred(["en-US"]));
        let spanish = Localizer::new(&select_preferred(["es-ES"]));
        let row = |text: &Localizer, label| text.text(label_key(label)).to_owned();
        assert_eq!(
            row(&english, HistoryLabel::OldestAvailableState),
            "Oldest available state"
        );
        assert_eq!(
            row(&spanish, HistoryLabel::OldestAvailableState),
            "Estado más antiguo disponible"
        );
        assert_eq!(row(&english, HistoryLabel::Brush), "Brush");
        assert_eq!(row(&spanish, HistoryLabel::Brush), "Pincel");
        let status = spanish.format(
            "history_status_cleanup",
            &[
                ("undo", "2"),
                ("redo", "1"),
                ("size", "4.0 KiB"),
                ("hint", "…"),
            ],
        );
        assert_eq!(
            status,
            "Deshacer: 2 · Rehacer: 1\nHistorial de la sesión: 4.0 KiB en disco · limpieza pendiente\n…"
        );
    }
}
