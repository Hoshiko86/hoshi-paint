use super::super::Panel;
use super::{Chord, Command, F5, F6, F7, F8};

/// Panel toggles and resets in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::plain(F5), Command::TogglePanel(Panel::Tools)),
    (Chord::ctrl_shift(F5), Command::ResetPanel(Panel::Tools)),
    (Chord::plain(F6), Command::TogglePanel(Panel::History)),
    (Chord::ctrl_shift(F6), Command::ResetPanel(Panel::History)),
    (Chord::plain(F7), Command::TogglePanel(Panel::Layers)),
    (Chord::ctrl_shift(F7), Command::ResetPanel(Panel::Layers)),
    (Chord::plain(F8), Command::TogglePanel(Panel::Colors)),
    (Chord::ctrl_shift(F8), Command::ResetPanel(Panel::Colors)),
];
