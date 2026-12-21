//! Layout-test catalogs generated from the English templates.

use std::collections::BTreeMap;

/// Explicit overrides that never participate in system locale matching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PseudoLocale {
    Accented,
    Rtl,
}

impl PseudoLocale {
    /// Recognizes only the two layout-test tags.
    pub(super) fn from_tag(tag: &str) -> Option<Self> {
        [Self::Accented, Self::Rtl]
            .into_iter()
            .find(|locale| locale.tag().eq_ignore_ascii_case(tag))
    }

    /// Canonical tag reported to the UI.
    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::Accented => "en-XA",
            Self::Rtl => "ar-XB",
        }
    }

    /// Generates one template for each source key, retaining the English fallback.
    pub(super) fn catalog(self, english: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        english
            .iter()
            .map(|(key, value)| {
                let text = match self {
                    Self::Accented => accented(value),
                    Self::Rtl => format!("\u{202b}{value}\u{202c}"),
                };
                (key.to_owned(), text)
            })
            .collect()
    }
}

fn accented(value: &str) -> String {
    let mut result = String::from("⟦");
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                result.push(ch);
                for part in chars.by_ref() {
                    result.push(part);
                    if part == '}' {
                        break;
                    }
                }
            }
            '&' => {
                result.push(ch);
                result.extend(chars.next());
            }
            _ => result.push(accent(ch)),
        }
    }
    // The brackets already add two characters toward the 40% expansion.
    let extra = (value.chars().count() * 2).div_ceil(5);
    result.extend(std::iter::repeat_n('·', extra.saturating_sub(2)));
    result.push('⟧');
    result
}

fn accent(ch: char) -> char {
    let alphabet = match ch {
        'a'..='z' => "áƀçđëƒğĥïĵķļḿñöṕɋŕšţüṽŵẋÿž",
        'A'..='Z' => "ÁɃÇĐËƑĞĤÏĴĶĻḾÑÖṔɊŔŠŢÜṼŴẊŸŽ",
        _ => return ch,
    };
    let index = ch.to_ascii_lowercase() as u8 - b'a';
    alphabet.chars().nth(usize::from(index)).unwrap_or(ch)
}

#[cfg(test)]
mod tests {
    use super::accented;
    use crate::localization::{
        FALLBACK, LOCALES, Localizer, catalog, placeholder_names, select_override, select_preferred,
    };

    fn markers(text: &str) -> Vec<Option<char>> {
        text.split('&')
            .skip(1)
            .map(|part| part.chars().next())
            .collect()
    }

    #[test]
    fn generated_templates_preserve_catalog_syntax() {
        let expanded = Localizer::new(&select_override("en-XA"));
        let rtl = Localizer::new(&select_override("ar-XB"));
        assert_eq!(expanded.tag, "en-XA");
        assert!(!expanded.is_rtl());
        assert_eq!(rtl.tag, "ar-XB");
        assert!(rtl.is_rtl());
        for (key, english) in catalog(FALLBACK) {
            let long = expanded.text(&key);
            let embedded = rtl.text(&key);
            for text in [long, embedded] {
                assert_eq!(
                    placeholder_names(text).unwrap(),
                    placeholder_names(&english).unwrap(),
                    "{key}"
                );
                assert_eq!(markers(text), markers(&english), "{key}");
                assert_eq!(text.lines().count(), english.lines().count(), "{key}");
            }
            assert_eq!(embedded, format!("\u{202b}{english}\u{202c}"), "{key}");
            assert!(long.starts_with('⟦') && long.ends_with('⟧'), "{key}");
            let len = english.chars().count();
            let actual = long.chars().count();
            assert!(actual >= len + 2 && actual * 5 >= len * 7, "{key}");
        }
    }

    #[test]
    fn accents_skip_access_keys_and_repeated_placeholders() {
        assert_eq!(accented("&Aae\n{x}{x}"), "⟦&Aáë\n{x}{x}···⟧");
        for ch in ('a'..='z').chain('A'..='Z') {
            assert!(!accented(&ch.to_string()).contains(ch));
        }
    }

    #[test]
    fn only_overrides_activate_pseudo_locales() {
        for tag in ["en-XA", "ar-XB"] {
            assert!(LOCALES.iter().all(|row| row.tag() != tag));
            let ordinary = Localizer::new(&select_preferred([tag]));
            assert_eq!(ordinary.tag, "en-US");
            assert_eq!(*ordinary.values, catalog(FALLBACK));
            assert!(!ordinary.is_rtl());
        }
        assert_eq!(select_preferred(["en-XA", "es-ES"]).resolved.tag(), "en-US");
        assert_eq!(select_preferred(["ar-XB", "es-ES"]).resolved.tag(), "es-ES");
        assert_eq!(select_override(" es-MX "), select_preferred(["es-MX"]));
    }
}
