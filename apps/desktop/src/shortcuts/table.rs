mod adjustments;
mod colors;
mod commit;
mod edit;
mod file;
mod image;
mod layers;
mod panels;
mod scroll;
mod shapes;
mod zoom;

use super::{Chord, Command};

// These are Slint key chars. Slint's
// From<Key> conversion is non-const, so the tests verify the literal values.
pub(super) const TAB: char = '\t';
pub(super) const RETURN: char = '\n';
pub(super) const ESCAPE: char = '\u{001b}';
pub(super) const DELETE: char = '\u{007F}';
pub(super) const BACKSPACE: char = '\u{0008}';
pub(super) const HOME: char = '\u{F729}';
pub(super) const END: char = '\u{F72B}';
pub(super) const PAGE_UP: char = '\u{F72C}';
pub(super) const PAGE_DOWN: char = '\u{F72D}';
pub(super) const F4: char = '\u{F707}';
pub(super) const F5: char = '\u{F708}';
pub(super) const F6: char = '\u{F709}';
pub(super) const F7: char = '\u{F70A}';
pub(super) const F8: char = '\u{F70B}';

/// Non-tool bindings in lookup order. The first binding supplies the label.
pub(super) const TABLES: &[&[(Chord, Command)]] = &[
    file::TABLE,
    scroll::TABLE,
    edit::TABLE,
    zoom::TABLE,
    image::TABLE,
    adjustments::TABLE,
    colors::TABLE,
    shapes::TABLE,
    commit::TABLE,
    layers::TABLE,
    panels::TABLE,
];

#[test]
fn bindings_include_each_area_in_order_then_tool_letters() {
    use super::{ToolId, bindings};

    let rows: Vec<_> = bindings().collect();
    // Keep this list independent of TABLES so an omitted area fails the test.
    let areas = [
        file::TABLE,
        scroll::TABLE,
        edit::TABLE,
        zoom::TABLE,
        image::TABLE,
        adjustments::TABLE,
        colors::TABLE,
        shapes::TABLE,
        commit::TABLE,
        layers::TABLE,
        panels::TABLE,
    ];
    let mut offset = 0;
    for area in areas {
        assert_eq!(rows.get(offset), area.first());
        offset += area.len();
        assert_eq!(rows.get(offset - 1), area.last());
    }
    let mut letters: Vec<_> = ToolId::ALL.iter().map(|tool| tool.shortcut()).collect();
    letters.dedup();
    assert_eq!(rows.len(), offset + 2 * letters.len());
    let letter = *letters.last().unwrap();
    assert_eq!(
        rows.last(),
        Some(&(
            Chord::shift(letter),
            Command::Tool {
                letter,
                reverse: true
            }
        ))
    );
}
