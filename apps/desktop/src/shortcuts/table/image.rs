use super::{Chord, Command};

/// Image and canvas operations in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::ctrl('r'), Command::Resize),
    (Chord::ctrl_shift('r'), Command::CanvasSize),
    (Chord::ctrl('h'), Command::Rotate { clockwise: true }),
    (Chord::ctrl('g'), Command::Rotate { clockwise: false }),
    (Chord::ctrl_shift('f'), Command::Flatten),
];
