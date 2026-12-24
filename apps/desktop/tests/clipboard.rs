use hoshi_core::{Color, Document, SelectionArea, SelectionMode};
use hoshi_desktop::workspace::{MAX_DOCUMENTS, WorkspaceError};
use hoshi_desktop::{
    AppPanels, ClipContent, ClipImage, Clipboard, ClipboardCommand, ClipboardError,
    PasteCanvasChoice, SelectionCommand, Translations, create_app_with_clipboard,
    refresh_workspace,
};
use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use slint::{
    ComponentHandle, LogicalSize, Model,
    platform::{Key, WindowEvent},
};
use std::sync::mpsc::{self, Receiver, Sender};

struct MemoryClipboard {
    content: ClipContent,
    writes: Sender<ClipImage>,
    failure: Option<ClipboardError>,
}

fn copy_image(image: &ClipImage) -> Result<ClipImage, ClipboardError> {
    let (width, height, pixels) = image.parts();
    ClipImage::new(width, height, pixels.iter().copied())
}

impl Clipboard for MemoryClipboard {
    fn read(&mut self) -> Result<ClipContent, ClipboardError> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        match &self.content {
            ClipContent::Image(image) => copy_image(image).map(ClipContent::Image),
            ClipContent::Text(text) => Ok(ClipContent::Text(text.clone())),
            ClipContent::Empty => Ok(ClipContent::Empty),
        }
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        self.content = ClipContent::Text(text.to_owned());
        Ok(())
    }

    fn write_image(&mut self, image: &ClipImage, text: Option<&str>) -> Result<(), ClipboardError> {
        assert_eq!(text, None);
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        self.content = ClipContent::Image(copy_image(image)?);
        self.writes.send(copy_image(image)?).unwrap();
        Ok(())
    }
}

#[test]
fn clipboard_round_trips_plain_text() {
    let mut clipboard = MemoryClipboard {
        content: ClipContent::Empty,
        writes: mpsc::channel().0,
        failure: None,
    };
    let selection = r#"{"polygonList":["3,4,9,4,9,19,3,19,3,4"]}"#;
    clipboard.write_text(selection).unwrap();
    assert!(matches!(clipboard.read().unwrap(), ClipContent::Text(text) if text == selection));
}

fn pixels() -> [Color; 6] {
    [1, 2, 3, 4, 5, 6].map(|r| Color::rgba(r, 17, 23, 255))
}

fn app(failure: Option<ClipboardError>) -> (AppPanels, Receiver<ClipImage>) {
    app_with_content(ClipContent::Empty, failure)
}

fn app_with_content(
    content: ClipContent,
    failure: Option<ClipboardError>,
) -> (AppPanels, Receiver<ClipImage>) {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let (writes, images) = mpsc::channel();
    let app = create_app_with_clipboard(Box::new(MemoryClipboard {
        content,
        writes,
        failure,
    }))
    .unwrap();
    let doc = Document::from_rgba(3, 2, 96., pixels().to_vec()).unwrap();
    app.controller.borrow_mut().replace_document(doc);
    refresh_workspace(&app.ui, &app.controller);
    app.ui.window().set_size(LogicalSize::new(1120., 850.));
    app.ui.show().unwrap();
    app.ui.window().take_snapshot().unwrap();
    (app, images)
}

fn select(app: &AppPanels) {
    app.controller
        .borrow_mut()
        .select(
            SelectionArea::Rectangle {
                x: 1.,
                y: 0.,
                width: 2.,
                height: 2.,
            },
            SelectionMode::Replace,
        )
        .unwrap();
    refresh_workspace(&app.ui, &app.controller);
}

fn assert_image(images: &Receiver<ClipImage>, width: u32, expected: &[Color]) {
    let image = images.try_recv().unwrap();
    assert_eq!(image.parts(), (width, 2, expected));
    assert!(images.try_recv().is_err());
}

