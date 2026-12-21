//! Shared layer rows and command wiring for the in-window and owned floating hosts.
use crate::{
    AppWindow, LayerRow, LayersWindow, SharedController, localization, update, workspace::Workspace,
};
use hoshi_controller::{Controller, ControllerError, LayerTransform, PreviewBuffer, convert};
use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::rc::Rc;

/// Installs the cached model before the first refresh.
pub(super) fn install(ui: &AppWindow) {
    ui.set_layers_rows(Rc::new(VecModel::<LayerRow>::default()).into());
}

// Keep the cache key changing when the generation exceeds i32::MAX.
fn wrap_i32(value: u64) -> i32 {
    let low = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(0);
    i32::from_ne_bytes(low.to_ne_bytes())
}

/// Replaces rows only when their presentation changes, never for pointer motion alone.
pub(super) fn refresh(ui: &AppWindow, workspace: &Workspace) {
    let mut rows = Vec::new();
    let mut selected = 0;
    if let Some(tab) = workspace.active_tab() {
        let controller = &tab.controller;
        let document = controller.document();
        selected = document.selected_layer();
        let generation = wrap_i32(document.history_generation());
        let tab = tab.id.cast_signed();
        let old = ui.get_layers_rows();
        let scale = ui.window().scale_factor();
        let size = (
            convert::saturating_u32(f64::from((48. * scale).round().max(1.))),
            convert::saturating_u32(f64::from((36. * scale).round().max(1.))),
        );
        rows = document
            .layers()
            .iter()
            .enumerate()
            .rev()
            .enumerate()
            .map(|(row, (index, layer))| LayerRow {
                name: layer.name().into(),
                index: i32::try_from(index).unwrap_or(i32::MAX),
                visible: layer.visible(),
                selected: index == selected,
                thumbnail: layer_thumbnail(
                    controller,
                    index,
                    size,
                    generation,
                    old.row_data(row).filter(|old| {
                        old.tab == tab && old.index == i32::try_from(index).unwrap_or(i32::MAX)
                    }),
                ),
                tab,
                generation,
            })
            .collect();
    }
    let count = rows.len();
    sync_rows(ui, rows);
    ui.set_layers_can_add(workspace.has_document() && count < hoshi_core::MAX_LAYERS);
    ui.set_layers_can_delete(count > 1);
    ui.set_layers_can_merge(
        workspace
            .active_tab()
            .is_some_and(|tab| tab.controller.can_merge_layer_down()),
    );
    ui.set_layers_can_up(count > 0 && selected + 1 < count);
    ui.set_layers_can_down(count > 0 && selected > 0);
    ui.invoke_sync_layers();
}

struct ThumbnailPixels(SharedPixelBuffer<Rgba8Pixel>);

impl PreviewBuffer for ThumbnailPixels {
    fn with_size(width: u32, height: u32) -> Self {
        Self(SharedPixelBuffer::new(width, height))
    }

    fn rgba_mut(&mut self) -> &mut [u8] {
        self.0.make_mut_bytes()
    }
}

fn layer_thumbnail(
    controller: &Controller,
    index: usize,
    (width, height): (u32, u32),
    generation: i32,
    previous: Option<LayerRow>,
) -> Image {
    let previous = previous.filter(|row| {
        let size = row.thumbnail.size();
        size.width == width && size.height == height
    });
    let previous = match previous {
        Some(row) if row.generation == generation => return row.thumbnail,
        previous => previous,
    };

    let Some(ThumbnailPixels(pixels)) = controller.layer_thumbnail_into(index, width, height)
    else {
        return Image::default();
    };
    // A commit invalidates the generation for every row. Keep the original image
    // for layers whose sampled pixels did not change.
    if let Some(row) = previous
        && row
            .thumbnail
            .to_rgba8()
            .is_some_and(|old| old.as_bytes() == pixels.as_bytes())
    {
        return row.thumbnail;
    }
    Image::from_rgba8(pixels)
}

fn sync_rows(ui: &AppWindow, rows: Vec<LayerRow>) {
    let old = ui.get_layers_rows();
    if old.iter().eq(rows.iter().cloned()) {
        return;
    }
    if let Some(model) = old.as_any().downcast_ref::<VecModel<LayerRow>>() {
        if model.row_count() == rows.len() {
            for (index, row) in rows.into_iter().enumerate() {
                if model.row_data(index).as_ref() != Some(&row) {
                    model.set_row_data(index, row);
                }
            }
        } else {
            model.set_vec(rows);
        }
    } else {
        ui.set_layers_rows(Rc::new(VecModel::from(rows)).into());
    }
}

fn command(
    main: &slint::Weak<AppWindow>,
    state: &SharedController,
    action: impl FnOnce(&mut Controller) -> Result<(), ControllerError>,
) {
    if let Some(ui) = main.upgrade()
        && ui.get_has_document()
    {
        update(main, state, action);
    }
}

// Sign-extend before reinterpreting so negative inputs retain their wrapped indices.
fn layer_index(index: i32) -> usize {
    isize::try_from(index).unwrap_or(-1).cast_unsigned()
}

