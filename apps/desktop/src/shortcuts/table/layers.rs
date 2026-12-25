use super::super::LayerCommand;
use super::{Chord, Command, DELETE, F4, PAGE_DOWN, PAGE_UP};

/// Layer actions in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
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
];