#[test]
fn copy_uses_the_whole_layer_or_only_the_selected_pixels() {
    let (app, images) = app(None);
    app.ui.invoke_clipboard_command(ClipboardCommand::Copy);
    assert_image(&images, 3, &pixels());
    select(&app);
    let before = app.controller.borrow().document().undo_len();
    app.ui.invoke_clipboard_command(ClipboardCommand::Copy);
    let [_, b, c, _, e, f] = pixels();
    assert_image(&images, 2, &[b, c, e, f]);
    assert_eq!(app.controller.borrow().document().undo_len(), before);
    assert!(app.ui.get_has_selection());
}

#[test]
fn copy_selection_and_replace_restore_the_same_contours_in_one_step() {
    let (app, _) = app(None);
    select(&app);
    let ui = &app.ui;
    let bounds = app.controller.borrow().selection_bounds();
    let contours = app.controller.borrow().selection_polygons();
    ui.invoke_clipboard_command(ClipboardCommand::CopySelection);
    ui.invoke_selection_command(SelectionCommand::Deselect);
    assert!(!ui.get_has_selection());
    // Copy with no selection must leave the clipboard intact.
    ui.invoke_clipboard_command(ClipboardCommand::CopySelection);
    let before = app.controller.borrow().history_position();
    ui.invoke_clipboard_command(ClipboardCommand::PasteSelectionReplace);
    let state = app.controller.borrow();
    assert_eq!(state.selection_bounds(), bounds);
    assert_eq!(state.selection_polygons(), contours);
    assert_eq!(state.history_position(), before + 1);
    assert_eq!(
        ui.get_history_rows().row_data(before + 1).unwrap().label,
        "Paste Selection"
    );
}

#[test]
fn paste_selection_combines_overlapping_rectangles() {
    let json = r#"{"polygonList":["0,0,2,0,2,2,0,2,0,0"]}"#;
    let (app, _) = app_with_content(ClipContent::Text(json.into()), None);
    select(&app);
    for (command, bounds, contours) in [
        (ClipboardCommand::PasteSelectionAdd, (0, 0, 3, 2), 1),
        (ClipboardCommand::PasteSelectionExclude, (2, 0, 3, 2), 1),
        (ClipboardCommand::PasteSelectionIntersect, (1, 0, 2, 2), 1),
        (ClipboardCommand::PasteSelectionInvert, (0, 0, 3, 2), 2),
    ] {
        app.ui.invoke_clipboard_command(command);
        assert_eq!(app.controller.borrow().selection_bounds(), Some(bounds));
        assert_eq!(app.controller.borrow().selection_polygons().len(), contours);
        app.ui.invoke_action(0);
        assert_eq!(
            app.controller.borrow().selection_bounds(),
            Some((1, 0, 3, 2))
        );
    }
}

#[test]
fn paste_selection_accepts_paint_net_example() {
    let json = r#"{ "polygonList": [ "3,4,9,4,9,19,3,19,3,4" ] }"#;
    let (app, _) = app_with_content(ClipContent::Text(json.into()), None);
    app.controller
        .borrow_mut()
        .replace_document(Document::new(20, 20).unwrap());
    refresh_workspace(&app.ui, &app.controller);
    app.ui
        .invoke_clipboard_command(ClipboardCommand::PasteSelectionReplace);
    assert_eq!(
        app.controller.borrow().selection_bounds(),
        Some((3, 4, 9, 19))
    );
}

fn assert_no_selection(content: ClipContent) {
    let (app, _) = app_with_content(content, None);
    assert_rejected_paste(
        &app,
        ClipboardCommand::PasteSelectionReplace,
        &app.ui.global::<Translations>().get_clipboard_no_selection(),
    );
}

#[test]
fn paste_selection_rejects_invalid_json() {
    assert_no_selection(ClipContent::Text("invalid".into()));
}

