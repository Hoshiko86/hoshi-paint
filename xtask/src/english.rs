//! Guard for the rule "no user-facing text in Rust source" (#92, #119).
//!
//! User copy lives in `apps/desktop/i18n/*.json`; Rust carries kinds
//! and data. This test scans non-test Rust source of the app crates for string
//! literals that read like English prose, a capitalized word followed later
//! by a lowercase word, and fails on any not in `ALLOWED`.
//!
//! Not flagged: comments, `#[error(..)]` developer text, `eprintln!` logs,
//! `expect`/`panic!`/`debug_assert` messages, and test modules. The scan skips
//! external `tests.rs` modules and stops at the first `#[cfg(test)]` module
//! in each remaining file. Write developer-only text in
//! lowercase so it never looks like UI copy.
//!
//! A second test applies a stricter rule to the Slint layouts in
//! `SLINT_UI`: any literal with two consecutive ASCII letters is copy, unless
//! it is an import path, an `@image-url(..)` or listed in `SLINT_ALLOWED`.
//! Lowercase kebab-case internal keys are also exempt, only as `id:`/`action:`
//! model values, `choose-tool(` arguments, or right-hand literals in
//! `selected-tool ==`/`!=` comparisons. Lowercase text elsewhere remains copy.
//! A literal whose position cannot be determined is treated as copy.
//! Layouts read text from the `Translations` global instead.

/// Crates whose source the guard scans.
#[cfg(test)]
const ROOTS: &[&str] = &[
    "crates/hoshi-core/src",
    "crates/hoshi-controller/src",
    "apps/desktop/src",
];

/// `(file, literal prefix)` pairs that are allowed, each with a reason.
#[cfg(test)]
/// Empty since the About box moved to `ui/main-window.slint` (`SLINT_ALLOWED`).
const ALLOWED: &[(&str, &str)] = &[];

/// Slint layouts the stricter `.slint` scan covers.
#[cfg(test)]
const SLINT_UI: &str = "apps/desktop/ui";

/// `(file, literal)` pairs allowed in `.slint` layouts, each with a reason.
#[cfg(test)]
const SLINT_ALLOWED: &[(&str, &str)] = &[
    // Window titles end with the product name, which is not translated.
    ("colors.slint", " · Hoshi Paint"),
    ("history.slint", " · Hoshi Paint"),
    // The hexadecimal channel symbol, like R/G/B and H/S/V.
    ("colors.slint", "Hex"),
    // Main window: product name (default title and About heading) and font.
    ("main-window.slint", "Hoshi Paint"),
    ("main-window.slint", "DejaVu Sans"),
    // About box: copyright and license notices stay as written.
    (
        "main-window.slint",
        r"Copyright 2026 Hoshi Paint contributors\nGNU GPL version 3 only · GPL-3.0-only",
    ),
    (
        "main-window.slint",
        r"Icons: Lucide 1.71.0 · lucide.dev\nISC / MIT · Lucide and Feather contributors\nCursor adapted with contrast outline. See THIRD_PARTY_NOTICES.md.",
    ),
];

/// Literals on a `.slint` line that read as copy: two consecutive ASCII
/// letters after removing interpolations, imports, image paths and internal keys.
#[cfg(test)]
fn slint_copy(line: &str) -> Vec<String> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//")
        || trimmed.starts_with("import ")
        || trimmed.starts_with("export {")
    {
        return Vec::new();
    }
    let mut code = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find("@image-url(") {
        code.push_str(&rest[..start]);
        rest = rest[start..]
            .find(')')
            .map_or("", |end| &rest[start + end + 1..]);
    }
    code.push_str(rest);
    slint_copy_at_offsets(&code, slint_literal_offsets(&code, literals(&code)))
}

/// Locate every literal, retaining unknown positions after the first failure.
#[cfg(test)]
fn slint_literal_offsets(code: &str, texts: Vec<String>) -> Vec<(Option<usize>, String)> {
    let mut offset = Some(0);
    texts
        .into_iter()
        .map(|text| {
            // `literals` retains escape bytes, so lengths locate repeated text.
            let start = offset.and_then(|offset| {
                code.get(offset..)
                    .and_then(|rest| rest.find('"'))
                    .map(|start| start + offset)
            });
            offset = start.and_then(|start| start.checked_add(text.len())?.checked_add(2));
            (start, text)
        })
        .collect()
}

