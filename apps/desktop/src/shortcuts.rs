//! The desktop shortcut table for ADR 0011. Canvas-only keys stay in the canvas scope.

mod clipboard;
mod commands;
mod labels;
mod table;

use crate::layout::Panel;
use crate::tool_keys::tool_for;
use crate::{
    AppWindow, Clipboard, ClipboardCommand, FileAction, SelectionCommand, SharedController,
};
use clipboard::bind_clipboard;
use hoshi_controller::ToolId;
pub(crate) use labels::{KeyNames, label};
use slint::{ComponentHandle, SharedString};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use table::{
    BACKSPACE, DELETE, END, ESCAPE, F4, F5, F6, F7, F8, HOME, PAGE_DOWN, PAGE_UP, RETURN, TAB,
    TABLES,
};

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
    Effect(&'static str),
    RepeatEffect,
    SwitchColorSlot,
    SwapColors,
    ResetColors,
    /// Advances or reverses the preset while Shapes is active.
    CycleShape {
        reverse: bool,
    },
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

// ToolId declares the letters and orders each group contiguously.
fn bindings() -> impl Iterator<Item = (Chord, Command)> {
    let tool_letters = ToolId::ALL
        .chunk_by(|left, right| left.shortcut() == right.shortcut())
        .filter_map(|group| group.first().map(|id| id.shortcut()));
    TABLES
        .iter()
        .flat_map(|table| table.iter().copied())
        .chain(tool_letters.flat_map(|letter| {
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

/// Uses Slint's private API to keep canvas shortcuts from handling Home and End
/// when they bubble out of focused text inputs on macOS. ADR 0006 tracks this
/// dependency for Slint upgrades.
fn text_input_has_focus(window: &slint::Window) -> bool {
    slint::private_unstable_api::re_exports::WindowInner::from_pub(window).text_input_focused()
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
            commands::run(&ui, Command::ResetLayout, &Cell::new(None), &state, clock());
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
            .is_some_and(|command| commands::run(&ui, command, &cycle, &navigation, now))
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

#[cfg(test)]
mod tests {
    use super::labels::format_label;
    use super::table::{ESCAPE, F5, RETURN};
    use super::*;
    use slint::platform::Key;

    pub(super) const ENGLISH: KeyNames<'_> = KeyNames {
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
            ('g', ToolId::Gradient),
            ('b', ToolId::Paintbrush),
            ('e', ToolId::Eraser),
            ('p', ToolId::Pencil),
            ('k', ToolId::ColorPicker),
            ('l', ToolId::CloneStamp),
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
                    'm' => ToolId::MoveSelection,
                    's' => ToolId::LassoSelect,
                    _ => expected,
                }
            );
        }
        for letter in ['z', 'r', 't'] {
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
            (
                "menu-copy-selection",
                Command::Clipboard(ClipboardCommand::CopySelection),
            ),
            (
                "menu-paste-selection-replace",
                Command::Clipboard(ClipboardCommand::PasteSelectionReplace),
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
            ("menu-auto-level", Command::Effect("adjust.auto-level")),
            (
                "menu-black-and-white",
                Command::Effect("adjust.black-and-white"),
            ),
            (
                "menu-brightness-contrast",
                Command::Effect("adjust.brightness-contrast"),
            ),
            ("menu-curves", Command::Effect("adjust.curves")),
            (
                "menu-hue-saturation",
                Command::Effect("adjust.hue-saturation"),
            ),
            ("menu-invert-alpha", Command::Effect("adjust.invert-alpha")),
            (
                "menu-invert-colors",
                Command::Effect("adjust.invert-colors"),
            ),
            ("menu-levels", Command::Effect("adjust.levels")),
            ("menu-posterize", Command::Effect("adjust.posterize")),
            ("menu-sepia", Command::Effect("adjust.sepia")),
            ("repeat", Command::RepeatEffect),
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
            .find(|item| item.contains("title: MenusText.menu-reset-layout;"))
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
                    .split_once("title: MenusText.")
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
                "C",
                true,
                true,
                true,
                Command::Clipboard(ClipboardCommand::CopySelection),
            ),
            (
                "V",
                true,
                true,
                true,
                Command::Clipboard(ClipboardCommand::PasteSelectionReplace),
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
                false,
                false,
                false,
                Command::CycleShape { reverse: false },
            ),
            (
                "A",
                false,
                true,
                false,
                Command::CycleShape { reverse: true },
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
            (
                "G",
                true,
                true,
                false,
                Command::Effect("adjust.black-and-white"),
            ),
            (
                "T",
                true,
                true,
                false,
                Command::Effect("adjust.brightness-contrast"),
            ),
            ("M", true, true, false, Command::Effect("adjust.curves")),
            (
                "U",
                true,
                true,
                false,
                Command::Effect("adjust.hue-saturation"),
            ),
            (
                "i",
                true,
                false,
                true,
                Command::Effect("adjust.invert-alpha"),
            ),
            (
                "I",
                true,
                true,
                false,
                Command::Effect("adjust.invert-colors"),
            ),
            ("L", true, true, false, Command::Effect("adjust.auto-level")),
            ("l", true, false, false, Command::Effect("adjust.levels")),
            ("P", true, true, false, Command::Effect("adjust.posterize")),
            ("E", true, true, false, Command::Effect("adjust.sepia")),
            ("f", true, false, false, Command::RepeatEffect),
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
        assert_eq!(
            TABLES.iter().map(|table| table.len()).sum::<usize>(),
            bindings.len() + 8 + 14
        );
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
        for key in ('a'..='z').filter(|key| !matches!(key, 'a' | 'c' | 'x' | 'd')) {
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