#[test]
fn paste_selection_rejects_out_of_range_polygons() {
    assert_no_selection(ClipContent::Text(
        r#"{"polygonList":["0,0,1e300,0,0,1"]}"#.into(),
    ));
}

#[test]
fn paste_selection_rejects_images() {
    assert_no_selection(image(6, &pixels()));
}

#[test]
fn paste_selection_rejects_empty_clipboard() {
    assert_no_selection(ClipContent::Empty);
}

#[test]
fn copy_selection_reports_write_failure() {
    let (app, _) = app(Some(ClipboardError::Unavailable));
    select(&app);
    app.ui
        .invoke_clipboard_command(ClipboardCommand::CopySelection);
    assert_eq!(
        app.ui.get_status(),
        app.ui.global::<Translations>().get_error_clipboard_write()
    );
}

#[test]
fn cut_clears_only_selected_pixels_in_one_undo_step() {
    let (app, images) = app(None);
    select(&app);
    let before = app.controller.borrow().document().undo_len();
    app.ui.invoke_clipboard_command(ClipboardCommand::Cut);
    let [a, b, c, d, e, f] = pixels();
    assert_image(&images, 2, &[b, c, e, f]);
    let clear = Color::rgba(255, 255, 255, 0);
    {
        let state = app.controller.borrow();
        let doc = state.document();
        assert_eq!(doc.undo_len(), before + 1);
        assert_eq!(
            doc.layers()[0].pixels().iter().copied().collect::<Vec<_>>(),
            [a, clear, clear, d, clear, clear]
        );
    }
    assert!(!app.ui.get_has_selection());
    app.ui.invoke_action(0);
    assert_eq!(app.controller.borrow().composite(), pixels());
    assert!(app.ui.get_has_selection());
}

#[test]
fn failed_cut_preserves_pixels_selection_and_history_and_reports_error() {
    let (app, images) = app(Some(ClipboardError::Unavailable));
    select(&app);
    let history = || {
        let state = app.controller.borrow();
        (state.document().undo_len(), state.document().redo_len())
    };
    let before = history();
    app.ui.invoke_clipboard_command(ClipboardCommand::Cut);
    assert!(images.try_recv().is_err());
    assert_eq!(history(), before);
    assert_eq!(app.controller.borrow().composite(), pixels());
    assert!(app.ui.get_has_selection());
    assert!(!app.ui.get_file_error().is_empty());
    assert!(
        !app.ui
            .invoke_shortcut("x".into(), true, false, false, false)
    );
    assert!(images.try_recv().is_err());
}

#[test]
fn copy_reports_memory_failure_without_editing_the_document() {
    let (app, images) = app(Some(ClipboardError::MemoryLimit));
    app.ui
        .invoke_clipboard_command(ClipboardCommand::CopyFlattened);
    assert_eq!(
        app.ui.get_file_error(),
        app.ui.global::<Translations>().get_error_memory_limit()
    );
    assert!(images.try_recv().is_err());
    assert_eq!(app.controller.borrow().document().undo_len(), 0);
    assert_eq!(app.controller.borrow().composite(), pixels());
}

fn chord(window: &impl ComponentHandle, letter: &str, shift: bool) {
    let key = |text, down| {
        window.window().dispatch_event(if down {
            WindowEvent::KeyPressed { text }
        } else {
            WindowEvent::KeyReleased { text }
        })
    };
    key(Key::Control.into(), true);
    if shift {
        key(Key::Shift.into(), true);
    }
    key(letter.into(), true);
    key(letter.into(), false);
    if shift {
        key(Key::Shift.into(), false);
    }
    key(Key::Control.into(), false);
}

