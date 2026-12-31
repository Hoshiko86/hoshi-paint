//! Locale selection and catalog fallback for the desktop adapter.

mod keys;
mod locales;
mod pseudo;

use self::locales::{FALLBACK, LOCALES, SupportedLocale, supported_locale};
use self::pseudo::PseudoLocale;
use crate::layout::Panel;
use crate::shortcuts::{self, Command, KeyNames, LayerCommand, Zoom};
use crate::{AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, Translations};
use hoshi_controller::ToolId;
use icu_decimal::{DecimalFormatter, DecimalFormatterPreferences, input::Decimal};
use icu_plurals::{PluralCategory, PluralRules, PluralRulesPreferences};
use slint::ComponentHandle;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

macro_rules! catalog_areas {
    ($($area:ident),+ $(,)?) => {
        /// Derive the window bounds from each area's declared global so moving
        /// an area only requires adding its global line in catalog_keys!.
        fn apply_translations<'a, W: ComponentHandle>(ui: &'a W, localizer: &Localizer)
        where
            Translations<'a>: slint::Global<'a, W>,
            $(keys::$area::Text<'a>: slint::Global<'a, W>,)+
        {
            apply_catalog(ui, |key| {
                let raw = localizer.text(key);
                if key.starts_with("menu_") {
                    menu_text(raw, cfg!(windows)).into()
                } else {
                    raw.into()
                }
            });
            apply_locale_and_hints(ui.global::<Translations>(), localizer);
        }

        fn apply_catalog<'a, W: ComponentHandle>(ui: &'a W, text: impl Fn(&str) -> slint::SharedString)
        where
            $(keys::$area::Text<'a>: slint::Global<'a, W>,)+
        {
            $(keys::$area::apply(&ui.global::<keys::$area::Text>(), &text);)+
        }

        #[cfg(test)]
        fn loaded_menu_titles(ui: &AppWindow) -> BTreeMap<&'static str, slint::SharedString> {
            let mut titles = BTreeMap::new();
            $(titles.extend(keys::$area::menu_titles(&ui.global::<keys::$area::Text>()));)+
            titles
        }

        #[cfg(test)]
        const AREA_KEYS: &[(&str, &[&str], &[&str])] = &[
            $((stringify!($area), keys::$area::UI, keys::$area::RUST),)+
        ];

        #[cfg(test)]
        const UI_CATALOG_KEYS: &[&str] = &keys::merge_catalog_keys::<{
            0 $(+ keys::$area::UI.len())+
        }>(&mut [$(keys::$area::UI,)+]);

        /// All registered base keys in sorted catalog order.
        #[cfg(test)]
        pub(crate) const REQUIRED_KEYS: &[&str] = &keys::merge_catalog_keys::<{
            0 $(+ keys::$area::UI.len() + keys::$area::RUST.len())+
        }>(&mut [$(keys::$area::UI, keys::$area::RUST,)+]);
    };
}

