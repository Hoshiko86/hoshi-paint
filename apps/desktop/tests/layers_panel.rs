use hoshi_desktop::{AppPanels, LayersText, Translations, refresh_workspace};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::{
    ComponentHandle, LogicalSize, Model,
    platform::{Key, PointerEventButton, WindowEvent},
};

fn app() -> AppPanels {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();
    let app = hoshi_desktop::create_app_with_all_panels().unwrap();
    app.ui.window().set_size(LogicalSize::new(1400., 950.));
    app.ui.show().unwrap();
    app.ui.window().take_snapshot().unwrap();
    app
}
fn button(ui: &impl ComponentHandle, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .unwrap()
}
fn click(ui: &impl ComponentHandle, label: &str) {
    ui.window().take_snapshot().unwrap();
    button(ui, label).mock_single_click(PointerEventButton::Left);
    ui.window().take_snapshot().unwrap();
}
fn key(ui: &impl ComponentHandle, key: impl Into<slint::SharedString>) {
    let text = key.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}
fn names(app: &AppPanels) -> Vec<String> {
    app.ui
        .get_layers_rows()
        .iter()
        .map(|r| r.name.to_string())
        .collect()
}
fn undo(app: &AppPanels, before: usize) {
    assert_eq!(app.controller.borrow().document().undo_len(), before + 1);
    app.ui.invoke_action(0);
    assert_eq!(app.controller.borrow().document().undo_len(), before);
}
#[test]
fn add_selects_numbered_top_rows_and_each_ui_undo_removes_one() {
    let app = app();
    app.ui.invoke_show_layers();
    app.layers.window().take_snapshot().unwrap();
    let labels = app.ui.global::<LayersText>();
    click(app.layers.as_ref(), &labels.get_layer_add());
    click(app.layers.as_ref(), &labels.get_layer_add());
    let rows = app.ui.get_layers_rows();
    assert_eq!(rows.row_count(), 3);
    assert_eq!(rows.row_data(0).unwrap().index, 2);
    assert!(rows.row_data(0).unwrap().selected);
    assert_eq!(
        rows.row_data(0).unwrap().name,
        labels.get_layer_numbered().replace("{number}", "3")
    );
    assert_eq!(
        rows.row_data(1).unwrap().name,
        labels.get_layer_numbered().replace("{number}", "2")
    );
    for expected in [2, 1] {
        app.ui.invoke_action(0);
        assert_eq!(app.ui.get_layers_rows().row_count(), expected);
        assert_eq!(app.controller.borrow().document().layers().len(), expected);
    }
}
#[test]
fn duplicate_selects_a_copy_above_the_source_and_undo_removes_it() {
    let app = app();
    app.ui.invoke_show_layers();
    app.layers.window().take_snapshot().unwrap();
    let labels = app.ui.global::<LayersText>();
    let before = app.controller.borrow().document().undo_len();
    let original = app.ui.get_layers_rows().row_data(0).unwrap();
    let duplicate_label = labels.get_layer_duplicate();
    app.layers.window().take_snapshot().unwrap();

    let delete = button(app.layers.as_ref(), &labels.get_layer_delete())
        .absolute_position()
        .x;
    let duplicate = button(app.layers.as_ref(), &duplicate_label)
        .absolute_position()
        .x;
    let up = button(app.layers.as_ref(), &labels.get_layer_move_up())
        .absolute_position()
        .x;
    assert!(delete < duplicate && duplicate < up);

    click(app.layers.as_ref(), &duplicate_label);
    let rows = app.ui.get_layers_rows();
    assert_eq!(rows.row_count(), 2);
    let copy = rows.row_data(0).unwrap();
    assert_eq!(copy.index, original.index + 1);
    assert!(copy.selected);
    assert_eq!(
        copy.name,
        labels.get_layer_copy().replace("{name}", &original.name)
    );
    assert_eq!(
        copy.thumbnail.to_rgba8().unwrap().as_slice(),
        original.thumbnail.to_rgba8().unwrap().as_slice()
    );
    assert_eq!(rows.row_data(1).unwrap().name, original.name);
    undo(&app, before);
    assert_eq!(names(&app), [original.name.to_string()]);
}