#[test]
fn clipboard_keys_copy_active_and_flattened_layers_and_cut_from_both_windows() {
    let (app, images) = app(None);
    let ink = Color::rgba(200, 40, 30, 255);
    app.controller.borrow_mut().add_layer("ink").unwrap();
    select(&app);
    {
        let mut state = app.controller.borrow_mut();
        state.set_primary_color(ink).unwrap();
        state.fill_selection().unwrap();
        state.deselect_all().unwrap();
    }
    refresh_workspace(&app.ui, &app.controller);
    let [a, _, _, d, _, _] = pixels();
    let empty = app.controller.borrow().document().layers()[1]
        .pixels()
        .get(0, 0);
    assert_eq!(empty.a, 0);
    let layer = [empty, ink, ink, empty, ink, ink];
    fn exercise(
        window: &impl ComponentHandle,
        app: &AppPanels,
        images: &Receiver<ClipImage>,
        layer: &[Color],
        composite: &[Color],
    ) {
        chord(window, "c", false);
        assert_image(images, 3, layer);
        chord(window, "C", true);
        assert_image(images, 3, composite);
        chord(window, "x", false);
        assert_image(images, 3, layer);
        assert_eq!(app.controller.borrow().composite(), pixels());
        app.ui.invoke_action(0);
        assert_eq!(app.controller.borrow().composite(), composite);
    }
    let composite = [a, ink, ink, d, ink, ink];
    exercise(&app.ui, &app, &images, &layer, &composite);
    app.history.show().unwrap();
    exercise(app.history.as_ref(), &app, &images, &layer, &composite);
}

fn image(width: u32, colors: &[Color]) -> ClipContent {
    ClipContent::Image(ClipImage::new(width, 1, colors.iter().copied()).unwrap())
}

#[test]
fn paste_floats_on_the_active_layer_undoes_in_one_step_and_finishes_after_redo() {
    let ink = Color::rgba(210, 18, 45, 255);
    let (app, _) = app_with_content(image(2, &[ink, ink]), None);
    let ui = &app.ui;
    app.controller.borrow_mut().add_layer("ink").unwrap();
    refresh_workspace(ui, &app.controller);
    let before = app.controller.borrow().document().snapshot();
    ui.invoke_clipboard_command(ClipboardCommand::Paste);
    assert!(!ui.get_paste_canvas_visible());
    assert!(ui.get_has_floating());
    assert_eq!(ui.get_selected_tool(), "move-pixels");
    {
        let state = app.controller.borrow();
        assert_eq!(state.selection_bounds(), Some((0, 0, 2, 1)));
        assert_eq!(state.document().floating_bounds(), Some((0, 0, 2, 1)));
        assert_eq!(state.document().layers()[1].pixels().get(0, 0).a, 0);
        assert_eq!(state.document().composite_pixel(0, 0, false), ink);
        let row = ui
            .get_history_rows()
            .row_data(state.history_position())
            .unwrap();
        assert_eq!(row.label, "Paste");
    }
    ui.invoke_action(0);
    assert_eq!(app.controller.borrow().document().snapshot(), before);
    ui.invoke_action(1);
    ui.invoke_action(2);
    assert!(!ui.get_has_floating());
    {
        let state = app.controller.borrow();
        let layers = state.document().layers();
        assert_eq!(layers[1].pixels().get(0, 0), ink);
        assert_eq!(layers[1].pixels().get(1, 0), ink);
        assert_eq!(layers[0].pixels().get(0, 0), pixels()[0]);
    }
    // Finish Pixels has its own history entry.
    ui.invoke_action(0);
    assert!(ui.get_has_floating());
    assert_eq!(
        app.controller.borrow().document().layers()[1]
            .pixels()
            .get(0, 0)
            .a,
        0
    );
}