/// Registers layer commands; a closed workspace is rejected before borrowing it.
pub(super) fn bind(ui: &AppWindow, state: SharedController, text: &localization::Localizer) {
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_select(move |index| {
        command(&main, &controller, |c| c.select_layer(layer_index(index)))
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_move(move |from, to| {
        command(&main, &controller, |c| {
            c.move_layer(layer_index(from), layer_index(to))
        })
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_visible(move |index, visible| {
        command(&main, &controller, |c| {
            c.set_layer_visible(layer_index(index), visible)
        })
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    // The callback owns the selected catalog for its lifetime.
    let add_text = text.clone();
    ui.on_layer_add(move || {
        command(&main, &controller, |c| {
            let number = (c.document().layers().len() + 1).to_string();
            let name = add_text.format("layer_numbered", &[("number", &number)]);
            c.add_layer(&name).map(|_| ())
        })
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    let text = text.clone();
    ui.on_layer_duplicate(move || {
        command(&main, &controller, |c| {
            let document = c.document();
            let layer = document
                .layers()
                .get(document.selected_layer())
                .ok_or(hoshi_core::Error::InvalidLayer)?;
            let copy_name = text.format("layer_copy", &[("name", layer.name())]);
            c.duplicate_layer(&copy_name).map(|_| ())
        })
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_delete(move || command(&main, &controller, Controller::delete_layer));
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_merge(move || command(&main, &controller, |c| c.merge_layer_down().map(|_| ())));
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_flip_horizontal(move || {
        command(&main, &controller, |c| {
            c.transform_layer(LayerTransform::FlipHorizontal)
        })
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_flip_vertical(move || {
        command(&main, &controller, |c| {
            c.transform_layer(LayerTransform::FlipVertical)
        })
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_rotate_180(move || {
        command(&main, &controller, |c| {
            c.transform_layer(LayerTransform::Rotate180)
        })
    });
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_select_top(move || command(&main, &controller, Controller::select_top_layer));
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_select_bottom(move || command(&main, &controller, Controller::select_bottom_layer));
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_move_top(move || command(&main, &controller, Controller::move_layer_to_top));
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_move_bottom(move || command(&main, &controller, Controller::move_layer_to_bottom));
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_up(move || command(&main, &controller, Controller::move_layer_up));
    let (main, controller) = (ui.as_weak(), state.clone());
    ui.on_layer_down(move || command(&main, &controller, Controller::move_layer_down));
    let (main, controller) = (ui.as_weak(), state);
    ui.on_layer_rename(move |name| command(&main, &controller, |c| c.rename_layer(&name)));
}

fn sync(ui: &AppWindow, window: &LayersWindow) {
    window.set_rows(ui.get_layers_rows());
    window.set_has_document(ui.get_has_document());
    window.set_can_add(ui.get_layers_can_add());
    window.set_can_delete(ui.get_layers_can_delete());
    window.set_can_up(ui.get_layers_can_up());
    window.set_can_merge(ui.get_layers_can_merge());
    window.set_can_down(ui.get_layers_can_down());
}

fn bind_visibility(ui: &AppWindow, window: &Rc<LayersWindow>) {
    let (main, host) = (ui.as_weak(), window.clone());
    ui.on_show_layers(move || {
        if let Some(ui) = main.upgrade()
            && !ui.get_modal_visible()
            && ui.get_has_document()
        {
            ui.set_layers_visible(true);
            if !ui.get_in_window_panels() {
                let _ = host.show();
                crate::panel_windows::attach(host.window(), ui.window());
            }
        }
    });
    let (main, host) = (ui.as_weak(), window.as_weak());
    ui.on_close_layers(move || {
        if let Some(ui) = main.upgrade() {
            ui.set_layers_visible(false);
        }
        if let Some(host) = host.upgrade() {
            let _ = host.hide();
        }
    });
    let main = ui.as_weak();
    window.on_close_panel(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_layers();
        }
    });
    let main = ui.as_weak();
    window.window().on_close_requested(move || {
        if let Some(ui) = main.upgrade() {
            ui.invoke_close_layers();
        }
        slint::CloseRequestResponse::HideWindow
    });
}

/// Creates and synchronizes the floating host, forwarding every command to the main host.
pub(super) fn bind_window(
    ui: &AppWindow,
    text: &localization::Localizer,
) -> Result<Rc<LayersWindow>, slint::PlatformError> {
    let window = Rc::new(LayersWindow::new()?);
    crate::panel_windows::bind_chrome!(window);
    localization::apply_layers(&window, text);
    sync(ui, &window);
    bind_visibility(ui, &window);
    let (main, host) = (ui.as_weak(), window.as_weak());
    ui.on_sync_layers(move || {
        if let (Some(ui), Some(host)) = (main.upgrade(), host.upgrade()) {
            sync(&ui, &host);
        }
    });
    macro_rules! forward {
        ($on:ident, $invoke:ident $(, $arg:ident)*) => {
            let main = ui.as_weak();
            window.$on(move |$($arg),*| { if let Some(ui) = main.upgrade() { ui.$invoke($($arg),*); } });
        };
    }
    forward!(on_select_layer, invoke_layer_select, index);
    forward!(on_move_layer, invoke_layer_move, from, to);
    forward!(on_set_layer_visible, invoke_layer_visible, index, visible);
    forward!(on_add_layer, invoke_layer_add);
    forward!(on_duplicate_layer, invoke_layer_duplicate);
    forward!(on_merge_layer, invoke_layer_merge);
    forward!(on_delete_layer, invoke_layer_delete);
    forward!(on_move_up, invoke_layer_up);
    forward!(on_move_down, invoke_layer_down);
    forward!(on_rename_layer, invoke_layer_rename, name);
    Ok(window)
}
