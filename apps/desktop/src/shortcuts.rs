//! The desktop shortcut table for ADR 0011. Canvas-only keys stay in the canvas scope.

use crate::layout::{self, Panel};
use crate::tool_keys::tool_for;
use crate::{
    AppWindow, ClipContent, ClipImage, Clipboard, ClipboardCommand, ClipboardError, FileAction,
    ImageDialog, SelectionCommand, SharedController,
};
use hoshi_controller::{ScrollAnchor, ToolId};
use hoshi_core::{Color, PixelStore};
use slint::{ComponentHandle, Model, SharedString};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// A single key with its normalized modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    pub(crate) key: char,
    pub(crate) ctrl: bool,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
}

impl Chord {
    /// Converts a one-character Slint key event, folding shortcut letters and Control/Meta.
    pub(crate) fn from_event(
        text: &str,
        control: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    ) -> Option<Self> {
        let mut chars = text.chars();
        let key = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        Some(Self {
            key: key.to_ascii_lowercase(),
            ctrl: control || meta,
            shift,
            alt,
        })
    }

    fn canvas_only(self) -> bool {
        self == Self::plain(DELETE)
            || self == Self::plain(BACKSPACE)
            || (!self.alt && matches!(self.key, HOME | END | PAGE_UP | PAGE_DOWN))
    }

    const fn plain(key: char) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    const fn shift(key: char) -> Self {
        Self {
            shift: true,
            ..Self::plain(key)
        }
    }

    const fn ctrl(key: char) -> Self {
        Self {
            ctrl: true,
            ..Self::plain(key)
        }
    }

    const fn alt(key: char, shift: bool) -> Self {
        Self {
            alt: true,
            shift,
            ..Self::plain(key)
        }
    }

    const fn ctrl_alt(key: char, shift: bool) -> Self {
        Self {
            ctrl: true,
            ..Self::alt(key, shift)
        }
    }

    const fn ctrl_shift(key: char) -> Self {
        Self {
            shift: true,
            ..Self::ctrl(key)
        }
    }
}

/// A zoom operation around the canvas center or a preset scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Zoom {
    In,
    Out,
    Window,
    Selection,
    Actual,
}

/// Page steps and absolute image corner placements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scroll {
    Up,
    Down,
    Left,
    Right,
    TopLeft,
    BottomRight,
    TopLeftToCenter,
    BottomRightToCenter,
}

/// A command on the current document’s layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayerCommand {
    Add,
    Delete,
    Duplicate,
    MergeDown,
    SelectTop,
    SelectBottom,
    MoveTop,
    MoveBottom,
    ToggleVisibility,
    SelectAbove,
    SelectBelow,
    MoveUp,
    MoveDown,
    Properties,
}

/// An application command that can be bound to a shortcut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    File(FileAction),
    CycleDocument {
        backward: bool,
    },
    Undo,
    Redo,
    Clipboard(ClipboardCommand),
    Selection(SelectionCommand),
    Resize,
    CanvasSize,
    Rotate {
        clockwise: bool,
    },
    Flatten,
    SwitchColorSlot,
    SwapColors,
    ResetColors,
    /// Commits a live edit; with `deselect` (Enter, like Paint.NET) it then
    /// clears the selection.
    Commit {
        deselect: bool,
    },
    TogglePanel(Panel),
    ResetLayout,
    ResetPanel(Panel),
    Zoom(Zoom),
    Scroll(Scroll),
    Layer(LayerCommand),
    Tool {
        letter: char,
        reverse: bool,
    },
}

// Slint derives PartialEq for FileAction. Its fieldless variants have total equality.
impl Eq for Command {}

// These are Slint key chars. Slint's
// From<Key> conversion is non-const, so the tests verify the literal values.
const TAB: char = '\t';
const RETURN: char = '\n';
const ESCAPE: char = '\u{001b}';
const DELETE: char = '\u{007F}';
const BACKSPACE: char = '\u{0008}';
const HOME: char = '\u{F729}';
const END: char = '\u{F72B}';
const PAGE_UP: char = '\u{F72C}';
const PAGE_DOWN: char = '\u{F72D}';
const F4: char = '\u{F707}';
const F5: char = '\u{F708}';
const F6: char = '\u{F709}';
const F7: char = '\u{F70A}';
const F8: char = '\u{F70B}';