#[test]
fn paste_into_new_layer_inserts_above_the_selected_layer_in_one_undo_step() {
    let ink = Color::rgba(210, 18, 45, 255);
    let (app, _) = app_with_content(image(1, &[ink]), None);
    let ui = &app.ui;
    {
        let mut state = app.controller.borrow_mut();
        state.add_layer("top").unwrap();
        state.select_layer(0).unwrap();
    }
    refresh_workspace(ui, &app.controller);
    let before = app.controller.borrow().document().snapshot();
    ui.invoke_clipboard_command(ClipboardCommand::PasteIntoNewLayer);
    assert!(ui.get_has_floating());
    assert_eq!(ui.get_selected_tool(), "move-pixels");
    {
        let state = app.controller.borrow();
        let doc = state.document();
        assert_eq!(doc.layers().len(), 3);
        assert_eq!(doc.selected_layer(), 1);
        assert_eq!(doc.layers()[1].name(), "Layer 3");
        assert_eq!(doc.layers()[2].name(), "top");
        assert_eq!(doc.floating_bounds(), Some((0, 0, 1, 1)));
        assert_eq!(doc.layers()[1].pixels().get(0, 0).a, 0);
        assert_eq!(doc.composite_pixel(0, 0, false), ink);
        let row = ui
            .get_history_rows()
            .row_data(state.history_position())
            .unwrap();
        assert_eq!(row.label, "Paste Into New Layer");
    }
    ui.invoke_action(0);
    assert_eq!(app.controller.borrow().document().snapshot(), before);
}

#[test]
fn paste_into_new_image_commits_pixels_and_preserves_the_previous_tab() {
    let colors = [Color::rgba(210, 18, 45, 128), pixels()[3]];
    let (app, _) = app_with_content(image(2, &colors), None);
    select(&app);
    let previous = app.controller.borrow().active_id().unwrap();
    let before = app.controller.borrow().document().snapshot();
    app.ui
        .invoke_clipboard_command(ClipboardCommand::PasteIntoNewImage);

    let state = app.controller.borrow();
    assert_eq!(state.tabs().len(), 2);
    assert_ne!(state.active_id(), Some(previous));
    assert_eq!(state.tabs()[0].id, previous);
    assert_eq!(state.tabs()[0].controller.document().snapshot(), before);
    let doc = state.document();
    assert_eq!((doc.width(), doc.height()), (2, 1));
    assert_eq!(
        doc.layers()[0].pixels().iter().copied().collect::<Vec<_>>(),
        colors
    );
    assert!(!doc.has_floating());
    assert!(!app.ui.get_has_floating());
}

#[test]
fn ctrl_alt_v_opens_an_image_without_an_open_document() {
    let (app, _) = app_with_content(image(6, &pixels()), None);
    let id = app.controller.borrow().active_id().unwrap();
    app.controller.borrow_mut().close_discard(id).unwrap();
    refresh_workspace(&app.ui, &app.controller);
    assert!(!app.ui.get_has_document());
    assert!(app.ui.invoke_shortcut("v".into(), true, false, true, false));
    assert!(app.ui.get_has_document());
    let state = app.controller.borrow();
    assert_eq!(state.tabs().len(), 1);
    assert_eq!(state.composite(), pixels());
    assert!(!state.document().has_floating());
}

#[test]
fn paste_into_new_image_reports_the_document_limit_without_replacing_a_tab() {
    let (app, _) = app_with_content(image(6, &pixels()), None);
    {
        let mut state = app.controller.borrow_mut();
        for _ in 1..MAX_DOCUMENTS {
            state.new_image(1, 1, 96., Color::TRANSPARENT).unwrap();
        }
    }
    refresh_workspace(&app.ui, &app.controller);
    let previous = app.controller.borrow().active_id();
    app.ui
        .invoke_clipboard_command(ClipboardCommand::PasteIntoNewImage);
    assert_eq!(
        app.ui.get_status(),
        hoshi_desktop::describe_error(&WorkspaceError::DocumentLimit)
    );
    assert_eq!(app.controller.borrow().tabs().len(), MAX_DOCUMENTS);
    assert_eq!(app.controller.borrow().active_id(), previous);
}

