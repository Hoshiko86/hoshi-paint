use hoshi_core::{Color, Document, SelectionArea, SelectionMode};
use hoshi_desktop::{
    AppPanels, ClipContent, ClipImage, Clipboard, ClipboardCommand, ClipboardError, Translations,
    create_app_with_clipboard, refresh_workspace,
};
use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use slint::{
    ComponentHandle, LogicalSize,
    platform::{Key, WindowEvent},
};
use std::sync::mpsc::{self, Receiver, Sender};

struct MemoryClipboard {
    writes: Sender<ClipImage>,
    failure: Option<ClipboardError>,
}

impl Clipboard for MemoryClipboard {
    fn read(&mut self) -> Result<ClipContent, ClipboardError> {
        panic!("unexpected read")
    }

    fn write_image(&mut self, image: &ClipImage, text: Option<&str>) -> Result<(), ClipboardError> {
        assert_eq!(text, None);
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        let (width, height, pixels) = image.parts();
        let copy = ClipImage::new(width, height, pixels.iter().copied())?;
        self.writes.send(copy).unwrap();
        Ok(())
    }
}

fn pixels() -> [Color; 6] {
    [1, 2, 3, 4, 5, 6].map(|r| Color::rgba(r, 17, 23, 255))
}

fn app(failure: Option<ClipboardError>) -> (AppPanels, Receiver<ClipImage>) {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let (writes, images) = mpsc::channel();
    let app = create_app_with_clipboard(Box::new(MemoryClipboard { writes, failure })).unwrap();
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