/// Apply the copy rule, exempting internal keys only at known positions.
#[cfg(test)]
fn slint_copy_at_offsets(code: &str, texts: Vec<(Option<usize>, String)>) -> Vec<String> {
    texts
        .into_iter()
        .filter(|(start, text)| {
            if start
                .and_then(|start| code.get(..start))
                .is_some_and(|prefix| slint_internal_key(prefix, text))
            {
                return false;
            }
            let mut plain = String::with_capacity(text.len());
            let mut depth = 0usize;
            let mut chars = text.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\\' && chars.peek() == Some(&'{') {
                    chars.next();
                    depth += 1;
                } else if depth > 0 {
                    if c == '}' {
                        depth -= 1;
                    }
                } else {
                    plain.push(c);
                }
            }
            plain
                .as_bytes()
                .windows(2)
                .any(|pair| pair[0].is_ascii_alphabetic() && pair[1].is_ascii_alphabetic())
        })
        .map(|(_, text)| text)
        .collect()
}

/// Only lowercase kebab-case literals in tool/model key positions are internal.
#[cfg(test)]
fn slint_internal_key(prefix: &str, text: &str) -> bool {
    if !text.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        || !text.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
        || slint_in_line_comment(prefix)
    {
        return false;
    }
    let prefix = prefix.trim_end();
    if let Some(field) = prefix.strip_suffix(':') {
        let field = field.trim_end();
        return ["id", "action"].iter().any(|name| {
            field.strip_suffix(name).is_some_and(|before| {
                let before = before.trim_end();
                before.is_empty() || before.ends_with(['{', ','])
            })
        });
    }
    if let Some(call) = prefix.strip_suffix('(') {
        return slint_last_name(call.trim_end()).rsplit('.').next() == Some("choose-tool");
    }
    if let Some(left) = prefix
        .strip_suffix("==")
        .or_else(|| prefix.strip_suffix("!="))
    {
        return slint_last_name(left.trim_end()).rsplit('.').next() == Some("selected-tool");
    }
    false
}

#[cfg(test)]
fn slint_last_name(prefix: &str) -> &str {
    prefix
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
        .next()
        .unwrap_or_default()
}

#[cfg(test)]
fn slint_in_line_comment(prefix: &str) -> bool {
    let mut quoted = false;
    let mut chars = prefix.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted && c == '\\' {
            chars.next();
        } else if c == '"' {
            quoted = !quoted;
        } else if !quoted && c == '/' && chars.peek() == Some(&'/') {
            return true;
        }
    }
    false
}

/// Whether a line's literals are exempt: comments and developer-only text.
#[cfg(test)]
fn exempt(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//")
        || trimmed.starts_with("#[error")
        || trimmed.starts_with('*')
        || [
            "eprintln!",
            "expect(",
            "debug_assert",
            "panic!",
            "unreachable!",
        ]
        .iter()
        .any(|marker| line.contains(marker))
}

/// The contents of each double-quoted string literal on `line`.
#[cfg(test)]
fn literals(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        text.push('\\');
                        text.push(escaped);
                    }
                }
                '"' => break,
                c => text.push(c),
            }
        }
        found.push(text);
    }
    found
}

/// A capitalized word (an uppercase letter then lowercase letters), followed
/// later by a space and a lowercase letter: "Choose a file", not "PNG" or
/// "hoshi_core".
#[cfg(test)]
fn reads_like_prose(text: &str) -> bool {
    let mut chars = text.chars();
    let starts_capitalized = chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.next().is_some_and(|c| c.is_ascii_lowercase());
    starts_capitalized
        && text
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0] == b' ' && pair[1].is_ascii_lowercase())
}

/// Yields sorted UI-relative names with forward slashes and their layout sources.
#[cfg(test)]
pub(crate) fn slint_sources(ui: &std::path::Path) -> impl Iterator<Item = (String, String)> {
    use std::path::{Path, PathBuf};

    fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                collect(&path, files);
            } else if path.extension().is_some_and(|ext| ext == "slint") {
                files.push(path);
            }
        }
    }

    let mut files = Vec::new();
    collect(ui, &mut files);
    files.sort();
    assert!(!files.is_empty(), "no .slint files under {}", ui.display());
    files.into_iter().map(move |path| {
        let name = path
            .strip_prefix(ui)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        (name, std::fs::read_to_string(path).unwrap())
    })
}