catalog_areas!(
    menus, history, errors, dialogs, layers, colors, tools, common
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleSelection {
    requested: Vec<String>,
    resolved: SupportedLocale,
    pseudo: Option<PseudoLocale>,
}

/// Immutable, validated presentation text for one resolved locale.
///
/// Platform adapters receive this narrow capability instead of reading locale
/// environment variables or parsing catalogs themselves.
#[derive(Clone)]
pub(super) struct Localizer {
    tag: &'static str,
    values: Rc<BTreeMap<String, String>>,
    fallback: Rc<BTreeMap<String, String>>,
    rules: Option<Rc<PluralRules>>,
    numbers: Option<Rc<DecimalFormatter>>,
}

impl Localizer {
    pub(super) fn new(selection: &LocaleSelection) -> Self {
        let fallback = Rc::new(catalog(FALLBACK));
        let values = if let Some(pseudo) = selection.pseudo {
            Rc::new(pseudo.catalog(&fallback))
        } else if selection.resolved.tag() == FALLBACK.tag() {
            Rc::clone(&fallback)
        } else {
            Rc::new(catalog(selection.resolved))
        };
        Self {
            tag: selection
                .pseudo
                .map_or(selection.resolved.tag(), PseudoLocale::tag),
            rules: cardinal_rules(selection.resolved.tag()).map(Rc::new),
            numbers: decimal_formatter(selection.resolved.tag()).map(Rc::new),
            values,
            fallback,
        }
    }

    /// Whether the selected catalog requests right-to-left layout.
    #[cfg_attr(not(test), expect(dead_code, reason = "reserved for layout mirroring"))]
    pub(super) fn is_rtl(&self) -> bool {
        self.tag == PseudoLocale::Rtl.tag()
    }

    pub(super) fn text<'a>(&'a self, key: &'a str) -> &'a str {
        if let Some(value) = self.values.get(key) {
            return value;
        }
        debug_assert!(false, "missing {} catalog key {key}", self.tag);
        self.fallback.get(key).map(String::as_str).unwrap_or(key)
    }

    pub(super) fn format(&self, key: &str, arguments: &[(&str, &str)]) -> String {
        self.render(key, self.text(key), arguments)
    }

    /// Formats a signed integer with the resolved locale's grouping rules.
    pub(super) fn integer(&self, value: i64) -> String {
        self.format_number(&Decimal::from(value))
    }

    /// Rounds to at most the requested fraction digits and trims trailing zeros.
    pub(super) fn decimal(&self, value: f64, max_fraction_digits: u8) -> String {
        // Preserve Rust's rounding at ties when converting the binary float to ICU input.
        let rounded = format!(
            "{value:.precision$}",
            precision = usize::from(max_fraction_digits)
        );
        let Ok(mut number) = rounded.parse::<Decimal>() else {
            return rounded;
        };
        number.trim_end();
        self.format_number(&number)
    }

    /// Returns the separator for ungrouped decimal fields, defaulting to a period.
    pub(super) fn decimal_separator(&self) -> String {
        self.decimal(1.5, 1)
            .chars()
            .find(|c| !c.is_numeric())
            .unwrap_or('.')
            .to_string()
    }

    fn format_number(&self, number: &Decimal) -> String {
        match &self.numbers {
            Some(formatter) => formatter.format(number).to_string(),
            None => number.to_string(),
        }
    }

    /// Selects a cardinal form. Supply the display value for `{count}` in arguments.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "reserved for the first plural message")
    )]
    pub(super) fn plural(&self, base: &str, count: u64, arguments: &[(&str, &str)]) -> String {
        let category = self
            .rules
            .as_ref()
            .map_or(PluralCategory::Other, |rules| rules.category_for(count));
        let key = plural_key(base, category);
        let other = format!("{base}_other");
        let template = self
            .values
            .get(&key)
            .or_else(|| self.values.get(&other))
            // English uses one only for 1, even if the resolved language uses it for 21.
            .or_else(|| match count {
                1 => self.fallback.get(&format!("{base}_one")),
                _ => None,
            })
            .or_else(|| self.fallback.get(&other));
        match template {
            Some(value) => self.render(&key, value, arguments),
            None => other,
        }
    }

    fn render(&self, key: &str, template: &str, arguments: &[(&str, &str)]) -> String {
        let expected = placeholder_names(template);
        debug_assert!(
            expected.is_ok(),
            "invalid {} catalog key {key}: {expected:?}",
            self.tag
        );
        let expected = expected.unwrap_or_default();
        let supplied: BTreeSet<&str> = arguments.iter().map(|(name, _)| *name).collect();
        debug_assert_eq!(
            supplied.len(),
            arguments.len(),
            "duplicate argument for catalog key {key}"
        );
        debug_assert_eq!(
            supplied,
            expected.iter().map(String::as_str).collect(),
            "arguments do not match placeholders for {} catalog key {key}",
            self.tag
        );
        format_template(template, arguments)
    }
}

fn decimal_formatter(tag: &str) -> Option<DecimalFormatter> {
    let prefs = DecimalFormatterPreferences::from_locale_strict(&tag.parse().ok()?).ok()?;
    DecimalFormatter::try_new(prefs, Default::default()).ok()
}

fn cardinal_rules(tag: &str) -> Option<PluralRules> {
    let prefs = PluralRulesPreferences::from_locale_strict(&tag.parse().ok()?).ok()?;
    PluralRules::try_new_cardinal(prefs).ok()
}

fn plural_key(base: &str, category: PluralCategory) -> String {
    let suffix = match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    };
    format!("{base}_{suffix}")
}

fn format_template(template: &str, arguments: &[(&str, &str)]) -> String {
    let mut value = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        value.push_str(&rest[..open]);
        let placeholder = &rest[open + 1..];
        let Some(close) = placeholder.find('}') else {
            value.push_str(&rest[open..]);
            return value;
        };
        let name = &placeholder[..close];
        let Some(replacement) = arguments
            .iter()
            .find_map(|(candidate, value)| (*candidate == name).then_some(*value))
        else {
            value.push_str(&rest[open..]);
            return value;
        };
        value.push_str(replacement);
        rest = &placeholder[close + 1..];
    }
    value.push_str(rest);
    value
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum PlaceholderError {
    #[error("closing brace has no opening brace")]
    Unopened,
    #[error("placeholder has no closing brace")]
    Unclosed,
    #[error("invalid placeholder name {{{0}}}")]
    InvalidName(String),
}

fn placeholder_names(template: &str) -> Result<BTreeSet<String>, PlaceholderError> {
    let mut names = BTreeSet::new();
    let mut rest = template;
    while let Some(open) = rest.find(['{', '}']) {
        if rest.as_bytes()[open] == b'}' {
            return Err(PlaceholderError::Unopened);
        }
        let placeholder = &rest[open + 1..];
        let close = placeholder.find('}').ok_or(PlaceholderError::Unclosed)?;
        let name = &placeholder[..close];
        if name.is_empty()
            || !name
                .chars()
                .all(|character| character.is_ascii_lowercase() || character == '_')
        {
            return Err(PlaceholderError::InvalidName(name.to_owned()));
        }
        names.insert(name.to_owned());
        rest = &placeholder[close + 1..];
    }
    Ok(names)
}

pub fn select_preferred<I, S>(requested: I) -> LocaleSelection
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let requested: Vec<String> = requested
        .into_iter()
        .map(|value| value.as_ref().trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect();
    let resolved = requested
        .iter()
        .find_map(|value| supported_locale(value, LOCALES))
        .unwrap_or(FALLBACK);
    LocaleSelection {
        requested,
        resolved,
        pseudo: None,
    }
}