#[test]
fn copy_then_paste_preserves_selected_pixels_in_row_order() {
    let (app, images) = app(None);
    select(&app);
    app.ui.invoke_clipboard_command(ClipboardCommand::Copy);
    let [_, b, c, _, e, f] = pixels();
    assert_image(&images, 2, &[b, c, e, f]);
    app.ui.invoke_clipboard_command(ClipboardCommand::Paste);
    assert!(app.ui.get_has_floating());
    app.ui.invoke_action(2);
    assert_eq!(app.controller.borrow().composite(), [b, c, c, e, f, f]);
}

fn assert_rejected_paste(app: &AppPanels, command: ClipboardCommand, expected: &str) {
    select(app);
    let before = app.controller.borrow().document().snapshot();
    let position = app.controller.borrow().history_position();
    let tool = app.ui.get_selected_tool();
    app.ui.invoke_clipboard_command(command);
    assert_eq!(app.ui.get_status(), expected);
    assert_eq!(app.ui.get_selected_tool(), tool);
    assert_eq!(app.controller.borrow().document().snapshot(), before);
    assert_eq!(app.controller.borrow().history_position(), position);
}

fn assert_no_image(app: &AppPanels) {
    let message = app
        .ui
        .global::<Translations>()
        .get_error_clipboard_no_image();
    assert_rejected_paste(app, ClipboardCommand::Paste, &message);
    app.ui.invoke_dismiss_file_error();
    assert_rejected_paste(app, ClipboardCommand::PasteIntoNewLayer, &message);
    app.ui.invoke_dismiss_file_error();
    assert_rejected_paste(app, ClipboardCommand::PasteIntoNewImage, &message);
    assert_eq!(app.controller.borrow().tabs().len(), 1);
}

#[test]
fn paste_empty_clipboard_reports_no_image() {
    let (app, _) = app(None);
    assert_no_image(&app);
}

#[test]
fn paste_text_reports_no_image() {
    let (app, _) = app_with_content(ClipContent::Text("text".into()), None);
    assert_no_image(&app);
}

#[test]
fn paste_reports_read_failure() {
    let (app, _) = app(Some(ClipboardError::Unavailable));
    assert_rejected_paste(
        &app,
        ClipboardCommand::Paste,
        &app.ui.global::<Translations>().get_error_clipboard_read(),
    );
}

#[test]
fn paste_reports_memory_limit() {
    let (app, _) = app(Some(ClipboardError::MemoryLimit));
    assert_rejected_paste(
        &app,
        ClipboardCommand::Paste,
        &app.ui.global::<Translations>().get_error_memory_limit(),
    );
}

#[test]
fn paste_rejects_image_wider_than_canvas_after_keep() {
    let (app, _) = app_with_content(image(6, &pixels()), None);
    select(&app);
    let before = app.controller.borrow().document().snapshot();
    let position = app.controller.borrow().history_position();
    let tool = app.ui.get_selected_tool();
    app.ui.invoke_clipboard_command(ClipboardCommand::Paste);
    assert!(app.ui.get_paste_canvas_visible());
    app.ui.invoke_paste_canvas_response(PasteCanvasChoice::Keep);
    assert!(!app.ui.get_paste_canvas_visible());
    assert_eq!(
        app.ui.get_status(),
        "The clipboard image is larger than the canvas."
    );
    assert_eq!(app.ui.get_file_error(), app.ui.get_status());
    assert_eq!(app.ui.get_selected_tool(), tool);
    assert_eq!(app.controller.borrow().document().snapshot(), before);
    assert_eq!(app.controller.borrow().history_position(), position);
}

