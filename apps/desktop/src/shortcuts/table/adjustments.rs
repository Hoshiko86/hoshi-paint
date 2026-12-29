use super::{Chord, Command};

/// Adjustments and the shared Repeat command in menu order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::ctrl_shift('l'), Command::Effect("adjust.auto-level")),
    (
        Chord::ctrl_shift('g'),
        Command::Effect("adjust.black-and-white"),
    ),
    (
        Chord::ctrl_shift('t'),
        Command::Effect("adjust.brightness-contrast"),
    ),
    (Chord::ctrl_shift('m'), Command::Effect("adjust.curves")),
    (
        Chord::ctrl_shift('u'),
        Command::Effect("adjust.hue-saturation"),
    ),
    (
        Chord::ctrl_alt('i', false),
        Command::Effect("adjust.invert-alpha"),
    ),
    (
        Chord::ctrl_shift('i'),
        Command::Effect("adjust.invert-colors"),
    ),
    (Chord::ctrl('l'), Command::Effect("adjust.levels")),
    (Chord::ctrl_shift('p'), Command::Effect("adjust.posterize")),
    (Chord::ctrl_shift('e'), Command::Effect("adjust.sepia")),
    (Chord::ctrl('f'), Command::RepeatEffect),
];