// Only the explicit environment override may opt into generated catalogs.
fn select_override(tag: &str) -> LocaleSelection {
    let mut selection = select_preferred([tag]);
    if let Some(pseudo) = PseudoLocale::from_tag(tag.trim()) {
        // Both generated catalogs use English plural forms and number formatting.
        selection.resolved = FALLBACK;
        selection.pseudo = Some(pseudo);
    }
    selection
}

pub fn system_selection() -> LocaleSelection {
    if let Ok(override_locale) = std::env::var("HOSHI_LOCALE")
        && !override_locale.trim().is_empty()
    {
        return select_override(&override_locale);
    }
    select_preferred(sys_locale::get_locales())
}

fn catalog(locale: SupportedLocale) -> BTreeMap<String, String> {
    let values = merge_catalog(locale.catalog);
    debug_assert!(
        values.is_ok(),
        "invalid embedded {} catalog: {values:?}",
        locale.tag()
    );
    values.unwrap_or_default()
}

fn merge_catalog(areas: &[(&str, &str)]) -> Result<BTreeMap<String, String>, serde_json::Error> {
    let mut values = BTreeMap::new();
    for (_, source) in areas {
        for (key, value) in parse_catalog(source)? {
            values.entry(key).or_insert(value);
        }
    }
    Ok(values)
}

// Deserializing string values rejects malformed catalogs atomically. Callers
// retain the existing locale/key fallback when this returns an error.
fn parse_catalog(source: &str) -> Result<BTreeMap<String, String>, serde_json::Error> {
    serde_json::from_str(source)
}

pub fn apply(ui: &AppWindow, localizer: &Localizer) {
    apply_translations(ui, localizer);
}

/// Applies the selected catalog to the floating Layers host.
pub fn apply_layers(ui: &LayersWindow, localizer: &Localizer) {
    apply_translations(ui, localizer);
}

/// Applies the selected catalog to the floating Tools host.
pub(super) fn apply_tools(ui: &crate::ToolsWindow, localizer: &Localizer) {
    apply_translations(ui, localizer);
}

pub fn apply_history(ui: &HistoryWindow, localizer: &Localizer) {
    apply_translations(ui, localizer);
}

pub fn apply_colors(ui: &ColorPickerWindow, localizer: &Localizer) {
    apply_translations(ui, localizer);
}

fn menu_text(raw: &str, keep_markers: bool) -> String {
    if keep_markers {
        return raw.to_owned();
    }
    let mut chars = raw.chars().peekable();
    let mut title = String::with_capacity(raw.len());
    while let Some(ch) = chars.next() {
        if ch != '&' || chars.next_if_eq(&'&').is_some() {
            title.push(ch);
        }
    }
    title
}