#[test]
fn duplicate_does_nothing_without_a_document() {
    let app = app();
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(&app.ui, &app.controller);
    app.layers.show().unwrap();
    app.layers.window().take_snapshot().unwrap();
    let label = app.layers.global::<LayersText>().get_layer_duplicate();
    assert_eq!(
        button(app.layers.as_ref(), &label).accessible_enabled(),
        Some(false)
    );

    assert!(app.controller.borrow().active().is_none());
    app.ui.invoke_layer_duplicate();
    app.layers.invoke_duplicate_layer();
    assert!(app.controller.borrow().active().is_none());
    assert!(names(&app).is_empty());
}

#[test]
fn delete_reorder_visibility_and_inline_rename_each_undo_in_one_step() {
    let app = app();
    app.ui.invoke_show_layers();
    app.ui.invoke_layer_add();
    let original = names(&app);
    let before = app.controller.borrow().document().undo_len();
    app.ui.invoke_layer_delete();
    assert_eq!(app.ui.get_layers_rows().row_count(), 1);
    undo(&app, before);
    assert_eq!(names(&app), original);
    app.ui.invoke_layer_down();
    assert_eq!(
        names(&app),
        original.iter().rev().cloned().collect::<Vec<_>>()
    );
    undo(&app, before);
    assert_eq!(names(&app), original);
    app.ui.invoke_layer_select(0);
    app.ui.invoke_layer_up();
    assert_eq!(
        names(&app),
        original.iter().rev().cloned().collect::<Vec<_>>()
    );
    undo(&app, before);
    assert_eq!(names(&app), original);
    app.ui.invoke_layer_visible(1, false);
    assert!(!app.controller.borrow().document().layers()[1].visible());
    undo(&app, before);
    assert!(app.controller.borrow().document().layers()[1].visible());
    let label = app.ui.global::<LayersText>().get_layer_name();
    let panel = app.layers.as_ref();
    panel.window().take_snapshot().unwrap();
    let field = ElementHandle::find_by_accessible_label(panel, &label)
        .next()
        .unwrap();
    field.mock_single_click(PointerEventButton::Left);
    panel.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    key(panel, "a");
    panel.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    assert_eq!(app.controller.borrow().document().undo_len(), before);
    key(panel, "Renamed");
    assert_eq!(
        app.controller.borrow().document().layers()[0].name(),
        "Renamed"
    );
    key(panel, Key::Return);
    assert_eq!(
        app.controller.borrow().document().layers()[0].name(),
        "Renamed"
    );
    undo(&app, before);
    assert_eq!(names(&app), original);
}
#[test]
fn selecting_another_row_commits_the_rectangle_on_its_original_layer() {
    let app = app();
    app.ui.invoke_show_layers();
    app.layers.window().take_snapshot().unwrap();
    app.ui.invoke_layer_add();
    let (start, end) = {
        let state = app.controller.borrow();
        (
            state.viewport().to_logical(10., 10.),
            state.viewport().to_logical(40., 40.),
        )
    };
    app.ui.invoke_pointer_down(start.0 as f32, start.1 as f32);
    app.ui.invoke_pointer_move(end.0 as f32, end.1 as f32);
    app.ui.invoke_pointer_up(end.0 as f32, end.1 as f32);
    assert!(app.controller.borrow().document().active_shape().is_some());
    let bottom = app.controller.borrow().document().layers()[0]
        .name()
        .to_owned();
    click(app.layers.as_ref(), &bottom);
    let state = app.controller.borrow();
    assert_eq!(state.document().selected_layer(), 0);
    assert!(state.document().active_shape().is_none());
    assert_ne!(state.document().layers()[1].pixels().get(15, 15).a, 0);
    assert_eq!(state.document().layers()[0].pixels().get(15, 15).a, 0);
}
#[test]
fn nonselected_visibility_changes_composite_without_changing_selection() {
    let app = app();
    app.controller.borrow_mut().rename_layer("Paint").unwrap();
    refresh_workspace(&app.ui, &app.controller);
    app.ui.invoke_pointer_down(10., 10.);
    app.ui.invoke_pointer_move(80., 80.);
    app.ui.invoke_pointer_up(80., 80.);
    app.ui.invoke_action(2);
    let painted = app.controller.borrow().composite();
    app.ui.invoke_layer_add();
    app.ui.invoke_show_layers();
    app.layers.window().take_snapshot().unwrap();
    app.layers.window().take_snapshot().unwrap();
    let visible = app.ui.global::<LayersText>().get_layer_visible();
    let checkbox =
        ElementHandle::find_by_accessible_label(app.layers.as_ref(), &format!("{visible} Paint"))
            .next()
            .unwrap();
    checkbox.mock_single_click(PointerEventButton::Left);
    assert_eq!(app.controller.borrow().document().selected_layer(), 1);
    assert_ne!(app.controller.borrow().composite(), painted);
    app.ui.invoke_action(0);
    assert_eq!(app.controller.borrow().composite(), painted);
}
#[test]
fn button_limits_match_document_layer_count_and_selected_position() {
    let app = app();
    app.ui.invoke_show_layers();
    app.layers.window().take_snapshot().unwrap();
    let labels = app.ui.global::<LayersText>();
    assert_eq!(
        button(app.layers.as_ref(), &labels.get_layer_delete()).accessible_enabled(),
        Some(false)
    );
    assert_eq!(
        button(app.layers.as_ref(), &labels.get_layer_move_up()).accessible_enabled(),
        Some(false)
    );
    assert_eq!(
        button(app.layers.as_ref(), &labels.get_layer_move_down()).accessible_enabled(),
        Some(false)
    );
    for _ in 1..40 {
        app.ui.invoke_layer_add();
    }
    assert_eq!(app.ui.get_layers_rows().row_count(), 40);
    assert!(app.ui.get_layers_can_add());
    assert_eq!(
        button(app.layers.as_ref(), &labels.get_layer_add()).accessible_enabled(),
        Some(true)
    );
    assert_eq!(
        button(app.layers.as_ref(), &labels.get_layer_duplicate()).accessible_enabled(),
        Some(true)
    );
    assert!(!app.ui.get_layers_can_up());
    assert!(app.ui.get_layers_can_down());
    app.ui.invoke_layer_select(0);
    assert!(app.ui.get_layers_can_up());
    assert!(!app.ui.get_layers_can_down());
    let before = app.controller.borrow().document().snapshot();
    click(app.layers.as_ref(), &labels.get_layer_add());
    assert_eq!(app.ui.get_layers_rows().row_count(), 41);
    app.ui.invoke_action(0);
    assert_eq!(app.controller.borrow().document().snapshot(), before);
}
#[test]
fn closed_workspace_ignores_every_layer_command_and_keeps_rows_empty() {
    let app = app();
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(&app.ui, &app.controller);
    assert!(app.controller.borrow().active().is_none());
    let status = app.ui.get_status();
    app.ui.invoke_show_layers();
    assert!(!app.ui.get_layers_visible());
    app.ui.invoke_layer_add();
    app.ui.invoke_layer_delete();
    app.ui.invoke_layer_up();
    app.ui.invoke_layer_down();
    app.ui.invoke_layer_select(0);
    app.ui.invoke_layer_visible(0, false);
    app.ui.invoke_layer_rename("ignored".into());
    app.layers.invoke_add_layer();
    app.layers.invoke_delete_layer();
    app.layers.invoke_move_up();
    app.layers.invoke_move_down();
    app.layers.invoke_select_layer(0);
    app.layers.invoke_set_layer_visible(0, false);
    app.layers.invoke_rename_layer("ignored".into());
    assert_eq!(app.ui.get_layers_rows().row_count(), 0);
    assert_eq!(app.layers.get_rows().row_count(), 0);
    assert!(app.controller.borrow().active().is_none());
    assert_eq!(app.ui.get_status(), status);
    assert!(app.ui.get_file_error().is_empty());
}
#[test]
fn floating_window_shares_rows_and_commands() {
    let app = app();
    app.ui.invoke_layer_add();
    app.ui.invoke_show_layers();
    assert!(app.layers.window().is_visible());
    assert_eq!(
        app.layers.get_rows().iter().collect::<Vec<_>>(),
        app.ui.get_layers_rows().iter().collect::<Vec<_>>()
    );
    app.layers.invoke_add_layer();
    assert_eq!(app.ui.get_layers_rows().row_count(), 3);
    app.layers.invoke_rename_layer("Floating".into());
    assert_eq!(names(&app)[0], "Floating");
    app.layers.invoke_select_layer(0);
    assert_eq!(app.controller.borrow().document().selected_layer(), 0);
    app.layers.invoke_select_layer(2);
    app.layers.invoke_move_down();
    app.layers.invoke_move_up();
    app.layers.invoke_set_layer_visible(2, false);
    assert!(!app.ui.get_layers_rows().row_data(0).unwrap().visible);
    app.layers.invoke_delete_layer();
    assert_eq!(app.ui.get_layers_rows().row_count(), 2);
    app.layers.invoke_close_panel();
    assert!(!app.ui.get_layers_visible());
    app.ui.invoke_show_layers();
    app.layers
        .window()
        .dispatch_event(WindowEvent::CloseRequested);
    assert!(!app.ui.get_layers_visible());
    assert!(!app.layers.window().is_visible());
}
#[test]
fn about_closes_in_window_layers_and_blocks_reopening() {
    let app = app();
    let ui = &app.ui;
    ui.set_in_window_panels(true);
    ui.invoke_show_layers();
    assert!(ui.get_layers_float_visible());
    assert!(!app.layers.window().is_visible());
    ui.invoke_show_about();
    slint::platform::update_timers_and_animations();
    assert!(ui.get_modal_visible());
    assert!(!ui.get_layers_float_visible());
    ui.invoke_show_layers();
    assert!(!ui.get_layers_visible());
    assert!(!app.layers.window().is_visible());
}