/// Runs a scanner against an isolated UI directory containing a nested layout.
#[cfg(test)]
pub(crate) fn with_nested_layout(label: &str, source: &str, scan: impl FnOnce(&std::path::Path)) {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "hoshi-slint-{label}-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let ui = dir.join("ui");
    fs::create_dir_all(ui.join("sub")).unwrap();
    fs::write(ui.join("sub/bad.slint"), source).unwrap();
    scan(&ui);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }

    #[test]
    fn no_user_facing_english_in_rust_source() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut found = Vec::new();
        for dir in ROOTS {
            let mut files = Vec::new();
            rust_files(&root.join(dir), &mut files);
            files.sort();
            for file in files {
                let relative = file
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if relative.ends_with("/tests.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&file).unwrap();
                let lines: Vec<&str> = source.lines().collect();
                for (index, line) in lines.iter().enumerate() {
                    let test_module = line.trim() == "#[cfg(test)]"
                        && lines.get(index + 1).is_some_and(|next| {
                            next.trim_start().starts_with("mod ")
                                || next.trim_start().starts_with("pub mod ")
                        });
                    if test_module {
                        break;
                    }
                    if exempt(line) {
                        continue;
                    }
                    for text in literals(line) {
                        let allowed = ALLOWED
                            .iter()
                            .any(|(path, prefix)| *path == relative && text.starts_with(prefix));
                        if reads_like_prose(&text) && !allowed {
                            found.push(format!("{relative}:{}: \"{text}\"", index + 1));
                        }
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "user-facing English in Rust source; move it to the i18n catalogs \
             (or write developer-only text in lowercase):\n{}",
            found.join("\n")
        );
    }

    fn english_findings(dir: &Path) -> Vec<String> {
        let mut found = Vec::new();
        for (name, source) in slint_sources(dir) {
            for (index, line) in source.lines().enumerate() {
                for text in slint_copy(line) {
                    if !SLINT_ALLOWED.contains(&(name.as_str(), text.as_str())) {
                        found.push(format!("{name}:{}: \"{text}\"", index + 1));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn no_english_literals_in_slint_layouts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(SLINT_UI);
        let found = english_findings(&dir);
        assert!(
            found.is_empty(),
            "English in .slint layouts; add a Translations property and catalog keys:\n{}",
            found.join("\n")
        );
    }

    type SlintChars<'a> = std::iter::Peekable<std::str::CharIndices<'a>>;

    fn skip_slint_quote(chars: &mut SlintChars<'_>, line: &mut usize) {
        while let Some((_, ch)) = chars.next() {
            match ch {
                '"' => break,
                '\\' => {
                    if chars.next().is_some_and(|(_, c)| c == '\n') {
                        *line += 1;
                    }
                }
                '\n' => *line += 1,
                _ => {}
            }
        }
    }

    fn skip_slint_block(chars: &mut SlintChars<'_>, line: &mut usize) {
        let mut depth = 1;
        while let Some((_, ch)) = chars.next() {
            match ch {
                '\n' => *line += 1,
                '/' if chars.next_if(|(_, c)| *c == '*').is_some() => depth += 1,
                '*' if chars.next_if(|(_, c)| *c == '/').is_some() => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    // Comments and quoted braces never establish an element scope.
    fn slint_element_tokens(source: &str) -> Vec<(&str, usize)> {
        let mut tokens = Vec::new();
        let mut chars = source.char_indices().peekable();
        let mut line = 1;
        while let Some((start, ch)) = chars.next() {
            match ch {
                '\n' => line += 1,
                '/' if chars.next_if(|(_, c)| *c == '/').is_some() => {
                    for (_, c) in chars.by_ref() {
                        if c == '\n' {
                            line += 1;
                            break;
                        }
                    }
                }
                '/' if chars.next_if(|(_, c)| *c == '*').is_some() => {
                    skip_slint_block(&mut chars, &mut line)
                }
                '"' => skip_slint_quote(&mut chars, &mut line),
                c if c.is_ascii_alphabetic() || c == '_' => {
                    let mut end = start + 1;
                    while let Some((position, _)) =
                        chars.next_if(|(_, c)| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                    {
                        end = position + 1;
                    }
                    tokens.push((&source[start..end], line));
                }
                '{' | '}' | ':' => tokens.push((&source[start..start + 1], line)),
                _ => {}
            }
        }
        tokens
    }

    fn icon_button_lines(source: &str) -> Vec<usize> {
        let tokens = slint_element_tokens(source);
        let mut stack = Vec::new();
        let mut found = Vec::new();
        for (i, &(token, _)) in tokens.iter().enumerate() {
            match token {
                "{" => {
                    let button = i
                        .checked_sub(1)
                        .and_then(|n| tokens.get(n))
                        .filter(|(name, _)| *name == "Button")
                        .map(|(_, line)| *line);
                    stack.push((button, false, false));
                }
                "}" => {
                    if let Some((Some(line), true, false)) = stack.pop() {
                        found.push(line);
                    }
                }
                "icon" | "text" if tokens.get(i + 1).is_some_and(|(t, _)| *t == ":") => {
                    if let Some((_, icon, text)) = stack.last_mut() {
                        if token == "icon" {
                            *icon = true;
                        } else {
                            *text = true;
                        }
                    }
                }
                _ => {}
            }
        }
        found
    }

    fn icon_findings(dir: &Path) -> Vec<String> {
        let mut found = Vec::new();
        for (name, source) in slint_sources(dir) {
            for line in icon_button_lines(&source) {
                found.push(format!(
                    "{name}:{line}: use IconButton for an icon-only control"
                ));
            }
        }
        found
    }

    #[test]
    fn nested_layout_reports_relative_names_for_copy_and_icons() {
        with_nested_layout(
            "english",
            r#"Text { text: "Units"; }
Button { icon: image; }"#,
            |ui| {
                assert_eq!(english_findings(ui), [r#"sub/bad.slint:1: "Units""#]);
                assert_eq!(
                    icon_findings(ui),
                    ["sub/bad.slint:2: use IconButton for an icon-only control"]
                );
            },
        );
    }

    #[test]
    fn no_std_icon_buttons_in_slint_layouts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(SLINT_UI);
        let found = icon_findings(&dir);
        assert!(
            found.is_empty(),
            "icon-only std Button; use IconButton:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn icon_guard_tracks_element_scope_across_lines_and_nested_tooltips() {
        assert_eq!(
            icon_button_lines("Button {\n enabled: true;\n icon: image;\n}"),
            [1]
        );
        assert!(
            icon_button_lines("IconButton { icon: image; } Button { text: title; }").is_empty()
        );
        assert_eq!(
            icon_button_lines(r#"Button { Tooltip { Text { text: "} icon: {"; } } icon: image; }"#),
            [1]
        );
        assert!(icon_button_lines("Button { Tooltip { IconButton { icon: image; } } }").is_empty());
        assert!(
            icon_button_lines("// Button { icon: image; }\n/* Button { icon: image; } */")
                .is_empty()
        );
    }

    #[test]
    fn icon_guard_preserves_text_buttons_without_counting_nested_tooltip_text() {
        assert!(icon_button_lines("Button { text: title; icon: thumbnail; }").is_empty());
        assert!(icon_button_lines("Button { icon: thumbnail; text: title; }").is_empty());
        assert_eq!(
            icon_button_lines("Button { icon: image; Tooltip { Text { text: title; } } }"),
            [1]
        );
    }

    #[test]
    fn slint_scan_skips_imports_images_interpolation_and_symbols() {
        assert_eq!(slint_copy(r#"    Text { text: "Units"; }"#), ["Units"]);
        assert_eq!(
            slint_copy(r#"  a: "Fill pattern: " + name;"#),
            ["Fill pattern: "]
        );
        assert!(slint_copy(r#"import { Palette } from "std-widgets.slint";"#).is_empty());
        assert!(slint_copy(r#"  icon: @image-url("../icons/x.svg"); t: "R";"#).is_empty());
        assert!(slint_copy(r#"  text: @markdown("\{name}"); sep: " · ";"#).is_empty());
        assert!(slint_copy(r#"  // "Old copy""#).is_empty());
    }

    #[test]
    fn slint_literal_offsets_preserve_unlocated_literals() {
        assert_eq!(
            slint_literal_offsets(
                r#"id: "open""#,
                ["open", "Open file", "save"].map(String::from).to_vec(),
            ),
            vec![
                (Some(4), "open".into()),
                (None, "Open file".into()),
                (None, "save".into()),
            ]
        );
    }

    #[test]
    fn slint_copy_reports_unlocated_internal_keys() {
        let code = r#"id: "screen-picker""#;
        assert!(slint_copy(code).is_empty());
        assert_eq!(
            slint_copy_at_offsets(code, vec![(None, "screen-picker".into())]),
            ["screen-picker"]
        );
    }

    #[test]
    fn slint_model_id_is_an_internal_key() {
        assert!(slint_copy(r#"id: "paintbrush""#).is_empty());
    }

    #[test]
    fn slint_selected_tool_comparison_is_an_internal_key() {
        assert!(slint_copy(r#"root.selected-tool == "color-picker""#).is_empty());
    }

    #[test]
    fn slint_lowercase_text_is_still_copy() {
        assert_eq!(slint_copy(r#"text: "brush""#), ["brush"]);
    }

    #[test]
    fn slint_model_id_with_prose_is_still_copy() {
        assert_eq!(slint_copy(r#"id: "Paint brush""#), ["Paint brush"]);
    }

    #[test]
    fn slint_key_exemption_accepts_only_the_named_positions_and_spelling() {
        for line in [
            r#"{ action: "screen-picker", id: "brush2-tip3" }"#,
            r#"clicked => { root.choose-tool("shapes"); }"#,
            r#"root.selected-tool != "eraser""#,
            r#"selected-tool == "pan""#,
            r#"{ id : "paintbrush", action : "" }"#,
        ] {
            assert!(slint_copy(line).is_empty(), "{line}");
        }
        for (line, copy) in [
            (r#"label: "brush""#, "brush"),
            (r#"tool.action == "screen-picker""#, "screen-picker"),
            (r#"other-id: "paintbrush""#, "paintbrush"),
            (r#"root.id: "paintbrush""#, "paintbrush"),
            (r#"text: condition ? id : "paintbrush""#, "paintbrush"),
            (
                r#"text: condition ? action : "screen-picker""#,
                "screen-picker",
            ),
            (r#"root.other-choose-tool("shapes")"#, "shapes"),
            (r#"root.other-selected-tool == "pan""#, "pan"),
            (r#"text: ""; // id: "brush""#, "brush"),
            (r#"id: "Paintbrush""#, "Paintbrush"),
            (r#"id: "2brush""#, "2brush"),
            (r#"id: "-brush""#, "-brush"),
            (r#"id: "brush-""#, "brush-"),
            (r#"id: "brush--tip""#, "brush--tip"),
            (r#"id: "brush_tip""#, "brush_tip"),
            (r#"id: "brüsh""#, "brüsh"),
            (r#"id: "brush\n""#, r"brush\n"),
        ] {
            assert_eq!(slint_copy(line), [copy], "{line}");
        }
    }

    #[test]
    fn slint_key_exemption_is_specific_to_each_literal_occurrence() {
        for line in [
            r#"{ id: "brush", text: "brush" }"#,
            r#"{ text: "brush", id: "brush" }"#,
            r#"root.choose-tool("brush"); text: "brush";"#,
            r#"root.selected-tool == "brush" ? "brush" : """#,
        ] {
            assert_eq!(slint_copy(line), ["brush"], "{line}");
        }
        assert_eq!(
            slint_copy(r#"{ text: "https://copy", id: "paintbrush" }"#),
            ["https://copy"]
        );
    }

    #[test]
    fn prose_detection_matches_copy_but_not_identifiers() {
        for text in [
            "Choose a file.",
            "Untitled image",
            "Palette line {line} is bad",
        ] {
            assert!(reads_like_prose(text), "{text}");
        }
        for text in [
            "PNG",
            "hoshi_core",
            "Hoshi Paint",
            "image/png",
            "error_file_io",
            "# Hoshi",
        ] {
            assert!(!reads_like_prose(text), "{text}");
        }
    }

    #[test]
    fn literal_extraction_handles_escapes_and_several_literals() {
        assert_eq!(
            literals(r#"f("a \"b\" c", "d")"#),
            [r#"a \"b\" c"#.to_string(), "d".to_string()]
        );
        assert!(exempt("    // \"Not code\""));
        assert!(exempt(r#"    #[error("cannot read {path}")]"#));
    }
}
