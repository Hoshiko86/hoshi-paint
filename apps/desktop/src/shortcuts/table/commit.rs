use super::{Chord, Command, ESCAPE, RETURN};

/// Live edit completion in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::plain(RETURN), Command::Commit { deselect: true }),
    (Chord::plain(ESCAPE), Command::Commit { deselect: false }),
];