#[test]
fn rail_starts_closed_toggles_checked_and_model_is_reused_for_pointer_motion() {
    let app = app();
    let label = app.ui.global::<Translations>().get_layers();
    assert!(!app.ui.get_layers_visible());
    assert_eq!(button(&app.ui, &label).accessible_checked(), Some(false));
    click(&app.ui, &label);
    assert!(app.ui.get_layers_visible());
    assert!(app.layers.window().is_visible());
    assert_eq!(button(&app.ui, &label).accessible_checked(), Some(true));
    let old = app.ui.get_layers_rows();
    app.ui.invoke_pointer_move(30., 40.);
    assert_eq!(app.ui.get_layers_rows(), old);
    click(&app.ui, &label);
    assert!(!app.ui.get_layers_visible());
    app.ui.set_file_prompt_visible(true);
    click(&app.ui, &label);
    assert!(!app.ui.get_layers_visible());
    app.ui.invoke_show_layers();
    assert!(!app.layers.window().is_visible());
    assert!(!app.ui.get_layers_visible());
}

#[test]
fn layer_thumbnails_stay_cached_during_drag_and_update_only_the_committed_image() {
    let app = app();
    app.ui.invoke_layer_add();
    app.ui.invoke_show_layers();
    app.layers.window().take_snapshot().unwrap();

    let images: Vec<_> =
        ElementHandle::find_by_element_id(app.layers.as_ref(), "LayersPanel::layer-thumbnail")
            .collect();
    assert_eq!(images.len(), 2);
    let layer_list =
        ElementHandle::find_by_element_id(app.layers.as_ref(), "LayersPanel::layer-list")
            .next()
            .unwrap();
    let list_bottom = layer_list.absolute_position().y + layer_list.size().height;
    for image in images {
        let size = image.size();
        assert!(size.width > 0. && size.height > 0.);
        assert!(size.width < layer_list.size().width);
        assert!(image.absolute_position().y + size.height <= list_bottom);
    }
    let labels = app.ui.global::<LayersText>();
    for label in [
        labels.get_layer_add(),
        labels.get_layer_delete(),
        labels.get_layer_move_up(),
        labels.get_layer_move_down(),
        labels.get_layer_properties(),
    ] {
        assert!(button(app.layers.as_ref(), &label).absolute_position().y >= list_bottom);
    }

    let model = app.ui.get_layers_rows();
    let before: Vec<_> = model.iter().collect();
    let view = app.controller.borrow().viewport();
    let point = |n: f64| {
        (
            (view.offset_x + n * view.zoom) as f32,
            (view.offset_y + n * view.zoom) as f32,
        )
    };
    let (x, y) = point(32.);
    app.ui.invoke_pointer_down(x, y);
    let (x, y) = point(176.);
    app.ui.invoke_pointer_move(x, y);
    assert_eq!(app.ui.get_layers_rows(), model);
    assert_eq!(app.ui.get_layers_rows().iter().collect::<Vec<_>>(), before);
    app.ui.invoke_pointer_up(x, y);
    app.ui.invoke_action(2);

    let after: Vec<_> = app.ui.get_layers_rows().iter().collect();
    assert_ne!(after[0].thumbnail, before[0].thumbnail);
    assert_eq!(after[1].thumbnail, before[1].thumbnail);
}

