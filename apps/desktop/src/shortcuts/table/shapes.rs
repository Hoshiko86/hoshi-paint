use super::{Chord, Command};

/// Shape preset shortcuts in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::plain('a'), Command::CycleShape { reverse: false }),
    (Chord::shift('a'), Command::CycleShape { reverse: true }),
];
