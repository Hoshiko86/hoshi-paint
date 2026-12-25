use super::super::FileAction;
use super::{Chord, Command, PAGE_DOWN, PAGE_UP, TAB};

/// File actions and document cycling in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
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
];