#[test]
fn switching_tabs_with_equal_history_generations_refreshes_thumbnails() {
    use hoshi_controller::Color;

    let app = app();
    let (red, blue) = (Color::rgba(255, 0, 0, 255), Color::rgba(0, 0, 255, 255));
    let red_id = {
        let mut state = app.controller.borrow_mut();
        state.new_image(32, 32, 96., red).unwrap();
        state.active_id().unwrap()
    };
    refresh_workspace(&app.ui, &app.controller);
    let red_row = app.ui.get_layers_rows().row_data(0).unwrap();
    app.controller
        .borrow_mut()
        .new_image(32, 32, 96., blue)
        .unwrap();
    refresh_workspace(&app.ui, &app.controller);
    let blue_row = app.ui.get_layers_rows().row_data(0).unwrap();
    assert_eq!(red_row.generation, blue_row.generation);
    assert_ne!(red_row.tab, blue_row.tab);
    let rgba = |row: &hoshi_desktop::LayerRow| {
        let image = row.thumbnail.to_rgba8().unwrap();
        image.as_slice()[18 * image.width() as usize + 24]
    };
    assert_eq!((rgba(&red_row).r, rgba(&red_row).b), (255, 0));
    assert_eq!((rgba(&blue_row).r, rgba(&blue_row).b), (0, 255));

    app.controller.borrow_mut().activate(red_id).unwrap();
    refresh_workspace(&app.ui, &app.controller);
    assert_eq!(
        rgba(&app.ui.get_layers_rows().row_data(0).unwrap()),
        rgba(&red_row)
    );
}