/// Non-tool bindings, with one row per exact chord.
const TABLE: &[(Chord, Command)] = &[
    (Chord::ctrl('n'), Command::File(FileAction::New)),
    (Chord::ctrl('o'), Command::File(FileAction::Open)),
    (Chord::ctrl('s'), Command::File(FileAction::Save)),
    (Chord::ctrl_shift('s'), Command::File(FileAction::SaveAs)),
    (
        Chord {
            alt: true,
            ..Chord::ctrl('s')
        },
        Command::File(FileAction::SaveAll),
    ),
    (Chord::ctrl('w'), Command::File(FileAction::Close)),
    (Chord::ctrl_shift('w'), Command::File(FileAction::CloseAll)),
    (Chord::ctrl(TAB), Command::CycleDocument { backward: false }),
    (
        Chord::ctrl_shift(TAB),
        Command::CycleDocument { backward: true },
    ),
    (
        Chord::ctrl(PAGE_DOWN),
        Command::CycleDocument { backward: false },
    ),
    (
        Chord::ctrl(PAGE_UP),
        Command::CycleDocument { backward: true },
    ),
    (Chord::plain(PAGE_UP), Command::Scroll(Scroll::Up)),
    (Chord::plain(PAGE_DOWN), Command::Scroll(Scroll::Down)),
    (Chord::shift(PAGE_UP), Command::Scroll(Scroll::Left)),
    (Chord::shift(PAGE_DOWN), Command::Scroll(Scroll::Right)),
    (Chord::plain(HOME), Command::Scroll(Scroll::Left)),
    (Chord::plain(END), Command::Scroll(Scroll::Right)),
    (Chord::shift(HOME), Command::Scroll(Scroll::TopLeft)),
    (Chord::shift(END), Command::Scroll(Scroll::BottomRight)),
    (Chord::ctrl(HOME), Command::Scroll(Scroll::TopLeftToCenter)),
    (
        Chord::ctrl(END),
        Command::Scroll(Scroll::BottomRightToCenter),
    ),
    (Chord::ctrl('z'), Command::Undo),
    (Chord::ctrl('y'), Command::Redo),
    (
        Chord::ctrl_shift('c'),
        Command::Clipboard(ClipboardCommand::CopyFlattened),
    ),
    (Chord::ctrl('c'), Command::Clipboard(ClipboardCommand::Copy)),
    (
        Chord::ctrl('v'),
        Command::Clipboard(ClipboardCommand::Paste),
    ),
    (
        Chord::ctrl_shift('v'),
        Command::Clipboard(ClipboardCommand::PasteIntoNewLayer),
    ),
    (
        Chord::ctrl_alt('v', false),
        Command::Clipboard(ClipboardCommand::PasteIntoNewImage),
    ),
    (Chord::ctrl('x'), Command::Clipboard(ClipboardCommand::Cut)),
    (
        Chord::ctrl('a'),
        Command::Selection(SelectionCommand::SelectAll),
    ),
    (
        Chord::ctrl('d'),
        Command::Selection(SelectionCommand::Deselect),
    ),
    (
        Chord::ctrl('i'),
        Command::Selection(SelectionCommand::Invert),
    ),
    (
        Chord::plain(DELETE),
        Command::Selection(SelectionCommand::Erase),
    ),
    (
        Chord::plain(BACKSPACE),
        Command::Selection(SelectionCommand::Fill),
    ),
    (
        Chord::ctrl_shift('x'),
        Command::Selection(SelectionCommand::Crop),
    ),
    (Chord::ctrl('+'), Command::Zoom(Zoom::In)),
    (Chord::ctrl('='), Command::Zoom(Zoom::In)),
    (Chord::ctrl_shift('+'), Command::Zoom(Zoom::In)),
    (Chord::ctrl('-'), Command::Zoom(Zoom::Out)),
    (Chord::ctrl('b'), Command::Zoom(Zoom::Window)),
    (Chord::ctrl_shift('b'), Command::Zoom(Zoom::Selection)),
    (Chord::ctrl('0'), Command::Zoom(Zoom::Actual)),
    (Chord::ctrl('r'), Command::Resize),
    (Chord::ctrl_shift('r'), Command::CanvasSize),
    (Chord::ctrl('h'), Command::Rotate { clockwise: true }),
    (Chord::ctrl('g'), Command::Rotate { clockwise: false }),
    (Chord::ctrl_shift('f'), Command::Flatten),
    (Chord::plain('c'), Command::SwitchColorSlot),
    (Chord::plain('x'), Command::SwapColors),
    (Chord::plain('d'), Command::ResetColors),
    (Chord::plain(RETURN), Command::Commit { deselect: true }),
    (Chord::plain(ESCAPE), Command::Commit { deselect: false }),
    (Chord::ctrl_shift('n'), Command::Layer(LayerCommand::Add)),
    (
        Chord::ctrl_shift(DELETE),
        Command::Layer(LayerCommand::Delete),
    ),
    (
        Chord::ctrl_shift('d'),
        Command::Layer(LayerCommand::Duplicate),
    ),
    (Chord::ctrl('m'), Command::Layer(LayerCommand::MergeDown)),
    (
        Chord::ctrl_alt(PAGE_UP, false),
        Command::Layer(LayerCommand::SelectTop),
    ),
    (
        Chord::ctrl_alt(PAGE_DOWN, false),
        Command::Layer(LayerCommand::SelectBottom),
    ),
    (
        Chord::ctrl_alt(PAGE_UP, true),
        Command::Layer(LayerCommand::MoveTop),
    ),
    (
        Chord::ctrl_alt(PAGE_DOWN, true),
        Command::Layer(LayerCommand::MoveBottom),
    ),
    (
        Chord::ctrl(','),
        Command::Layer(LayerCommand::ToggleVisibility),
    ),
    (
        Chord::alt(PAGE_UP, false),
        Command::Layer(LayerCommand::SelectAbove),
    ),
    (
        Chord::alt(PAGE_DOWN, false),
        Command::Layer(LayerCommand::SelectBelow),
    ),
    (
        Chord::alt(PAGE_UP, true),
        Command::Layer(LayerCommand::MoveUp),
    ),
    (
        Chord::alt(PAGE_DOWN, true),
        Command::Layer(LayerCommand::MoveDown),
    ),
    (Chord::plain(F4), Command::Layer(LayerCommand::Properties)),
    (Chord::plain(F5), Command::TogglePanel(Panel::Tools)),
    (Chord::ctrl_shift(F5), Command::ResetPanel(Panel::Tools)),
    (Chord::plain(F6), Command::TogglePanel(Panel::History)),
    (Chord::ctrl_shift(F6), Command::ResetPanel(Panel::History)),
    (Chord::plain(F7), Command::TogglePanel(Panel::Layers)),
    (Chord::ctrl_shift(F7), Command::ResetPanel(Panel::Layers)),
    (Chord::plain(F8), Command::TogglePanel(Panel::Colors)),
    (Chord::ctrl_shift(F8), Command::ResetPanel(Panel::Colors)),
];

// ToolId declares the letters and orders each group contiguously.
fn bindings() -> impl Iterator<Item = (Chord, Command)> {
    let tool_letters = ToolId::ALL
        .chunk_by(|left, right| left.shortcut() == right.shortcut())
        .filter_map(|group| group.first().map(|id| id.shortcut()));
    TABLE.iter().copied().chain(tool_letters.flat_map(|letter| {
        [false, true].map(|reverse| {
            (
                Chord {
                    shift: reverse,
                    ..Chord::plain(letter)
                },
                Command::Tool { letter, reverse },
            )
        })
    }))
}

/// Looks up an exact chord in the table.
pub(crate) fn command(chord: Chord) -> Option<Command> {
    bindings().find_map(|(key, command)| (key == chord).then_some(command))
}

/// Returns the first chord bound to a command, for tooltips and menus.
pub(crate) fn chord_for(command: Command) -> Option<Chord> {
    bindings().find_map(|(chord, bound)| (bound == command).then_some(chord))
}

const REPEAT_TIMEOUT: Duration = Duration::from_secs(1);

fn repeated_corner(chord: Chord, previous: &Cell<Option<(char, Instant)>>, now: Instant) -> Chord {
    let last = previous.take();
    if chord == Chord::plain(HOME) || chord == Chord::plain(END) {
        if last
            .is_some_and(|(key, at)| key == chord.key && now.duration_since(at) <= REPEAT_TIMEOUT)
        {
            return Chord::shift(chord.key);
        }
        previous.set(Some((chord.key, now)));
    }
    chord
}

#[derive(Clone, Copy)]
struct ToolCycle {
    letter: char,
    at: Instant,
    index: usize,
}

fn cycle_tool(
    group: &[ToolId],
    previous: Option<ToolCycle>,
    active: Option<ToolId>,
    letter: char,
    reverse: bool,
    now: Instant,
) -> Option<(ToolId, ToolCycle)> {
    let last = group.len().checked_sub(1)?;
    let active_index = previous
        .filter(|press| press.letter == letter && now.duration_since(press.at) <= REPEAT_TIMEOUT)
        .and_then(|press| {
            let active = active?;
            if group.get(press.index) == Some(&active) {
                Some(press.index)
            } else {
                group.iter().position(|&tool| tool == active)
            }
        });
    let index = match (active_index, reverse) {
        (Some(index), false) => (index + 1) % group.len(),
        (Some(index), true) => index.checked_sub(1).unwrap_or(last),
        (None, false) => 0,
        (None, true) => last,
    };
    Some((
        *group.get(index)?,
        ToolCycle {
            letter,
            at: now,
            index,
        },
    ))
}

fn implemented_group(letter: char) -> Vec<ToolId> {
    ToolId::ALL
        .into_iter()
        .filter(|&id| id.shortcut() == letter && tool_for(id).is_some())
        .collect()
}

