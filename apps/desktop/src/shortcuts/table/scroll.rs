use super::super::Scroll;
use super::{Chord, Command, END, HOME, PAGE_DOWN, PAGE_UP};

/// Canvas scrolling in lookup order.
pub(super) const TABLE: &[(Chord, Command)] = &[
    (Chord::plain(PAGE_UP), Command::Scroll(Scroll::Up)),
    (Chord::plain(PAGE_DOWN), Command::Scroll(Scroll::Down)),
    (Chord::shift(PAGE_UP), Command::Scroll(Scroll::Left)),
    (Chord::shift(PAGE_DOWN), Command::Scroll(Scroll::Right)),
    (Chord::plain(HOME), Command::Scroll(Scroll::Left)),
    (Chord::plain(END), Command::Scroll(Scroll::Right)),
    (Chord::shift(HOME), Command::Scroll(Scroll::TopLeft)),
    (Chord::shift(END), Command::Scroll(Scroll::BottomRight)),
    (Chord::ctrl(HOME), Command::Scroll(Scroll::TopLeftToCenter)),
    (
        Chord::ctrl(END),
        Command::Scroll(Scroll::BottomRightToCenter),
    ),
];
