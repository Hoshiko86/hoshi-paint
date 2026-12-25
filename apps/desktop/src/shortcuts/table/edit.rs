use super::super::{ClipboardCommand, SelectionCommand};
use super::{BACKSPACE, Chord, Command, DELETE};

/// Undo, redo, clipboard and selection in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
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
    (
        Chord::ctrl_alt('c', true),
        Command::Clipboard(ClipboardCommand::CopySelection),
    ),
    (
        Chord::ctrl_alt('v', true),
        Command::Clipboard(ClipboardCommand::PasteSelectionReplace),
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
];
