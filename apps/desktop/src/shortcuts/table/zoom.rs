use super::super::Zoom;
use super::{Chord, Command};

/// Zoom controls in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::ctrl('+'), Command::Zoom(Zoom::In)),
    (Chord::ctrl('='), Command::Zoom(Zoom::In)),
    (Chord::ctrl_shift('+'), Command::Zoom(Zoom::In)),
    (Chord::ctrl('-'), Command::Zoom(Zoom::Out)),
    (Chord::ctrl('b'), Command::Zoom(Zoom::Window)),
    (Chord::ctrl_shift('b'), Command::Zoom(Zoom::Selection)),
    (Chord::ctrl('0'), Command::Zoom(Zoom::Actual)),
];