/// Localized names for modifiers and non-printing keys.
pub(crate) struct KeyNames<'a> {
    pub(crate) ctrl: &'a str,
    pub(crate) shift: &'a str,
    pub(crate) alt: &'a str,
    pub(crate) enter: &'a str,
    pub(crate) escape: &'a str,
    pub(crate) tab: &'a str,
    pub(crate) delete: &'a str,
    pub(crate) backspace: &'a str,
    pub(crate) page_up: &'a str,
    pub(crate) page_down: &'a str,
}

/// Formats the first binding for a command, or returns None when it is unbound.
pub(crate) fn label(command: Command, names: &KeyNames<'_>) -> Option<String> {
    chord_for(command).map(|chord| format_label(chord, names, cfg!(target_os = "macos")))
}

fn format_label(chord: Chord, names: &KeyNames<'_>, macos: bool) -> String {
    let key = match chord.key {
        RETURN => names.enter.to_owned(),
        ESCAPE => names.escape.to_owned(),
        TAB => names.tab.to_owned(),
        DELETE => names.delete.to_owned(),
        BACKSPACE => names.backspace.to_owned(),
        PAGE_UP => names.page_up.to_owned(),
        PAGE_DOWN => names.page_down.to_owned(),
        F4 => "F4".to_owned(),
        F5 => "F5".to_owned(),
        F6 => "F6".to_owned(),
        F7 => "F7".to_owned(),
        F8 => "F8".to_owned(),
        key => key.to_uppercase().to_string(),
    };
    let (modifiers, separator) = if macos {
        (
            [(chord.alt, "⌥"), (chord.shift, "⇧"), (chord.ctrl, "⌘")],
            "",
        )
    } else {
        (
            [
                (chord.ctrl, names.ctrl),
                (chord.alt, names.alt),
                (chord.shift, names.shift),
            ],
            "+",
        )
    };
    let mut label = String::new();
    for (present, modifier) in modifiers {
        if present {
            label.push_str(modifier);
            label.push_str(separator);
        }
    }
    label.push_str(&key);
    label
}

/// Uses Slint's private API to keep canvas shortcuts from handling Home and End
/// when they bubble out of focused text inputs on macOS. ADR 0006 tracks this
/// dependency for Slint upgrades.
fn text_input_has_focus(window: &slint::Window) -> bool {
    slint::private_unstable_api::re_exports::WindowInner::from_pub(window).text_input_focused()
}

fn clipboard_pixels(image: ClipImage) -> Result<PixelStore, hoshi_core::Error> {
    let (width, height, colors) = image.parts();
    // Populate tiles directly so we don't need a second full RGBA buffer.
    let mut pixels = PixelStore::new(width, height, Color::TRANSPARENT);
    for (y, row) in (0..height).zip(colors.chunks_exact(width as usize)) {
        for (x, &color) in (0..width).zip(row) {
            pixels.set(x, y, color)?;
        }
    }
    Ok(pixels)
}

fn clipboard_enabled(ui: &AppWindow, command: ClipboardCommand) -> bool {
    !ui.get_modal_visible()
        && (ui.get_has_document() || command == ClipboardCommand::PasteIntoNewImage)
}

fn paste(
    ui: &AppWindow,
    state: &SharedController,
    command: ClipboardCommand,
    text: &crate::localization::Localizer,
    content: Result<ClipContent, ClipboardError>,
) {
    let translations = ui.global::<crate::Translations>();
    let message = match content {
        Ok(ClipContent::Image(image)) => {
            if command == ClipboardCommand::PasteIntoNewImage {
                crate::update_workspace(&ui.as_weak(), state, |workspace| {
                    let pixels =
                        clipboard_pixels(image).map_err(hoshi_controller::ControllerError::from)?;
                    Ok(workspace.new_image_from_pixels(&pixels)?)
                });
                return;
            }
            let pixels = clipboard_pixels(image);
            crate::update(&ui.as_weak(), state, |active| {
                let pixels = pixels?;
                if command == ClipboardCommand::PasteIntoNewLayer {
                    let number = (active.document().layers().len() + 1).to_string();
                    let name = text.format("layer_numbered", &[("number", &number)]);
                    active.paste_into_new_layer(&pixels, &name)
                } else {
                    active.paste(&pixels)
                }
            });
            return;
        }
        Ok(ClipContent::Text(_) | ClipContent::Empty) => {
            translations.get_error_clipboard_no_image()
        }
        Err(ClipboardError::MemoryLimit) => translations.get_error_memory_limit(),
        Err(_) => translations.get_error_clipboard_read(),
    };
    report_clipboard_error(ui, state, message);
}

fn bind_clipboard(ui: &AppWindow, state: SharedController, clipboard: RefCell<Box<dyn Clipboard>>) {
    let weak = ui.as_weak();
    // The callback owns the selected catalog for its lifetime.
    let text = state.borrow().text().clone();
    ui.on_clipboard_command(move |command| {
        let Some(ui) = weak.upgrade() else { return };
        if !clipboard_enabled(&ui, command) {
            return;
        }
        if matches!(
            command,
            ClipboardCommand::Paste
                | ClipboardCommand::PasteIntoNewLayer
                | ClipboardCommand::PasteIntoNewImage
        ) {
            if command == ClipboardCommand::PasteIntoNewImage
                && state.borrow().tabs().len() >= crate::workspace::MAX_DOCUMENTS
            {
                crate::update_workspace(&weak, &state, |_| {
                    Err(crate::workspace::WorkspaceError::DocumentLimit)
                });
                return;
            }
            let content = clipboard.borrow_mut().read();
            paste(&ui, &state, command, &text, content);
            return;
        }
        let copied = {
            let mut workspace = state.borrow_mut();
            let Some(active) = workspace.active_mut() else {
                return;
            };
            if command == ClipboardCommand::CopyFlattened {
                active.copy_flattened()
            } else {
                active.copy()
            }
        };
        // Release both pixel buffers before cut reserves its own copy.
        let result = match copied {
            Ok(pixels) => {
                let image = ClipImage::new(pixels.width(), pixels.height(), pixels.iter().copied());
                drop(pixels);
                image.and_then(|image| clipboard.borrow_mut().write_image(&image, None))
            }
            Err(error) => {
                let message = crate::error_text::controller(state.borrow().text(), &error);
                report_clipboard_error(&ui, &state, message.into());
                return;
            }
        };
        if let Err(error) = result {
            let translations = ui.global::<crate::Translations>();
            let message = match error {
                ClipboardError::MemoryLimit => translations.get_error_memory_limit(),
                _ => translations.get_error_clipboard_write(),
            };
            report_clipboard_error(&ui, &state, message);
            return;
        }
        crate::update(&weak, &state, |active| match command {
            ClipboardCommand::Cut => active.cut().map(drop),
            _ => Ok(()),
        });
    });
}

fn report_clipboard_error(ui: &AppWindow, state: &SharedController, message: SharedString) {
    crate::refresh_workspace(ui, state);
    crate::panel_hosts::close_adjustment_panels(ui);
    ui.set_file_error(message.clone());
    ui.set_status(message);
}

