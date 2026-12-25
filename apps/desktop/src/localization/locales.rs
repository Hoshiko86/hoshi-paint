//! Embedded locales and preference matching in table order.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextDirection {
    Ltr,
    #[allow(dead_code, reason = "reserved for the first right-to-left catalog")]
    Rtl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Review {
    Unverified,
    Verified { date: &'static str },
}

/// Metadata and embedded translations for one BCP 47 tag.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct LocaleInfo {
    tag: &'static str,
    endonym: &'static str,
    /// Area names and embedded JSON sources in lookup order.
    pub(super) catalog: &'static [(&'static str, &'static str)],
    direction: TextDirection,
    review: Review,
}

impl LocaleInfo {
    /// Canonical tag reported to the UI.
    pub(super) fn tag(&self) -> &'static str {
        self.tag
    }
}

/// The source locale comes first, followed by languages in fallback order.
pub(super) static LOCALES: &[LocaleInfo] = &[
    LocaleInfo {
        tag: "en-US",
        endonym: "English (United States)",
        catalog: &[
            ("menus", include_str!("../../i18n/en-US/menus.json")),
            ("history", include_str!("../../i18n/en-US/history.json")),
            ("errors", include_str!("../../i18n/en-US/errors.json")),
            ("dialogs", include_str!("../../i18n/en-US/dialogs.json")),
            ("layers", include_str!("../../i18n/en-US/layers.json")),
            ("colors", include_str!("../../i18n/en-US/colors.json")),
            ("tools", include_str!("../../i18n/en-US/tools.json")),
            ("common", include_str!("../../i18n/en-US/common.json")),
        ],
        direction: TextDirection::Ltr,
        review: Review::Verified { date: "2026-12-21" },
    },
    LocaleInfo {
        tag: "es-ES",
        endonym: "Español (España)",
        catalog: &[
            ("menus", include_str!("../../i18n/es-ES/menus.json")),
            ("history", include_str!("../../i18n/es-ES/history.json")),
            ("errors", include_str!("../../i18n/es-ES/errors.json")),
            ("dialogs", include_str!("../../i18n/es-ES/dialogs.json")),
            ("layers", include_str!("../../i18n/es-ES/layers.json")),
            ("colors", include_str!("../../i18n/es-ES/colors.json")),
            ("tools", include_str!("../../i18n/es-ES/tools.json")),
            ("common", include_str!("../../i18n/es-ES/common.json")),
        ],
        direction: TextDirection::Ltr,
        review: Review::Unverified,
    },
];

/// A selection borrows its row for the lifetime of the program.
pub(super) type SupportedLocale = &'static LocaleInfo;

/// Row zero is checked at compile time and supplies missing translations.
pub(super) const FALLBACK: SupportedLocale = &LOCALES[0];

/// Try one preference, leaving unmatched requests to the caller's priority order.
pub(super) fn supported_locale<'a>(
    requested: &str,
    locales: &'a [LocaleInfo],
) -> Option<&'a LocaleInfo> {
    let normalized = requested.trim().replace('_', "-").to_ascii_lowercase();
    let exact = |tag: &str| locales.iter().find(|row| row.tag.eq_ignore_ascii_case(tag));
    if let Some(row) = exact(&normalized) {
        return Some(row);
    }

    let mut subtags = normalized.split('-');
    let language = subtags.next()?;
    let preferred = match (language, subtags.next()) {
        ("zh", Some("tw" | "hk" | "mo" | "hant")) => Some("zh-TW"),
        ("zh", None | Some("cn" | "sg" | "hans")) => Some("zh-CN"),
        ("pt", _) if normalized == "pt-pt" => None,
        ("pt", _) => Some("pt-BR"),
        ("no" | "nn", _) => Some("nb"),
        _ => None,
    };
    preferred.and_then(exact).or_else(|| {
        locales.iter().find(|row| {
            row.tag
                .split('-')
                .next()
                .is_some_and(|tag| tag.eq_ignore_ascii_case(language))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn source_is_first_and_tags_are_unique() {
        assert_eq!(LOCALES[0].tag, "en-US");
        let mut tags = BTreeSet::new();
        for row in LOCALES {
            assert!(tags.insert(row.tag.to_ascii_lowercase()), "{}", row.tag);
        }
    }

    #[test]
    fn exact_matches_precede_script_defaults_then_table_order() {
        // Put a different regional variant first so a language-only lookup fails.
        let rows = [
            "zh-MY", "zh-CN", "zh-TW", "pt-PT", "pt-BR", "pt-AO", "nb", "fr-CA", "fr-FR",
        ]
        .map(|tag| LocaleInfo { tag, ..*FALLBACK });
        for (requested, expected) in [
            ("zh-TW", "zh-TW"),
            ("zh-HK", "zh-TW"),
            ("zh-MO", "zh-TW"),
            ("zh-Hant", "zh-TW"),
            ("ZH_hAnT_CN", "zh-TW"),
            ("zh", "zh-CN"),
            ("zh-CN", "zh-CN"),
            ("zh-SG", "zh-CN"),
            ("zh-Hans", "zh-CN"),
            ("zh-Hans-TW", "zh-CN"),
            ("pt", "pt-BR"),
            ("pt-MZ", "pt-BR"),
            ("pt_PT", "pt-PT"),
            ("PT_ao", "pt-AO"),
            ("no", "nb"),
            ("nn", "nb"),
            ("nb-NO", "nb"),
            ("fr", "fr-CA"),
            ("fr-BE", "fr-CA"),
            (" Fr_fR ", "fr-FR"),
        ] {
            assert_eq!(
                supported_locale(requested, &rows).map(LocaleInfo::tag),
                Some(expected),
                "{requested}"
            );
        }
        assert_eq!(supported_locale("de", &rows), None);
        assert_eq!(supported_locale("zh-HK", &rows[..1]), Some(&rows[0]));
    }
}
