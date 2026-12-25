use super::{Chord, Command};

/// Color slot actions in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::plain('c'), Command::SwitchColorSlot),
    (Chord::plain('x'), Command::SwapColors),
    (Chord::plain('d'), Command::ResetColors),
];