/// Sends an unhandled main-window key through the shortcut table.
pub(crate) fn bind(
    ui: &AppWindow,
    controller: SharedController,
    clock: impl Fn() -> Instant + Copy + 'static,
    clipboard: Box<dyn Clipboard>,
) {
    bind_clipboard(ui, controller.clone(), RefCell::new(clipboard));
    let weak = ui.as_weak();
    let navigation = controller.clone();
    ui.on_selection_command(move |command| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if ui.get_modal_visible() || !ui.get_has_document() {
            return;
        }
        // Release the edit borrow before update refreshes the window and reports errors.
        let result = {
            let mut workspace = controller.borrow_mut();
            let Some(active) = workspace.active_mut() else {
                return;
            };
            match command {
                SelectionCommand::SelectAll => active.select_all(),
                SelectionCommand::Deselect => active.deselect_all(),
                SelectionCommand::Invert => active.invert_selection(),
                SelectionCommand::Erase => active.erase_selection(),
                SelectionCommand::Fill => active.fill_selection(),
                SelectionCommand::Crop => active.crop_to_selection(),
            }
        };
        crate::update(&weak, &controller, |_| result);
    });
    let weak = ui.as_weak();
    let state = navigation.clone();
    ui.on_reset_layout(move || {
        if let Some(ui) = weak.upgrade()
            && !ui.get_modal_visible()
        {
            run(&ui, Command::ResetLayout, &Cell::new(None), &state, clock());
        }
    });
    let weak = ui.as_weak();
    let cycle = Cell::new(None);
    let corner = Cell::new(None);
    ui.on_shortcut(move |text, control, shift, alt, meta| {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        let text = crate::key_position::resolve(&text, crate::key_position::take_last_position());
        let Some(chord) = Chord::from_event(&text, control, shift, alt, meta) else {
            corner.set(None);
            return false;
        };
        if ui.get_modal_visible() || (chord.canvas_only() && text_input_has_focus(ui.window())) {
            corner.set(None);
            return false;
        }
        let now = clock();
        command(repeated_corner(chord, &corner, now))
            .is_some_and(|command| run(&ui, command, &cycle, &navigation, now))
    });
}

/// Keeps clipboard keys in the originating panel when editing text.
pub(crate) fn forward_from<T: ComponentHandle + 'static>(
    main: slint::Weak<AppWindow>,
    source: slint::Weak<T>,
) -> impl Fn(SharedString, bool, bool, bool, bool) -> bool + 'static {
    let forward = forward(main);
    move |text, control, shift, alt, meta| {
        if (control || meta)
            && source
                .upgrade()
                .is_some_and(|panel| text_input_has_focus(panel.window()))
        {
            let resolved =
                crate::key_position::resolve(&text, crate::key_position::take_last_position());
            if matches!(
                Chord::from_event(&resolved, control, shift, alt, meta).and_then(command),
                Some(Command::Clipboard(_))
            ) {
                return false;
            }
            return forward(resolved.as_ref().into(), control, shift, alt, meta);
        }
        forward(text, control, shift, alt, meta)
    }
}

/// Forwards a secondary window's unhandled keys to the main window's dispatcher.
pub(crate) fn forward(
    main: slint::Weak<AppWindow>,
) -> impl Fn(SharedString, bool, bool, bool, bool) -> bool + 'static {
    move |text, control, shift, alt, meta| {
        if Chord::from_event(&text, control, shift, alt, meta).is_some_and(Chord::canvas_only) {
            return false;
        }
        main.upgrade()
            .is_some_and(|ui| ui.invoke_shortcut(text, control, shift, alt, meta))
    }
}

fn run(
    ui: &AppWindow,
    command: Command,
    cycle: &Cell<Option<ToolCycle>>,
    controller: &SharedController,
    now: Instant,
) -> bool {
    match command {
        Command::Tool { letter, reverse } => {
            return run_tool(ui, cycle, letter, reverse, now);
        }
        Command::File(action) => ui.invoke_file_action(action),
        Command::CycleDocument { backward } => ui.invoke_cycle_document(backward),
        Command::Undo => ui.invoke_action(0),
        Command::Redo => ui.invoke_action(1),
        Command::Clipboard(command) => {
            if !clipboard_enabled(ui, command) || text_input_has_focus(ui.window()) {
                return false;
            }
            ui.invoke_clipboard_command(command);
        }
        Command::Selection(selection) => {
            if !ui.get_has_document()
                || (!ui.get_has_selection()
                    && !matches!(
                        selection,
                        SelectionCommand::SelectAll | SelectionCommand::Invert
                    ))
            {
                return false;
            }
            ui.invoke_selection_command(selection);
        }
        Command::Commit { deselect } => {
            ui.invoke_action(2);
            // The commit refreshes has-selection, so a Rectangle Select commit
            // that already deselected does not add a second history entry.
            if deselect && ui.get_has_document() && ui.get_has_selection() {
                ui.invoke_selection_command(SelectionCommand::Deselect);
            }
        }
        Command::Resize | Command::CanvasSize => {
            if !ui.get_has_document() {
                return false;
            }
            let dialog = if command == Command::Resize {
                ImageDialog::Resize
            } else {
                ImageDialog::CanvasSize
            };
            ui.invoke_show_image_settings(dialog);
        }
        Command::Rotate { clockwise } => {
            if !ui.get_has_document() {
                return false;
            }
            ui.invoke_image_command(if clockwise { 2 } else { 3 });
        }
        Command::Flatten => ui.invoke_image_command(5),
        Command::SwitchColorSlot => ui.invoke_select_color_slot(1 - ui.get_color_slot()),
        Command::SwapColors => ui.invoke_swap_colors(),
        Command::ResetColors => ui.invoke_reset_colors(),
        Command::TogglePanel(panel) => toggle_panel(ui, panel),
        Command::ResetLayout => layout::reset(ui, None),
        Command::ResetPanel(panel) => layout::reset(ui, Some(panel)),
        Command::Layer(layer) => return run_layer(ui, layer),
        Command::Scroll(scroll) => return run_scroll(ui, controller, scroll),
        Command::Zoom(zoom) => {
            if !ui.get_has_document() {
                return false;
            }
            match zoom {
                Zoom::In | Zoom::Out => ui.invoke_zoom_step(
                    ui.get_canvas_width() / 2.,
                    ui.get_canvas_height() / 2.,
                    zoom == Zoom::In,
                ),
                Zoom::Window => ui.invoke_fit_canvas(),
                Zoom::Selection => ui.invoke_zoom_to_selection(),
                Zoom::Actual => ui.invoke_action(4),
            }
        }
    }
    true
}