fn apply_locale_and_hints(translations: Translations<'_>, localizer: &Localizer) {
    translations.set_locale(localizer.tag.into());
    translations.set_decimal_separator(localizer.decimal_separator().into());
    translations.on_trim_decimal(|text| text.trim().into());
    let names = KeyNames {
        ctrl: localizer.text("key_ctrl"),
        shift: localizer.text("key_shift"),
        alt: localizer.text("key_alt"),
        enter: localizer.text("key_enter"),
        escape: localizer.text("key_escape"),
        tab: localizer.text("key_tab"),
        delete: localizer.text("key_delete"),
        backspace: localizer.text("key_backspace"),
        page_up: localizer.text("key_page_up"),
        page_down: localizer.text("key_page_down"),
    };
    let hint = |command| shortcuts::label(command, &names).unwrap_or_default().into();
    translations.set_hint_zoom_in(hint(Command::Zoom(Zoom::In)));
    translations.set_hint_zoom_out(hint(Command::Zoom(Zoom::Out)));
    translations.set_hint_zoom_window(hint(Command::Zoom(Zoom::Window)));
    translations.set_hint_actual_size(hint(Command::Zoom(Zoom::Actual)));
    translations.set_hint_layer_add(hint(Command::Layer(LayerCommand::Add)));
    translations.set_hint_layer_delete(hint(Command::Layer(LayerCommand::Delete)));
    translations.set_hint_layer_duplicate(hint(Command::Layer(LayerCommand::Duplicate)));
    translations.set_hint_layer_merge(hint(Command::Layer(LayerCommand::MergeDown)));
    translations.set_hint_layer_move_up(hint(Command::Layer(LayerCommand::MoveUp)));
    translations.set_hint_layer_move_down(hint(Command::Layer(LayerCommand::MoveDown)));
    translations.set_hint_layer_properties(hint(Command::Layer(LayerCommand::Properties)));
    translations.set_hint_undo(hint(Command::Undo));
    translations.set_hint_redo(hint(Command::Redo));
    translations.set_hint_commit(hint(Command::Commit { deselect: true }));
    translations.set_hint_switch_color_slot(hint(Command::SwitchColorSlot));
    translations.set_hint_swap_colors(hint(Command::SwapColors));
    translations.set_hint_cycle_shape(hint(Command::CycleShape { reverse: false }));
    translations.set_hint_cycle_shape_back(hint(Command::CycleShape { reverse: true }));
    translations.set_hint_reset_colors(hint(Command::ResetColors));
    translations.set_hint_tools(hint(Command::TogglePanel(Panel::Tools)));
    let tool_hint = |tool: ToolId| {
        hint(Command::Tool {
            letter: tool.shortcut(),
            reverse: false,
        })
    };
    translations.set_hint_paintbrush(tool_hint(ToolId::Paintbrush));
    translations.set_hint_eraser(tool_hint(ToolId::Eraser));
    translations.set_hint_color_picker(tool_hint(ToolId::ColorPicker));
    translations.set_hint_move_pixels(tool_hint(ToolId::MovePixels));
    translations.set_hint_move_selection(tool_hint(ToolId::MoveSelection));
    translations.set_hint_rectangle_select(tool_hint(ToolId::RectangleSelect));
    translations.set_hint_lasso_select(tool_hint(ToolId::LassoSelect));
    translations.set_hint_ellipse_select(tool_hint(ToolId::EllipseSelect));
    translations.set_hint_magic_wand(tool_hint(ToolId::MagicWand));
    translations.set_hint_paint_bucket(tool_hint(ToolId::PaintBucket));
    translations.set_hint_gradient(tool_hint(ToolId::Gradient));
    translations.set_hint_line_curve(tool_hint(ToolId::LineCurve));
    translations.set_hint_shapes(tool_hint(ToolId::Shapes));
    translations.set_hint_history(hint(Command::TogglePanel(Panel::History)));
    translations.set_hint_layers(hint(Command::TogglePanel(Panel::Layers)));
    translations.set_hint_colors(hint(Command::TogglePanel(Panel::Colors)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPEAT_TITLES: (&str, &str) = ("menu_repeat", "menu_repeat_effect");

    fn menu_groups() -> BTreeMap<String, Vec<String>> {
        let source = include_str!("../ui/main-window.slint").replace("\r\n", "\n");
        let (_, menu_bar) = source.split_once("    MenuBar {\n").unwrap();
        let mut lines = menu_bar.lines().take_while(|line| *line != "    }");
        // Menus are nested by indentation. Dynamic recent paths have no catalog key.
        let mut parents: Vec<(usize, String)> = Vec::new();
        let mut groups = BTreeMap::<String, Vec<String>>::new();
        while let Some(line) = lines.next() {
            let declaration = line.trim_start();
            let is_menu = declaration.starts_with("Menu {");
            if !is_menu && !declaration.starts_with("MenuItem {") {
                continue;
            }
            let depth = line.len() - declaration.len();
            while parents
                .last()
                .is_some_and(|(parent_depth, _)| *parent_depth >= depth)
            {
                parents.pop();
            }
            let (_, title) = declaration
                .split_once("title: MenusText.")
                .or_else(|| {
                    lines
                        .next()
                        .and_then(|line| line.split_once("title: MenusText."))
                })
                .unwrap();
            let key = match title.split_once(';').unwrap().0 {
                "repeat" => REPEAT_TITLES.0.to_owned(),
                key => key.replace('-', "_"),
            };
            let group = parents.last().map_or("", |(_, parent)| parent);
            groups
                .entry(group.to_owned())
                .or_default()
                .push(key.clone());
            if is_menu {
                parents.push((depth, key));
            }
        }
        groups
    }

    #[test]
    fn menu_access_keys_are_unique_within_each_menu() {
        let groups = menu_groups();
        let (repeat, alternative) = REPEAT_TITLES;
        let title_keys: BTreeSet<_> = groups
            .values()
            .flatten()
            .map(String::as_str)
            .chain([alternative])
            .collect();
        for locale in LOCALES {
            let values = catalog(locale);
            let tag = locale.tag();
            let catalog_keys: BTreeSet<_> = values
                .keys()
                .map(String::as_str)
                .filter(|key| key.starts_with("menu_"))
                .collect();
            assert_eq!(title_keys, catalog_keys);
            let access_letter = |key: &str| {
                let mut chars = values[key].chars().peekable();
                let mut marker = None;
                while let Some(ch) = chars.next() {
                    if ch == '&' && chars.next_if_eq(&'&').is_none() {
                        let letter = chars.next().filter(|letter| {
                            if tag == FALLBACK.tag() && key == "menu_layer_rotate_180" {
                                *letter == '1'
                            } else {
                                letter.is_alphabetic()
                            }
                        });
                        assert!(letter.is_some() && marker.is_none(), "{tag}: {key}");
                        marker = letter;
                    }
                }
                marker.unwrap_or_else(|| panic!("{tag}: missing marker in {key}"))
            };
            assert_eq!(access_letter(repeat), access_letter(alternative), "{tag}");
            for keys in groups.values() {
                let mut letters = BTreeSet::new();
                for key in keys {
                    let letter = access_letter(key);
                    assert!(
                        letters.insert(letter.to_lowercase().collect::<String>()),
                        "{tag}: duplicate marker in {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn menu_text_strips_markers_and_preserves_literal_ampersands() {
        assert_eq!(menu_text("&Open && &Save", false), "Open & Save");
        assert_eq!(menu_text("&Open && &Save", true), "&Open && &Save");
        assert_eq!(menu_text("Plain", false), "Plain");
    }

    #[test]
    fn loaded_menu_titles_follow_platform_marker_rules() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        for locale in LOCALES.iter().map(locales::LocaleInfo::tag) {
            let localizer = Localizer::new(&select_preferred([locale]));
            apply(&window, &localizer);
            let translations = window.global::<Translations>();
            let titles = loaded_menu_titles(&window);
            assert_eq!(
                titles.keys().copied().collect::<BTreeSet<_>>(),
                UI_CATALOG_KEYS
                    .iter()
                    .copied()
                    .filter(|key| key.starts_with("menu_"))
                    .collect::<BTreeSet<_>>()
            );
            for (key, title) in titles {
                assert_eq!(
                    title.as_str(),
                    menu_text(localizer.text(key), cfg!(windows)),
                    "{locale}: {key}"
                );
                if !cfg!(windows) {
                    assert!(!title.contains('&'), "{locale}: {key}");
                }
            }
            assert_eq!(translations.get_save().as_str(), localizer.text("save"));
            assert_eq!(translations.get_undo().as_str(), localizer.text("undo"));
            assert_eq!(translations.get_redo().as_str(), localizer.text("redo"));
            assert_eq!(
                translations.get_clear_recent().as_str(),
                localizer.text("clear_recent")
            );
            assert_eq!(
                translations.get_crop_to_selection().as_str(),
                localizer.text("crop_to_selection")
            );
        }
    }

    fn string_properties(source: &str) -> BTreeSet<String> {
        let tokens: Vec<_> = source
            .lines()
            .flat_map(|line| {
                line.split_once("//")
                    .map_or(line, |(code, _)| code)
                    .split_whitespace()
            })
            .collect();
        tokens
            .windows(4)
            .filter_map(|parts| match parts {
                ["in-out", "property", "<string>", name] => {
                    Some(name.trim_end_matches([';', ':']).to_owned())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn slint_string_properties_match_the_catalog() {
        let computed = [
            "hint-actual-size",
            "hint-color-picker",
            "hint-colors",
            "hint-commit",
            "hint-cycle-shape",
            "hint-cycle-shape-back",
            "hint-eraser",
            "hint-gradient",
            "hint-history",
            "hint-layer-add",
            "hint-layer-delete",
            "hint-layer-duplicate",
            "hint-layer-merge",
            "hint-layer-move-up",
            "hint-layer-move-down",
            "hint-layer-properties",
            "hint-layers",
            "hint-move-pixels",
            "hint-move-selection",
            "hint-rectangle-select",
            "hint-lasso-select",
            "hint-ellipse-select",
            "hint-magic-wand",
            "hint-paint-bucket",
            "hint-paintbrush",
            "hint-redo",
            "hint-reset-colors",
            "hint-line-curve",
            "hint-shapes",
            "hint-swap-colors",
            "hint-switch-color-slot",
            "hint-tools",
            "hint-undo",
            "hint-zoom-in",
            "hint-zoom-out",
            "hint-zoom-window",
            "locale",
        ];
        let expected: BTreeSet<_> = UI_CATALOG_KEYS
            .iter()
            .map(|key| key.replace('_', "-"))
            .chain(computed.map(str::to_owned))
            .collect();
        let mut actual = string_properties(include_str!("../ui/localization.slint"));
        let areas = [
            (include_str!("../ui/text/colors.slint"), keys::colors::UI),
            (include_str!("../ui/text/dialogs.slint"), keys::dialogs::UI),
            (include_str!("../ui/text/errors.slint"), keys::errors::UI),
            (include_str!("../ui/text/history.slint"), keys::history::UI),
            (include_str!("../ui/text/layers.slint"), keys::layers::UI),
            (include_str!("../ui/text/menus.slint"), keys::menus::UI),
            (include_str!("../ui/text/tools.slint"), keys::tools::UI),
        ];
        for (source, keys) in areas {
            let properties = string_properties(source);
            assert_eq!(
                properties,
                keys.iter().map(|key| key.replace('_', "-")).collect()
            );
            assert!(
                actual.is_disjoint(&properties),
                "duplicate translation properties"
            );
            actual.extend(properties);
        }

        let extra: Vec<_> = actual.difference(&expected).collect();
        let missing: Vec<_> = expected.difference(&actual).collect();
        assert!(
            extra.is_empty() && missing.is_empty(),
            "extra Slint translation properties: {extra:?}; missing properties: {missing:?}"
        );
    }

    fn validate_catalog(locale: SupportedLocale, values: &BTreeMap<String, String>) {
        validate_messages(locale.tag(), values, &catalog(FALLBACK), REQUIRED_KEYS);
    }

    fn validate_messages(
        tag: &str,
        values: &BTreeMap<String, String>,
        english_entries: &BTreeMap<String, String>,
        required: &[&str],
    ) {
        // Register a family once by its base. English defines which keys expand.
        let bases: BTreeSet<_> = english_entries
            .keys()
            .map(|key| match key.rsplit_once('_') {
                Some((base, suffix)) if PluralCategory::get_for_cldr_string(suffix).is_some() => {
                    assert!(
                        english_entries.contains_key(&format!("{base}_other")),
                        "missing en-US catalog key {base}_other"
                    );
                    base
                }
                _ => key.as_str(),
            })
            .collect();
        assert_eq!(bases.into_iter().collect::<Vec<_>>(), required);
        let rules = cardinal_rules(tag).expect("cardinal rules for catalog locale");
        let mut schema = BTreeMap::new();
        for &key in required {
            let other = format!("{key}_other");
            if let Some(reference) = english_entries.get(&other) {
                for category in rules.categories() {
                    schema.insert(plural_key(key, category), reference);
                }
            } else {
                schema.insert(key.to_owned(), &english_entries[key]);
            }
        }
        assert_eq!(
            values.keys().collect::<Vec<_>>(),
            schema.keys().collect::<Vec<_>>(),
            "embedded {tag} catalog does not match the required schema"
        );
        for (key, value) in values {
            let actual = placeholder_names(value)
                .unwrap_or_else(|error| panic!("invalid {tag} catalog key {key}: {error}"));
            let reference = schema[key];
            let expected = placeholder_names(reference)
                .unwrap_or_else(|error| panic!("invalid en-US catalog key {key}: {error}"));
            assert_eq!(
                actual, expected,
                "placeholder schema differs for {tag} catalog key {key}"
            );
        }
    }

    fn plural_messages(forms: &[&str]) -> BTreeMap<String, String> {
        forms
            .iter()
            .map(|form| (format!("items_{form}"), format!("{{count}} {form}")))
            .collect()
    }

    #[test]
    fn numbers_use_resolved_locale_and_trim_fraction_zeros() {
        let en = Localizer::new(&select_preferred(["en-US"]));
        assert_eq!(en.integer(1234), "1,234");
        assert_eq!(en.integer(-1234), "-1,234");
        assert_eq!(en.decimal_separator(), ".");
        assert_eq!(en.decimal(0.125, 3), "0.125");
        assert_eq!(en.decimal(0.5, 3), "0.5");

        let es = Localizer::new(&select_preferred(["es-ES"]));
        let prefs =
            DecimalFormatterPreferences::from_locale_strict(&"es-ES".parse().unwrap()).unwrap();
        let formatter = DecimalFormatter::try_new(prefs, Default::default()).unwrap();
        let expected = formatter.format(&"1234.5".parse().unwrap()).to_string();
        assert_eq!(es.decimal_separator(), ",");
        assert_eq!(es.decimal(1234.5, 1), expected);
        // Spanish uses a decimal comma and groups five-digit integers with a period.
        assert_eq!(es.decimal(12345.5, 3), "12.345,5");
    }

    #[test]
    fn decimal_fields_trim_only_outer_whitespace_and_never_group_digits() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        let translations = window.global::<Translations>();
        for (locale, formatted) in [("en-US", "12345.5"), ("es-ES", "12345,5")] {
            apply(&window, &Localizer::new(&select_preferred([locale])));
            assert_eq!(translations.invoke_format_decimal(12345.5), formatted);
            let padded = format!("  {formatted}  ");
            assert!(translations.invoke_is_decimal(padded.as_str().into()));
            assert_eq!(translations.invoke_parse_decimal(padded.into()), 12345.5);
            assert!(!translations.invoke_is_decimal("1 2".into()));
            assert!(!translations.invoke_is_decimal("1,2.3".into()));
            assert_eq!(
                translations.invoke_is_decimal("1,5".into()),
                locale == "es-ES"
            );
        }
    }

    fn plural_localizer(tag: &str, forms: &[&str]) -> Localizer {
        Localizer {
            tag: FALLBACK.tag(),
            rules: Some(Rc::new(cardinal_rules(tag).unwrap())),
            numbers: None,
            values: Rc::new(plural_messages(forms)),
            fallback: Rc::new(plural_messages(&["one", "other"])),
        }
    }

    #[test]
    fn plural_selects_cardinal_forms_and_formats_the_supplied_count() {
        let check = |tag: &str, forms: &[&str], cases: &[(u64, &str)]| {
            let localizer = plural_localizer(tag, forms);
            validate_messages(tag, &localizer.values, &localizer.fallback, &["items"]);
            for &(count, form) in cases {
                let display = format!("[{count}]");
                assert_eq!(
                    localizer.plural("items", count, &[("count", &display)]),
                    format!("{display} {form}"),
                    "{tag}"
                );
            }
        };
        check(
            "en-US",
            &["one", "other"],
            &[(1, "one"), (0, "other"), (2, "other")],
        );
        check(
            "ru",
            &["one", "few", "many", "other"],
            &[
                (1, "one"),
                (2, "few"),
                (5, "many"),
                (21, "one"),
                (11, "many"),
            ],
        );
        check(
            "ja",
            &["other"],
            &[
                (0, "other"),
                (1, "other"),
                (2, "other"),
                (u64::MAX, "other"),
            ],
        );
    }

    #[test]
    fn plural_prefers_local_other_then_uses_english_cardinal_rules() {
        let localizer = plural_localizer("ru", &["other"]);
        assert_eq!(localizer.plural("items", 1, &[("count", "1")]), "1 other");
        let missing = plural_localizer("ru", &[]);
        assert_eq!(missing.plural("items", 1, &[("count", "1")]), "1 one");
        assert_eq!(missing.plural("items", 21, &[("count", "21")]), "21 other");
    }

    #[test]
    #[should_panic(expected = "embedded ru catalog does not match the required schema")]
    fn plural_validator_rejects_missing_few() {
        let localizer = plural_localizer("ru", &["one", "many", "other"]);
        validate_messages("ru", &localizer.values, &localizer.fallback, &["items"]);
    }

    #[test]
    #[should_panic(expected = "missing en-US catalog key items_other")]
    fn plural_validator_requires_english_other() {
        let values = plural_messages(&["one"]);
        validate_messages("en-US", &values, &values, &["items"]);
    }

    #[test]
    #[should_panic(expected = "embedded ja catalog does not match the required schema")]
    fn plural_validator_rejects_extra_one() {
        let localizer = plural_localizer("ja", &["one", "other"]);
        validate_messages("ja", &localizer.values, &localizer.fallback, &["items"]);
    }

    #[test]
    fn registered_keys_match_each_english_catalog_area() {
        let areas: BTreeMap<_, _> = FALLBACK.catalog.iter().copied().collect();
        assert_eq!(AREA_KEYS.len(), areas.len());
        for &(area, ui, rust) in AREA_KEYS {
            let entries = parse_catalog(areas[area]).unwrap();
            let bases: BTreeSet<_> = entries
                .keys()
                .map(|key| match key.rsplit_once('_') {
                    Some((base, "zero" | "one" | "two" | "few" | "many" | "other")) => base,
                    _ => key.as_str(),
                })
                .collect();
            assert_eq!(
                ui.iter().chain(rust).copied().collect::<BTreeSet<_>>(),
                bases,
                "{area}"
            );
        }
    }

    #[test]
    fn every_catalog_matches_the_required_keys_and_placeholder_schema() {
        for locale in LOCALES {
            validate_catalog(locale, &catalog(locale));
        }
    }

    #[test]
    fn catalog_areas_merge_atomically_in_registry_order() {
        let first = ("first", r#"{"a":"first"}"#);
        let second = ("second", r#"{"a":"second","b":"second"}"#);
        let values = merge_catalog(&[first, second]).unwrap();
        assert_eq!(values["a"], "first");
        assert_eq!(values["b"], "second");
        assert!(merge_catalog(&[first, ("broken", "{")]).is_err());
    }

    #[test]
    fn malformed_catalogs_use_an_empty_release_fallback_without_panicking() {
        for source in ["{", "[]", "null", r#"{"valid":"text","invalid":1}"#] {
            // This is the same release fallback used after catalog's debug assertion.
            let values = parse_catalog(source).unwrap_or_default();
            assert!(values.is_empty(), "{source}");
        }
        assert_eq!(
            parse_catalog(r#"{"valid":"text"}"#).unwrap()["valid"],
            "text"
        );
    }

    #[test]
    #[should_panic(expected = "embedded es-ES catalog does not match the required schema")]
    fn catalog_validator_rejects_a_key_mismatch() {
        let spanish = select_preferred(["es-ES"]).resolved;
        let mut values = catalog(spanish);
        values.remove("activate_document");
        validate_catalog(spanish, &values);
    }

    #[test]
    #[should_panic(
        expected = "placeholder schema differs for es-ES catalog key save_failed_preserved"
    )]
    fn catalog_validator_rejects_a_placeholder_mismatch() {
        let spanish = select_preferred(["es-ES"]).resolved;
        let mut values = catalog(spanish);
        values.insert("save_failed_preserved".to_owned(), "{path}".to_owned());
        validate_catalog(spanish, &values);
    }

    #[test]
    fn placeholder_errors_preserve_the_failure_kind_and_invalid_name() {
        assert_eq!(
            placeholder_names("missing {close"),
            Err(PlaceholderError::Unclosed)
        );
        assert_eq!(
            placeholder_names("stray close}"),
            Err(PlaceholderError::Unopened)
        );
        assert_eq!(
            placeholder_names("bad {Error}"),
            Err(PlaceholderError::InvalidName("Error".into()))
        );
    }

    #[test]
    fn locale_selection_normalizes_tags_and_falls_back_deterministically() {
        assert_eq!(select_preferred(["es_MX"]).resolved.tag(), "es-ES");
        assert_eq!(select_preferred([" es-ES "]).resolved.tag(), "es-ES");
        assert_eq!(select_preferred(["en-GB"]).resolved.tag(), "en-US");
        assert_eq!(
            select_preferred(["invalid", "es-MX"]).resolved.tag(),
            "es-ES"
        );
        assert_eq!(select_preferred(["invalid"]).resolved.tag(), "en-US");
    }

    #[test]
    fn undo_tooltip_shows_the_shortcut_in_both_catalogs() {
        use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
        use slint::{ComponentHandle, LogicalPosition, LogicalSize, platform::WindowEvent};
        use std::time::Duration;

        slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
            i_slint_backend_testing::TestingBackendOptions {
                mock_time: true,
                threading: false,
                renderer_name: Some("software".into()),
            },
        )))
        .unwrap();
        for locale in LOCALES.iter().map(locales::LocaleInfo::tag) {
            let window = AppWindow::new().unwrap();
            apply(&window, &Localizer::new(&select_preferred([locale])));
            window.set_can_undo(true);
            window.window().set_size(LogicalSize::new(1120., 850.));
            window.show().unwrap();
            window.window().take_snapshot().unwrap();
            let translations = window.global::<Translations>();
            let undo = translations.get_undo();
            let button = ElementHandle::find_by_accessible_label(&window, &undo)
                .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
                .unwrap();
            let origin = button.absolute_position();
            let size = button.size();
            window.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(
                    origin.x + size.width / 2.,
                    origin.y + size.height / 2.,
                ),
            });
            mock_elapsed_time(Duration::ZERO);
            mock_elapsed_time(Duration::from_millis(1000));
            window.window().take_snapshot().unwrap();
            let label = if cfg!(target_os = "macos") {
                "⌘Z"
            } else {
                "Ctrl+Z"
            };
            assert!(
                ElementHandle::find_by_accessible_label(&window, &format!("{undo} · {label}"))
                    .next()
                    .is_some()
            );
            window.hide().unwrap();
        }
    }

    #[test]
    fn pencil_hint_matches_the_tool_shortcut_in_every_catalog() {
        let shortcut = ToolId::Pencil.shortcut().to_ascii_uppercase().to_string();
        for locale in LOCALES {
            assert_eq!(catalog(locale)["hint_pencil"], shortcut, "{}", locale.tag());
        }
    }

    #[test]
    fn shape_option_labels_follow_the_selected_locale() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        apply(&window, &Localizer::new(&select_preferred(["es-ES"])));
        let translations = window.global::<Translations>();
        assert_eq!(translations.get_bounds_width(), "Ancho de la forma");
        let tools = window.global::<crate::ToolsText>();
        assert_eq!(tools.get_line_dash(), "Guiones");
        assert_eq!(translations.get_antialiasing(), "Suavizado");
    }

    #[test]
    fn brush_option_labels_follow_the_selected_locale() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        apply(&window, &Localizer::new(&select_preferred(["es-ES"])));
        let translations = window.global::<Translations>();
        let tools = window.global::<crate::ToolsText>();
        assert_eq!(tools.get_brush_hardness(), "Dureza");
        assert_eq!(tools.get_brush_spacing(), "Espaciado");
        assert_eq!(tools.get_brush_fill(), "Relleno");
        assert_eq!(translations.get_path_smoothing(), "Suavizado del trazo");
    }

    #[test]
    fn duplicate_layer_uses_the_spanish_copy_name() {
        use slint::Model;
        i_slint_backend_testing::init_no_event_loop();
        let app = crate::create_app_with_all_panels().unwrap();
        app.ui.invoke_layer_rename("Background".into());
        let text = Localizer::new(&select_preferred(["es-ES"]));
        apply(&app.ui, &text);
        crate::layers::bind(&app.ui, app.controller.clone(), &text);
        app.ui.invoke_layer_duplicate();
        assert_eq!(
            app.ui.get_layers_rows().row_data(0).unwrap().name,
            "Copia de Background"
        );
        assert_eq!(
            app.ui.global::<crate::LayersText>().get_layer_duplicate(),
            "Duplicar capa"
        );
    }

    #[test]
    fn color_window_labels_follow_the_selected_locale() {
        i_slint_backend_testing::init_no_event_loop();
        let window = ColorPickerWindow::new().unwrap();
        window.set_expanded(true);
        apply_colors(&window, &Localizer::new(&select_preferred(["es-ES"])));
        for label in [
            "Restaurar el color original",
            "Importar paleta",
            "Cerrar el panel de ajustes",
        ] {
            assert_eq!(
                i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, label)
                    .count(),
                1,
                "{label}"
            );
        }
    }

    #[test]
    fn image_dialog_labels_follow_the_selected_locale() {
        use slint::ComponentHandle;
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        apply(&window, &Localizer::new(&select_preferred(["es-ES"])));
        window
            .window()
            .set_size(slint::LogicalSize::new(1120., 760.));
        window.show().unwrap();
        window
            .global::<crate::ImageSettingsState>()
            .set_image_dialog_kind(crate::ImageDialog::CanvasSize);
        for label in [
            "Aplicar la configuración de imagen",
            "Anclaje del lienzo Arriba a la izquierda",
            "Relleno del fondo de la imagen",
        ] {
            assert_eq!(
                i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, label)
                    .count(),
                1,
                "{label}"
            );
        }
    }

    #[test]
    fn every_catalog_has_the_same_nonempty_keys() {
        for locale in LOCALES {
            let values = catalog(locale);
            validate_catalog(locale, &values);
            assert!(
                values.values().all(|value| !value.trim().is_empty()),
                "{}",
                locale.tag()
            );
        }
    }

    #[test]
    fn formatting_replaces_named_arguments_without_reinterpreting_values() {
        let localizer = Localizer::new(&select_preferred(["en-US"]));
        let rendered = localizer.format(
            "save_failed_preserved",
            &[
                ("path", "{error}.png"),
                ("error", "disk {path} unavailable"),
            ],
        );
        assert!(rendered.contains("{error}.png"));
        assert!(rendered.contains("disk {path} unavailable"));
    }

    #[test]
    fn formatting_preserves_remaining_template_when_arguments_or_braces_are_missing() {
        assert_eq!(
            format_template(
                "Saved {path}: {missing}; {error}",
                &[("path", "a.png"), ("error", "disk")]
            ),
            "Saved a.png: {missing}; {error}"
        );
        assert_eq!(
            format_template("Saved {path}: {unclosed", &[("path", "a.png")]),
            "Saved a.png: {unclosed"
        );
    }

    #[test]
    fn placeholder_schema_rejects_malformed_names_and_braces() {
        assert!(placeholder_names("missing {close").is_err());
        assert!(placeholder_names("stray close}").is_err());
        assert!(placeholder_names("bad {Error}").is_err());
        assert_eq!(
            placeholder_names("{path}: {error}; again {path}").unwrap(),
            BTreeSet::from(["error".to_owned(), "path".to_owned()])
        );
    }
}