#[test]
fn oversized_paste_waits_for_expand_and_floats_at_origin() {
    let content = ClipContent::Image(ClipImage::new(2, 3, pixels().into_iter()).unwrap());
    let (app, _) = app_with_content(content, None);
    let before = app.controller.borrow().document().snapshot();
    let position = app.controller.borrow().history_position();
    chord(&app.ui, "v", false);
    assert!(app.ui.get_paste_canvas_visible());
    assert!(app.ui.get_modal_visible());
    assert_eq!(app.controller.borrow().document().snapshot(), before);
    assert_eq!(app.controller.borrow().history_position(), position);
    app.ui
        .invoke_paste_canvas_response(PasteCanvasChoice::Expand);
    assert!(!app.ui.get_modal_visible());
    assert!(app.ui.get_has_floating());
    let state = app.controller.borrow();
    let doc = state.document();
    assert_eq!((doc.width(), doc.height()), (3, 3));
    assert_eq!(doc.floating_bounds(), Some((0, 0, 2, 3)));
    assert_eq!(doc.composite_pixel(1, 2, false), pixels()[5]);
    assert_eq!(state.history_position(), position + 2);
}

#[test]
fn cancel_and_escape_discard_pending_paste_without_edits() {
    let (app, _) = app_with_content(image(6, &pixels()), None);
    select(&app);
    let before = app.controller.borrow().document().snapshot();
    let position = app.controller.borrow().history_position();
    let ui = &app.ui;
    for escape in [false, true] {
        ui.invoke_clipboard_command(ClipboardCommand::Paste);
        assert!(ui.get_paste_canvas_visible());
        if escape {
            ui.window().take_snapshot().unwrap();
            ui.window().dispatch_event(WindowEvent::KeyPressed {
                text: Key::Escape.into(),
            });
            ui.window().dispatch_event(WindowEvent::KeyReleased {
                text: Key::Escape.into(),
            });
        } else {
            ui.invoke_paste_canvas_response(PasteCanvasChoice::Cancel);
        }
        assert!(!ui.get_modal_visible());
        ui.invoke_paste_canvas_response(PasteCanvasChoice::Expand);
        assert_eq!(app.controller.borrow().document().snapshot(), before);
        assert_eq!(app.controller.borrow().history_position(), position);
    }
}

#[test]
fn oversized_paste_into_new_layer_skips_prompt() {
    let (app, _) = app_with_content(image(6, &pixels()), None);
    assert_rejected_paste(
        &app,
        ClipboardCommand::PasteIntoNewLayer,
        "The clipboard image is larger than the canvas.",
    );
    assert!(!app.ui.get_paste_canvas_visible());
}

#[test]
fn oversized_paste_into_new_image_skips_prompt() {
    let (app, _) = app_with_content(image(6, &pixels()), None);
    app.ui
        .invoke_clipboard_command(ClipboardCommand::PasteIntoNewImage);
    assert!(!app.ui.get_paste_canvas_visible());
    assert_eq!(app.controller.borrow().document().width(), 6);
    assert_eq!(app.controller.borrow().tabs().len(), 2);
}

#[test]
fn ctrl_v_pastes_from_main_window_and_floating_panel() {
    let (app, _) = app_with_content(image(1, &[pixels()[5]]), None);
    chord(&app.ui, "v", false);
    assert!(app.ui.get_has_floating());
    app.ui.invoke_action(0);
    assert!(!app.ui.get_has_floating());
    app.history.show().unwrap();
    chord(app.history.as_ref(), "v", false);
    assert!(app.ui.get_has_floating());
    assert_eq!(app.controller.borrow().composite()[0], pixels()[5]);
}

#[test]
fn ctrl_shift_v_pastes_into_a_new_layer_from_main_window_and_floating_panel() {
    let (app, _) = app_with_content(image(1, &[pixels()[5]]), None);
    let check = || {
        assert!(app.ui.get_has_floating());
        assert_eq!(app.controller.borrow().document().layers().len(), 2);
        assert_eq!(app.controller.borrow().composite()[0], pixels()[5]);
    };
    chord(&app.ui, "V", true);
    check();
    app.ui.invoke_action(0);
    assert_eq!(app.controller.borrow().document().layers().len(), 1);
    app.history.show().unwrap();
    chord(app.history.as_ref(), "V", true);
    check();
}