#[test]
fn merge_button_shows_shortcut_and_disables_after_merging_to_bottom() {
    let app = app();
    app.ui.invoke_layer_add();
    app.ui.invoke_show_layers();
    let panel = app.layers.as_ref();
    panel.window().take_snapshot().unwrap();
    let label = panel.global::<LayersText>().get_layer_merge();
    let merge = button(panel, &label);
    assert_eq!(merge.accessible_enabled(), Some(true));
    let origin = merge.absolute_position();
    let size = merge.size();
    panel.window().dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(
            origin.x + size.width / 2.,
            origin.y + size.height / 2.,
        ),
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
    panel.window().take_snapshot().unwrap();
    let hint = if cfg!(target_os = "macos") {
        "⌘M"
    } else {
        "Ctrl+M"
    };
    assert!(
        ElementHandle::find_by_accessible_label(panel, &format!("{label} · {hint}"))
            .next()
            .is_some()
    );
    click(panel, &label);
    assert_eq!(names(&app).len(), 1);
    assert_eq!(button(panel, &label).accessible_enabled(), Some(false));
    undo(&app, 1);
    assert_eq!(names(&app).len(), 2);
}

#[test]
fn both_windows_move_and_select_layers_by_document_index() {
    let app = app();
    app.ui.invoke_layer_add();
    app.ui.invoke_layer_add();
    app.ui.invoke_show_layers();
    let original = names(&app);
    let mut moved = original.clone();
    moved.rotate_right(1);
    app.ui.invoke_layer_move(0, 2);
    assert_eq!(names(&app), moved);
    assert!(app.layers.get_rows().row_data(0).unwrap().selected);
    app.ui.invoke_layer_select(1);
    app.layers.invoke_move_layer(2, 0);
    assert_eq!(names(&app), original);
    assert!(app.ui.get_layers_rows().row_data(2).unwrap().selected);
}

