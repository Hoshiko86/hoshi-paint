use super::{
    BACKSPACE, Chord, Command, DELETE, ESCAPE, F4, F5, F6, F7, F8, PAGE_DOWN, PAGE_UP, RETURN, TAB,
    chord_for,
};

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

pub(super) fn format_label(chord: Chord, names: &KeyNames<'_>, macos: bool) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::{LayerCommand, Zoom, tests::ENGLISH};
    use crate::{FileAction, SelectionCommand};

    #[test]
    fn labels_format_the_first_table_binding_on_each_platform() {
        let bindings = [
            (Command::CycleShape { reverse: false }, "A", "A"),
            (Command::CycleShape { reverse: true }, "Shift+A", "⇧A"),
            (
                Command::Effect("adjust.black-and-white"),
                "Ctrl+Shift+G",
                "⇧⌘G",
            ),
            (
                Command::Effect("adjust.brightness-contrast"),
                "Ctrl+Shift+T",
                "⇧⌘T",
            ),
            (Command::Effect("adjust.curves"), "Ctrl+Shift+M", "⇧⌘M"),
            (
                Command::Effect("adjust.hue-saturation"),
                "Ctrl+Shift+U",
                "⇧⌘U",
            ),
            (Command::Effect("adjust.invert-alpha"), "Ctrl+Alt+I", "⌥⌘I"),
            (
                Command::Effect("adjust.invert-colors"),
                "Ctrl+Shift+I",
                "⇧⌘I",
            ),
            (Command::Effect("adjust.auto-level"), "Ctrl+Shift+L", "⇧⌘L"),
            (Command::Effect("adjust.levels"), "Ctrl+L", "⌘L"),
            (Command::Effect("adjust.posterize"), "Ctrl+Shift+P", "⇧⌘P"),
            (Command::Effect("adjust.sepia"), "Ctrl+Shift+E", "⇧⌘E"),
            (Command::RepeatEffect, "Ctrl+F", "⌘F"),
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
}
