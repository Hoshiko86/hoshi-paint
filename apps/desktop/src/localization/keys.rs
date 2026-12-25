//! Slint bindings and catalog keys grouped by translation area.

// The UI keys declare both the catalog name and the Slint setter; Rust-only
// keys are used directly by Localizer. Menu getters let tests read back the
// loaded titles. Keep each section alphabetized.
macro_rules! catalog_keys {
    (ui $ui:tt rust $rust:tt) => {
        catalog_keys! { global: Translations; ui $ui rust $rust }
    };
    (global: $global:ident; ui { $($key:ident => $setter:ident $(/ $getter:ident)?,)* } rust { $($rust:ident,)* }) => {
        /// The Slint global that owns this area's properties.
        pub(in crate::localization) use crate::$global as Text;

        /// Slint property keys in catalog order.
        #[cfg(test)]
        pub const UI: &[&str] = &[$(stringify!($key),)*];

        /// Keys read directly by the adapter in catalog order.
        #[cfg(test)]
        pub const RUST: &[&str] = &[$(stringify!($rust),)*];

        /// Read back this area's loaded menu titles.
        #[cfg(test)]
        pub fn menu_titles(_translations: &Text<'_>) -> std::collections::BTreeMap<&'static str, slint::SharedString> {
            std::collections::BTreeMap::from([$($((stringify!($key), _translations.$getter()),)?)*])
        }

        /// Load this area's Slint properties from the selected catalog.
        pub fn apply(
            translations: &Text<'_>,
            text: impl Fn(&str) -> slint::SharedString,
        ) {
            $(translations.$setter(text(stringify!($key)));)*
        }
    };
}

pub(super) mod colors;
pub(super) mod common;
pub(super) mod dialogs;
pub(super) mod errors;
pub(super) mod history;
pub(super) mod layers;
pub(super) mod menus;
pub(super) mod tools;

/// Merge alphabetized sections by taking the smallest remaining head each time.
#[cfg(test)]
pub(super) const fn merge_catalog_keys<const N: usize>(
    sections: &mut [&[&'static str]],
) -> [&'static str; N] {
    let mut sorted = [""; N];
    let mut index = 0;
    while index < N {
        let mut next = None;
        let mut i = 0;
        while i < sections.len() {
            if let [key, tail @ ..] = sections[i]
                && (next.is_none() || key_before(key.as_bytes(), sorted[index].as_bytes()))
            {
                sorted[index] = key;
                next = Some((i, tail));
            }
            i += 1;
        }
        if let Some((i, tail)) = next {
            sections[i] = tail;
        }
        index += 1;
    }
    sorted
}

#[cfg(test)]
const fn key_before(mut left: &[u8], mut right: &[u8]) -> bool {
    while let ([a, left_tail @ ..], [b, right_tail @ ..]) = (left, right) {
        if *a != *b {
            return *a < *b;
        }
        left = left_tail;
        right = right_tail;
    }
    left.is_empty()
}