#[test]
fn floating_rows_select_on_click_and_reorder_on_drag() {
    let app = app();
    let ui = &app.ui;
    ui.set_in_window_panels(true);
    ui.invoke_layer_add();
    ui.invoke_layer_add();
    ui.invoke_show_layers();
    ui.window().take_snapshot().unwrap();
    let mut images: Vec<_> =
        ElementHandle::find_by_element_id(ui, "LayersPanel::layer-thumbnail").collect();
    images.sort_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y));
    assert_eq!(images.len(), 3);
    let point = |i: usize| {
        let origin = images[i].absolute_position();
        slint::LogicalPosition::new(origin.x + 5., origin.y + 5.)
    };
    let button = PointerEventButton::Left;
    let mut order = names(&app);
    let before = app.controller.borrow().document().undo_len();
    let window = ui.window();
    window.dispatch_event(WindowEvent::PointerPressed {
        position: point(1),
        button,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: point(1),
        button,
    });
    assert!(ui.get_layers_rows().row_data(1).unwrap().selected);
    assert_eq!(names(&app), order);
    assert_eq!(app.controller.borrow().document().undo_len(), before);
    let start_drag = || {
        window.dispatch_event(WindowEvent::PointerPressed {
            position: point(2),
            button,
        });
        window.dispatch_event(WindowEvent::PointerMoved { position: point(0) });
    };
    let release = |position| {
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    start_drag();
    key(ui, Key::Escape);
    release(point(0));
    assert_eq!(names(&app), order);
    start_drag();
    release(slint::LogicalPosition::new(point(0).x, point(0).y - 30.));
    assert_eq!(names(&app), order);
    start_drag();
    release(point(0));
    order.rotate_right(1);
    assert_eq!(names(&app), order);
    assert!(ui.get_layers_rows().row_data(0).unwrap().selected);
    assert_eq!(app.controller.borrow().document().undo_len(), before + 1);
}

#[test]
fn layer_menu_access_keys_are_unique_in_each_catalog() {
    for catalog in [
        include_str!("../i18n/en-US/menus.json"),
        include_str!("../i18n/es-ES/menus.json"),
    ] {
        let entries: std::collections::BTreeMap<String, String> =
            serde_json::from_str(catalog).unwrap();
        let mut used = std::collections::HashSet::new();
        for (key, title) in entries
            .iter()
            .filter(|(key, _)| key.starts_with("menu_layer_"))
        {
            let letter = title.split_once('&').unwrap().1.chars().next().unwrap();
            assert!(used.insert(letter.to_ascii_lowercase()), "{key}: {title}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn layers_menu_transforms_the_active_layer() {
    use hoshi_controller::HistoryLabel;

    let app = app();
    let ui = &app.ui;
    ui.invoke_layer_add();
    let view = app.controller.borrow().viewport();
    let x = (view.offset_x + 32. * view.zoom) as f32;
    let y = (view.offset_y + 32. * view.zoom) as f32;
    ui.invoke_pointer_down(x, y);
    let extent = (64. * view.zoom) as f32;
    ui.invoke_pointer_move(x + extent, y + extent);
    ui.invoke_pointer_up(x + extent, y + extent);
    ui.invoke_action(2);
    let before = app.controller.borrow().document().undo_len();
    let translations = ui.global::<hoshi_desktop::MenusText>();
    for (title, label) in [
        (
            translations.get_menu_layer_flip_horizontal(),
            HistoryLabel::FlipLayerHorizontal,
        ),
        (
            translations.get_menu_layer_flip_vertical(),
            HistoryLabel::FlipLayerVertical,
        ),
        (
            translations.get_menu_layer_rotate_180(),
            HistoryLabel::RotateLayer180,
        ),
    ] {
        for item in [translations.get_menu_layers(), title] {
            ui.window().take_snapshot().unwrap();
            ElementHandle::find_by_accessible_label(ui, &item)
                .next()
                .unwrap()
                .mock_single_click(PointerEventButton::Left);
        }
        assert_eq!(
            app.controller
                .borrow()
                .document()
                .history_steps()
                .last()
                .unwrap()
                .label,
            label
        );
        undo(&app, before);
    }
    ui.hide().unwrap();
}
