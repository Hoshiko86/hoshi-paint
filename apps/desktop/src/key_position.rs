//! Physical key fallback for shortcuts only (ADR 0011 §6).

use slint::winit_030::winit::{
    event::{ElementState, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
};
use std::{borrow::Cow, cell::Cell};

/// A US letter or top-row digit at the pressed key's physical location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyPosition {
    Letter(char),
    Digit(char),
}

/// Prefer the typed Latin letter, but recognize digit rows and non-Latin layouts.
pub(crate) fn resolve(text: &str, position: Option<KeyPosition>) -> Cow<'_, str> {
    let mut chars = text.chars();
    let (Some(ch), None) = (chars.next(), chars.next()) else {
        return Cow::Borrowed(text);
    };
    if ch.is_ascii_alphanumeric() {
        return Cow::Borrowed(text);
    }
    let latin = matches!(ch, '\u{0080}'..='\u{024f}' | '\u{1e00}'..='\u{1eff}');
    match position {
        Some(KeyPosition::Digit(digit)) => Cow::Owned(digit.to_string()),
        Some(KeyPosition::Letter(letter)) if ch.is_alphabetic() && !latin => {
            Cow::Owned(letter.to_string())
        }
        _ => Cow::Borrowed(text),
    }
}

thread_local! {
    static LAST: Cell<Option<KeyPosition>> = const { Cell::new(None) };
}

/// Record the press before Slint dispatches it, discarding stale or consumed input.
pub(crate) fn capture(event: &WindowEvent) {
    match event {
        WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
            LAST.set(position(event.physical_key));
        }
        WindowEvent::KeyboardInput { .. } | WindowEvent::Focused(false) => LAST.set(None),
        _ => {}
    }
}

/// Consume at most one physical position across main and forwarded shortcuts.
pub(crate) fn take_last_position() -> Option<KeyPosition> {
    LAST.take()
}

/// Simulate a native press for the Slint testing backend.
#[cfg(feature = "test-support")]
pub fn simulate_press(code: KeyCode) {
    LAST.set(position(PhysicalKey::Code(code)));
}

fn position(key: PhysicalKey) -> Option<KeyPosition> {
    use KeyPosition::{Digit, Letter};

    let PhysicalKey::Code(code) = key else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => Letter('a'),
        KeyCode::KeyB => Letter('b'),
        KeyCode::KeyC => Letter('c'),
        KeyCode::KeyD => Letter('d'),
        KeyCode::KeyE => Letter('e'),
        KeyCode::KeyF => Letter('f'),
        KeyCode::KeyG => Letter('g'),
        KeyCode::KeyH => Letter('h'),
        KeyCode::KeyI => Letter('i'),
        KeyCode::KeyJ => Letter('j'),
        KeyCode::KeyK => Letter('k'),
        KeyCode::KeyL => Letter('l'),
        KeyCode::KeyM => Letter('m'),
        KeyCode::KeyN => Letter('n'),
        KeyCode::KeyO => Letter('o'),
        KeyCode::KeyP => Letter('p'),
        KeyCode::KeyQ => Letter('q'),
        KeyCode::KeyR => Letter('r'),
        KeyCode::KeyS => Letter('s'),
        KeyCode::KeyT => Letter('t'),
        KeyCode::KeyU => Letter('u'),
        KeyCode::KeyV => Letter('v'),
        KeyCode::KeyW => Letter('w'),
        KeyCode::KeyX => Letter('x'),
        KeyCode::KeyY => Letter('y'),
        KeyCode::KeyZ => Letter('z'),
        KeyCode::Digit0 => Digit('0'),
        KeyCode::Digit1 => Digit('1'),
        KeyCode::Digit2 => Digit('2'),
        KeyCode::Digit3 => Digit('3'),
        KeyCode::Digit4 => Digit('4'),
        KeyCode::Digit5 => Digit('5'),
        KeyCode::Digit6 => Digit('6'),
        KeyCode::Digit7 => Digit('7'),
        KeyCode::Digit8 => Digit('8'),
        KeyCode::Digit9 => Digit('9'),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{KeyPosition::*, *};

    #[test]
    fn layout_precedence() {
        for (text, position, expected) in [
            ("и", Some(Letter('b')), "b"),
            ("ы", Some(Letter('s')), "s"),
            ("β", Some(Letter('b')), "b"),
            ("נ", Some(Letter('b')), "b"),
            ("ب", Some(Letter('b')), "b"),
            ("ก", Some(Letter('b')), "b"),
            ("한", Some(Letter('b')), "b"),
            ("a", Some(Letter('q')), "a"),
            ("à", Some(Digit('0')), "0"),
            ("ś", Some(Letter('s')), "ś"),
            ("é", Some(Digit('2')), "2"),
            ("+", None, "+"),
            ("b", None, "b"),
            ("+", Some(Letter('b')), "+"),
            ("&", Some(Digit('1')), "1"),
            ("A", Some(Digit('1')), "A"),
            ("и", None, "и"),
            ("Enter", Some(Letter('b')), "Enter"),
        ] {
            assert_eq!(resolve(text, position), expected, "{text} at {position:?}");
        }
    }

    #[test]
    fn positions_are_consumed_once_and_cleared_on_blur() {
        LAST.set(position(PhysicalKey::Code(KeyCode::KeyB)));
        assert_eq!(take_last_position(), Some(Letter('b')));
        assert_eq!(take_last_position(), None);
        LAST.set(position(PhysicalKey::Code(KeyCode::Digit0)));
        capture(&WindowEvent::Focused(false));
        assert_eq!(take_last_position(), None);
        assert_eq!(position(PhysicalKey::Code(KeyCode::Numpad0)), None);
    }
}