fn run_scroll(ui: &AppWindow, controller: &SharedController, scroll: Scroll) -> bool {
    if !ui.get_has_document() {
        return false;
    }
    let w = f64::from(ui.get_canvas_width());
    let h = f64::from(ui.get_canvas_height());
    crate::update(&ui.as_weak(), controller, |c| {
        let anchor = match scroll {
            Scroll::Up => return c.pan(0., 0.9 * h),
            Scroll::Down => return c.pan(0., -0.9 * h),
            Scroll::Left => return c.pan(0.9 * w, 0.),
            Scroll::Right => return c.pan(-0.9 * w, 0.),
            Scroll::TopLeft => ScrollAnchor::TopLeft,
            Scroll::BottomRight => ScrollAnchor::BottomRight,
            Scroll::TopLeftToCenter => ScrollAnchor::TopLeftToCenter,
            Scroll::BottomRightToCenter => ScrollAnchor::BottomRightToCenter,
        };
        c.scroll_to(anchor, w, h)
    });
    true
}

fn run_tool(
    ui: &AppWindow,
    cycle: &Cell<Option<ToolCycle>>,
    letter: char,
    reverse: bool,
    now: Instant,
) -> bool {
    if !ui.get_has_document() {
        return false;
    }
    let group = implemented_group(letter);
    let active = ToolId::from_key(ui.get_selected_tool().as_str());
    let Some((tool, press)) = cycle_tool(&group, cycle.get(), active, letter, reverse, now) else {
        // An unavailable tool letter still breaks a sequence of repeated letters.
        cycle.set(None);
        return false;
    };
    cycle.set(Some(press));
    ui.invoke_choose_tool(tool.key().into());
    true
}

fn run_layer(ui: &AppWindow, command: LayerCommand) -> bool {
    if !ui.get_has_document() {
        return false;
    }
    match command {
        LayerCommand::Add if ui.get_layers_can_add() => ui.invoke_layer_add(),
        LayerCommand::Delete if ui.get_layers_can_delete() => ui.invoke_layer_delete(),
        LayerCommand::Duplicate if ui.get_layers_can_add() => ui.invoke_layer_duplicate(),
        LayerCommand::MergeDown if ui.get_layers_can_merge() => ui.invoke_layer_merge(),
        LayerCommand::SelectTop if ui.get_layers_can_up() => ui.invoke_layer_select_top(),
        LayerCommand::SelectBottom if ui.get_layers_can_down() => ui.invoke_layer_select_bottom(),
        LayerCommand::MoveTop if ui.get_layers_can_up() => ui.invoke_layer_move_top(),
        LayerCommand::MoveBottom if ui.get_layers_can_down() => ui.invoke_layer_move_bottom(),
        LayerCommand::MoveUp if ui.get_layers_can_up() => ui.invoke_layer_up(),
        LayerCommand::MoveDown if ui.get_layers_can_down() => ui.invoke_layer_down(),
        LayerCommand::Properties => ui.invoke_show_layer_properties(),
        LayerCommand::ToggleVisibility | LayerCommand::SelectAbove | LayerCommand::SelectBelow => {
            return navigate_layer(ui, command);
        }
        _ => return false,
    }
    true
}

fn navigate_layer(ui: &AppWindow, command: LayerCommand) -> bool {
    let Some(row) = ui.get_layers_rows().iter().find(|row| row.selected) else {
        return false;
    };
    match command {
        LayerCommand::ToggleVisibility => ui.invoke_layer_visible(row.index, !row.visible),
        LayerCommand::SelectAbove if ui.get_layers_can_up() => {
            ui.invoke_layer_select(row.index + 1)
        }
        LayerCommand::SelectBelow if ui.get_layers_can_down() => {
            ui.invoke_layer_select(row.index - 1)
        }
        _ => return false,
    }
    true
}

fn toggle_panel(ui: &AppWindow, panel: Panel) {
    match panel {
        Panel::Tools => {
            if ui.get_tools_visible() {
                ui.invoke_close_tools();
            } else {
                ui.invoke_show_tools();
            }
        }
        Panel::History => {
            if ui.get_history_visible() {
                ui.invoke_close_history();
            } else {
                ui.invoke_show_history();
            }
        }
        Panel::Layers => {
            if ui.get_layers_visible() {
                ui.invoke_close_layers();
            } else {
                ui.invoke_show_layers();
            }
        }
        Panel::Colors => {
            if ui.get_colors_visible() {
                ui.invoke_close_colors();
            } else {
                ui.invoke_show_colors();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::Key;

    #[test]
    fn paste_into_new_image_skips_clipboard_read_at_document_limit() {
        struct UnusedClipboard;

        impl Clipboard for UnusedClipboard {
            fn read(&mut self) -> Result<ClipContent, ClipboardError> {
                panic!("unexpected clipboard read");
            }

            fn write_image(
                &mut self,
                _: &ClipImage,
                _: Option<&str>,
            ) -> Result<(), ClipboardError> {
                panic!("unexpected clipboard write");
            }
        }

        i_slint_backend_testing::init_no_event_loop();
        let app = crate::create_app_with_clipboard(Box::new(UnusedClipboard)).unwrap();
        {
            let mut workspace = app.controller.borrow_mut();
            for _ in workspace.tabs().len()..crate::workspace::MAX_DOCUMENTS {
                workspace.new_image(1, 1, 96., Color::TRANSPARENT).unwrap();
            }
        }
        crate::refresh_workspace(&app.ui, &app.controller);
        app.ui
            .invoke_clipboard_command(ClipboardCommand::PasteIntoNewImage);
        assert_eq!(
            app.ui.get_status(),
            crate::describe_error(&crate::workspace::WorkspaceError::DocumentLimit)
        );
    }

    const ENGLISH: KeyNames<'_> = KeyNames {
        ctrl: "Ctrl",
        shift: "Shift",
        alt: "Alt",
        enter: "Enter",
        escape: "Esc",
        tab: "Tab",
        delete: "Del",
        backspace: "Backspace",
        page_up: "PgUp",
        page_down: "PgDn",
    };

    #[test]
    fn tool_bindings_select_only_implemented_tools() {
        let now = Instant::now();
        for (letter, expected) in [
            ('m', ToolId::MovePixels),
            ('s', ToolId::RectangleSelect),
            ('f', ToolId::PaintBucket),
            ('b', ToolId::Paintbrush),
            ('e', ToolId::Eraser),
            ('p', ToolId::Pencil),
            ('k', ToolId::ColorPicker),
            ('h', ToolId::Pan),
            ('o', ToolId::LineCurve),
        ] {
            let group = implemented_group(letter);
            let (tool, previous) = cycle_tool(&group, None, None, letter, false, now).unwrap();
            assert_eq!(tool, expected);
            let repeated = cycle_tool(&group, Some(previous), Some(tool), letter, false, now);
            assert_eq!(
                repeated.unwrap().0,
                match letter {
                    'o' => ToolId::Shapes,
                    's' => ToolId::EllipseSelect,
                    _ => expected,
                }
            );
        }
        for letter in ['z', 'g', 'l', 'r', 't'] {
            let group = implemented_group(letter);
            assert!(cycle_tool(&group, None, None, letter, false, now).is_none());
        }
    }

    #[test]
    fn only_consecutive_matching_corner_keys_within_the_timeout_align() {
        let last = Cell::new(None);
        let now = Instant::now();
        let home = Chord::plain(HOME);
        let end = Chord::plain(END);
        assert_eq!(repeated_corner(home, &last, now), home);
        assert_eq!(repeated_corner(end, &last, now), end);
        let late = now + REPEAT_TIMEOUT + Duration::from_millis(1);
        assert_eq!(repeated_corner(end, &last, late), end);
        assert_eq!(
            repeated_corner(end, &last, late + REPEAT_TIMEOUT),
            Chord::shift(END)
        );
    }

    #[test]
    fn repeated_tool_letters_cycle_from_the_active_tool_and_reset_after_timeout() {
        use ToolId::{LineCurve, Shapes};

        let now = Instant::now();
        let group = [LineCurve, Shapes];
        let choose = |previous, active, reverse, millis| {
            cycle_tool(
                &group,
                previous,
                active,
                'o',
                reverse,
                now + Duration::from_millis(millis),
            )
            .unwrap()
        };
        let (first, press) = choose(None, Some(Shapes), false, 0);
        assert_eq!(first, LineCurve);
        let (second, second_press) = choose(Some(press), Some(first), false, 1000);
        assert_eq!(second, Shapes);
        assert_eq!(
            choose(Some(second_press), Some(second), false, 1100).0,
            LineCurve
        );
        assert_eq!(choose(Some(press), Some(first), false, 1200).0, LineCurve);
        assert_eq!(choose(Some(press), Some(first), true, 500).0, Shapes);
        assert_eq!(choose(Some(press), Some(Shapes), true, 500).0, LineCurve);
        assert_eq!(
            choose(Some(press), Some(ToolId::Pan), false, 500).0,
            LineCurve
        );
        assert_eq!(choose(None, None, true, 0).0, Shapes);
        let other_letter = ToolCycle {
            letter: 'b',
            ..press
        };
        assert_eq!(
            choose(Some(other_letter), Some(first), false, 500).0,
            LineCurve
        );
    }

    #[test]
    fn labels_format_the_first_table_binding_on_each_platform() {
        let bindings = [
            (Command::Undo, "Ctrl+Z", "⌘Z"),
            (
                Command::Selection(SelectionCommand::SelectAll),
                "Ctrl+A",
                "⌘A",
            ),
            (
                Command::Selection(SelectionCommand::Deselect),
                "Ctrl+D",
                "⌘D",
            ),
            (Command::Selection(SelectionCommand::Invert), "Ctrl+I", "⌘I"),
            (Command::Selection(SelectionCommand::Erase), "Del", "Del"),
            (
                Command::Selection(SelectionCommand::Fill),
                "Backspace",
                "Backspace",
            ),
            (
                Command::Selection(SelectionCommand::Crop),
                "Ctrl+Shift+X",
                "⇧⌘X",
            ),
            (Command::Layer(LayerCommand::Add), "Ctrl+Shift+N", "⇧⌘N"),
            (
                Command::Layer(LayerCommand::MoveUp),
                "Alt+Shift+PgUp",
                "⌥⇧PgUp",
            ),
            (Command::Layer(LayerCommand::MergeDown), "Ctrl+M", "⌘M"),
            (
                Command::Layer(LayerCommand::SelectTop),
                "Ctrl+Alt+PgUp",
                "⌥⌘PgUp",
            ),
            (
                Command::Layer(LayerCommand::SelectBottom),
                "Ctrl+Alt+PgDn",
                "⌥⌘PgDn",
            ),
            (
                Command::Layer(LayerCommand::MoveTop),
                "Ctrl+Alt+Shift+PgUp",
                "⌥⇧⌘PgUp",
            ),
            (
                Command::Layer(LayerCommand::MoveBottom),
                "Ctrl+Alt+Shift+PgDn",
                "⌥⇧⌘PgDn",
            ),
            (Command::Layer(LayerCommand::Properties), "F4", "F4"),
            (Command::Zoom(Zoom::In), "Ctrl++", "⌘+"),
            (Command::File(FileAction::SaveAs), "Ctrl+Shift+S", "⇧⌘S"),
            (Command::File(FileAction::SaveAll), "Ctrl+Alt+S", "⌥⌘S"),
            (
                Command::CycleDocument { backward: false },
                "Ctrl+Tab",
                "⌘Tab",
            ),
            (Command::Commit { deselect: true }, "Enter", "Enter"),
            (Command::SwitchColorSlot, "C", "C"),
            (Command::SwapColors, "X", "X"),
            (
                Command::Tool {
                    letter: 'b',
                    reverse: false,
                },
                "B",
                "B",
            ),
            (
                Command::Tool {
                    letter: 'b',
                    reverse: true,
                },
                "Shift+B",
                "⇧B",
            ),
        ];
        for (command, other, macos) in bindings {
            let chord = chord_for(command).unwrap();
            assert_eq!(format_label(chord, &ENGLISH, false), other);
            assert_eq!(format_label(chord, &ENGLISH, true), macos);
            let expected = if cfg!(target_os = "macos") {
                macos
            } else {
                other
            };
            assert_eq!(label(command, &ENGLISH).as_deref(), Some(expected));
        }
        assert_eq!(label(Command::File(FileAction::Exit), &ENGLISH), None);
    }

    #[test]
    fn labels_use_localized_key_names() {
        let spanish = KeyNames {
            shift: "Mayús",
            delete: "Supr",
            enter: "Intro",
            ..ENGLISH
        };
        let save_as = chord_for(Command::File(FileAction::SaveAs)).unwrap();
        let delete = chord_for(Command::Layer(LayerCommand::Delete)).unwrap();
        assert_eq!(format_label(delete, &spanish, false), "Ctrl+Mayús+Supr");
        let commit = chord_for(Command::Commit { deselect: true }).unwrap();
        assert_eq!(format_label(save_as, &spanish, false), "Ctrl+Mayús+S");
        assert_eq!(format_label(commit, &spanish, false), "Intro");
        assert_eq!(format_label(Chord::plain(ESCAPE), &spanish, false), "Esc");
    }

    #[test]
    fn menu_shortcuts_match_the_command_table() {
        let commands = [
            ("menu-new", Command::File(FileAction::New)),
            ("menu-open", Command::File(FileAction::Open)),
            ("menu-save", Command::File(FileAction::Save)),
            ("menu-save-as", Command::File(FileAction::SaveAs)),
            ("menu-save-all", Command::File(FileAction::SaveAll)),
            ("menu-close", Command::File(FileAction::Close)),
            ("menu-close-all", Command::File(FileAction::CloseAll)),
            ("menu-undo", Command::Undo),
            ("menu-redo", Command::Redo),
            (
                "menu-copy-flattened",
                Command::Clipboard(ClipboardCommand::CopyFlattened),
            ),
            ("menu-copy", Command::Clipboard(ClipboardCommand::Copy)),
            ("menu-paste", Command::Clipboard(ClipboardCommand::Paste)),
            (
                "menu-paste-into-new-layer",
                Command::Clipboard(ClipboardCommand::PasteIntoNewLayer),
            ),
            (
                "menu-paste-into-new-image",
                Command::Clipboard(ClipboardCommand::PasteIntoNewImage),
            ),
            ("menu-cut", Command::Clipboard(ClipboardCommand::Cut)),
            (
                "menu-select-all",
                Command::Selection(SelectionCommand::SelectAll),
            ),
            (
                "menu-deselect",
                Command::Selection(SelectionCommand::Deselect),
            ),
            (
                "menu-invert-selection",
                Command::Selection(SelectionCommand::Invert),
            ),
            (
                "menu-erase-selection",
                Command::Selection(SelectionCommand::Erase),
            ),
            (
                "menu-fill-selection",
                Command::Selection(SelectionCommand::Fill),
            ),
            (
                "menu-crop-to-selection",
                Command::Selection(SelectionCommand::Crop),
            ),
            ("menu-zoom-in", Command::Zoom(Zoom::In)),
            ("menu-zoom-out", Command::Zoom(Zoom::Out)),
            ("menu-zoom-window", Command::Zoom(Zoom::Window)),
            ("menu-zoom-selection", Command::Zoom(Zoom::Selection)),
            ("menu-actual-size", Command::Zoom(Zoom::Actual)),
            ("menu-resize", Command::Resize),
            ("menu-canvas-size", Command::CanvasSize),
            ("menu-rotate-clockwise", Command::Rotate { clockwise: true }),
            (
                "menu-rotate-counter-clockwise",
                Command::Rotate { clockwise: false },
            ),
            ("menu-flatten", Command::Flatten),
            ("menu-layer-add", Command::Layer(LayerCommand::Add)),
            ("menu-layer-delete", Command::Layer(LayerCommand::Delete)),
            (
                "menu-layer-duplicate",
                Command::Layer(LayerCommand::Duplicate),
            ),
            (
                "menu-layer-visibility",
                Command::Layer(LayerCommand::ToggleVisibility),
            ),
            (
                "menu-layer-above",
                Command::Layer(LayerCommand::SelectAbove),
            ),
            (
                "menu-layer-below",
                Command::Layer(LayerCommand::SelectBelow),
            ),
            ("menu-layer-merge", Command::Layer(LayerCommand::MergeDown)),
            ("menu-layer-top", Command::Layer(LayerCommand::SelectTop)),
            (
                "menu-layer-bottom",
                Command::Layer(LayerCommand::SelectBottom),
            ),
            ("menu-layer-move-top", Command::Layer(LayerCommand::MoveTop)),
            (
                "menu-layer-move-bottom",
                Command::Layer(LayerCommand::MoveBottom),
            ),
            ("menu-layer-move-up", Command::Layer(LayerCommand::MoveUp)),
            (
                "menu-layer-move-down",
                Command::Layer(LayerCommand::MoveDown),
            ),
            (
                "menu-layer-properties",
                Command::Layer(LayerCommand::Properties),
            ),
        ];
        let ui = include_str!("../ui/main-window.slint");
        let reset = ui
            .split("MenuItem {")
            .find(|item| item.contains("title: Translations.menu-reset-layout;"))
            .unwrap()
            .split('}')
            .next()
            .unwrap();
        assert!(!reset.contains("shortcut:"));
        assert_eq!(chord_for(Command::ResetLayout), None);
        let menus: Vec<_> = ui
            .split("MenuItem {")
            .filter_map(|item| {
                let (item, keys) = item.split_once("@keys(")?;
                let title = item
                    .split_once("title: Translations.")
                    .unwrap()
                    .1
                    .split_once(';')
                    .unwrap()
                    .0
                    .trim();
                let parts = keys.split_once(')').unwrap().0.split('+').map(str::trim);
                let mut parts = parts.rev();
                let key = match parts.next()? {
                    "Plus" => "+",
                    "HyphenMinus" => "-",
                    "Comma" => ",",
                    "Delete" => &char::from(Key::Delete).to_string(),
                    "Backspace" => &char::from(Key::Backspace).to_string(),
                    "PageUp" => &char::from(Key::PageUp).to_string(),
                    "PageDown" => &char::from(Key::PageDown).to_string(),
                    "F4" => &char::from(Key::F4).to_string(),
                    key => key.trim_matches('"'),
                };
                let (mut ctrl, mut shift, mut alt) = (false, false, false);
                for modifier in parts {
                    match modifier {
                        "Control" => ctrl = true,
                        "Shift" => shift = true,
                        "Alt" => alt = true,
                        _ => panic!("unexpected menu modifier {modifier}"),
                    }
                }
                Some((
                    title,
                    Chord::from_event(key, ctrl, shift, alt, false).unwrap(),
                ))
            })
            .collect();
        assert_eq!(menus.len(), commands.len());
        for (title, command) in commands {
            let actual = menus
                .iter()
                .find_map(|&(candidate, chord)| (candidate == title).then_some(chord));
            assert_eq!(actual, Some(chord_for(command).unwrap()), "{title}");
        }
    }

    #[test]
    fn every_existing_shortcut_maps_to_its_command() {
        let delete = char::from(Key::Delete).to_string();
        let backspace = char::from(Key::Backspace).to_string();
        let tab = String::from(char::from(Key::Tab));
        let page_up = char::from(Key::PageUp).to_string();
        let page_down = char::from(Key::PageDown).to_string();
        let home = char::from(Key::Home).to_string();
        let end = char::from(Key::End).to_string();
        let enter = String::from(char::from(Key::Return));
        let escape = String::from(char::from(Key::Escape));
        let bindings = [
            ("n", true, false, false, Command::File(FileAction::New)),
            ("O", true, false, false, Command::File(FileAction::Open)),
            ("s", true, false, false, Command::File(FileAction::Save)),
            ("S", true, true, false, Command::File(FileAction::SaveAs)),
            ("s", true, false, true, Command::File(FileAction::SaveAll)),
            ("w", true, false, false, Command::File(FileAction::Close)),
            ("W", true, true, false, Command::File(FileAction::CloseAll)),
            (
                &tab,
                true,
                false,
                false,
                Command::CycleDocument { backward: false },
            ),
            (
                &tab,
                true,
                true,
                false,
                Command::CycleDocument { backward: true },
            ),
            (
                &page_down,
                true,
                false,
                false,
                Command::CycleDocument { backward: false },
            ),
            (
                &page_up,
                true,
                false,
                false,
                Command::CycleDocument { backward: true },
            ),
            (&page_up, false, false, false, Command::Scroll(Scroll::Up)),
            (
                &page_down,
                false,
                false,
                false,
                Command::Scroll(Scroll::Down),
            ),
            (&page_up, false, true, false, Command::Scroll(Scroll::Left)),
            (
                &page_down,
                false,
                true,
                false,
                Command::Scroll(Scroll::Right),
            ),
            (&home, false, false, false, Command::Scroll(Scroll::Left)),
            (&end, false, false, false, Command::Scroll(Scroll::Right)),
            (&home, false, true, false, Command::Scroll(Scroll::TopLeft)),
            (
                &end,
                false,
                true,
                false,
                Command::Scroll(Scroll::BottomRight),
            ),
            (
                &home,
                true,
                false,
                false,
                Command::Scroll(Scroll::TopLeftToCenter),
            ),
            (
                &end,
                true,
                false,
                false,
                Command::Scroll(Scroll::BottomRightToCenter),
            ),
            ("z", true, false, false, Command::Undo),
            ("Y", true, false, false, Command::Redo),
            (
                "v",
                true,
                false,
                false,
                Command::Clipboard(ClipboardCommand::Paste),
            ),
            (
                "V",
                true,
                true,
                false,
                Command::Clipboard(ClipboardCommand::PasteIntoNewLayer),
            ),
            (
                "v",
                true,
                false,
                true,
                Command::Clipboard(ClipboardCommand::PasteIntoNewImage),
            ),
            (
                "x",
                true,
                false,
                false,
                Command::Clipboard(ClipboardCommand::Cut),
            ),
            (
                "c",
                true,
                false,
                false,
                Command::Clipboard(ClipboardCommand::Copy),
            ),
            (
                "C",
                true,
                true,
                false,
                Command::Clipboard(ClipboardCommand::CopyFlattened),
            ),
            (
                "a",
                true,
                false,
                false,
                Command::Selection(SelectionCommand::SelectAll),
            ),
            (
                "d",
                true,
                false,
                false,
                Command::Selection(SelectionCommand::Deselect),
            ),
            (
                "i",
                true,
                false,
                false,
                Command::Selection(SelectionCommand::Invert),
            ),
            (
                &delete,
                false,
                false,
                false,
                Command::Selection(SelectionCommand::Erase),
            ),
            (
                &backspace,
                false,
                false,
                false,
                Command::Selection(SelectionCommand::Fill),
            ),
            (
                "X",
                true,
                true,
                false,
                Command::Selection(SelectionCommand::Crop),
            ),
            ("+", true, false, false, Command::Zoom(Zoom::In)),
            ("=", true, false, false, Command::Zoom(Zoom::In)),
            ("+", true, true, false, Command::Zoom(Zoom::In)),
            ("-", true, false, false, Command::Zoom(Zoom::Out)),
            ("b", true, false, false, Command::Zoom(Zoom::Window)),
            ("B", true, true, false, Command::Zoom(Zoom::Selection)),
            ("0", true, false, false, Command::Zoom(Zoom::Actual)),
            ("r", true, false, false, Command::Resize),
            ("R", true, true, false, Command::CanvasSize),
            ("h", true, false, false, Command::Rotate { clockwise: true }),
            (
                "g",
                true,
                false,
                false,
                Command::Rotate { clockwise: false },
            ),
            ("F", true, true, false, Command::Flatten),
            ("c", false, false, false, Command::SwitchColorSlot),
            ("x", false, false, false, Command::SwapColors),
            ("D", false, false, false, Command::ResetColors),
            (
                &enter,
                false,
                false,
                false,
                Command::Commit { deselect: true },
            ),
            (
                &escape,
                false,
                false,
                false,
                Command::Commit { deselect: false },
            ),
        ];
        assert_eq!(TABLE.len(), bindings.len() + 8 + 14);
        for (text, ctrl, shift, alt, expected) in bindings {
            let chord = Chord::from_event(text, ctrl, shift, alt, false).unwrap();
            assert_eq!(command(chord), Some(expected), "{chord:?}");
        }
    }

    #[test]
    fn function_keys_toggle_panels_and_have_platform_independent_labels() {
        for (key, panel, expected) in [
            (Key::F5, Panel::Tools, "F5"),
            (Key::F6, Panel::History, "F6"),
            (Key::F7, Panel::Layers, "F7"),
            (Key::F8, Panel::Colors, "F8"),
        ] {
            let key = char::from(key);
            assert_eq!(
                command(Chord::ctrl_shift(key)),
                Some(Command::ResetPanel(panel))
            );
            let bound = Command::TogglePanel(panel);
            assert_eq!(command(Chord::plain(key)), Some(bound));
            assert_eq!(label(bound, &ENGLISH).as_deref(), Some(expected));
            for macos in [false, true] {
                assert_eq!(format_label(Chord::plain(key), &ENGLISH, macos), expected);
            }
        }
        assert_eq!(command(Chord::ctrl(F5)), None);
        assert_eq!(
            command(Chord {
                shift: true,
                ..Chord::plain(F5)
            }),
            None
        );
    }

    #[test]
    fn extra_modifiers_and_canvas_only_keys_are_unbound() {
        for (key, ctrl, shift, alt) in [
            ('z', true, true, false),
            ('o', true, true, false),
            ('y', true, true, false),
            ('c', true, false, true),
            ('c', false, true, false),
            ('c', false, false, true),
            ('x', true, false, true),
            ('x', false, true, false),
            ('d', false, false, true),
            ('s', true, true, true),
            (' ', false, false, false),
            ('[', false, false, false),
            (']', false, false, false),
            (Key::LeftArrow.into(), false, false, false),
            (Key::RightArrow.into(), false, false, false),
            (Key::UpArrow.into(), false, false, false),
            (Key::DownArrow.into(), false, false, false),
        ] {
            let chord = Chord::from_event(&key.to_string(), ctrl, shift, alt, false).unwrap();
            assert_eq!(command(chord), None, "{chord:?}");
        }
        for key in ('a'..='z').filter(|key| !matches!(key, 'c' | 'x' | 'd')) {
            for reverse in [false, true] {
                let chord = Chord {
                    shift: reverse,
                    ..Chord::plain(key)
                };
                let expected =
                    ToolId::ALL
                        .iter()
                        .any(|id| id.shortcut() == key)
                        .then_some(Command::Tool {
                            letter: key,
                            reverse,
                        });
                assert_eq!(command(chord), expected, "{chord:?}");
            }
        }
    }

    #[test]
    fn event_normalization_requires_one_character_and_folds_meta() {
        assert_eq!(Chord::from_event("", false, false, false, false), None);
        assert_eq!(Chord::from_event("ab", false, false, false, false), None);
        let control = Chord::from_event("s", true, true, false, false);
        let meta = Chord::from_event("S", false, true, false, true);
        assert_eq!(control, meta);
        assert_eq!(
            meta.and_then(command),
            Some(Command::File(FileAction::SaveAs))
        );
    }

    #[test]
    fn each_chord_is_unique() {
        let mut previous = Vec::new();
        for (chord, _) in bindings() {
            assert!(!previous.contains(&chord), "{chord:?}");
            previous.push(chord);
        }
    }

    #[test]
    fn reverse_lookup_returns_the_first_binding_and_round_trips() {
        for (_, bound) in bindings() {
            assert_eq!(chord_for(bound).and_then(command), Some(bound));
        }
        assert_eq!(
            chord_for(Command::Commit { deselect: true }),
            Some(Chord::plain(RETURN))
        );
        assert_eq!(
            chord_for(Command::Commit { deselect: false }),
            Some(Chord::plain(ESCAPE))
        );
        assert_eq!(chord_for(Command::File(FileAction::Exit)), None);
    }
}
