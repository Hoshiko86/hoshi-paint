//! Check embedded catalogs and translator notes against the English source.

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::process::Command;

    const I18N: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/desktop/i18n");
    type Catalog = BTreeMap<String, String>;

    // Keep xtask dependency-free. Use the scripts suite's Python interpreter
    // for JSON decoding, with NUL separators to preserve multiline messages.
    fn catalog(name: &str) -> Catalog {
        let output = Command::new(if cfg!(windows) { "python" } else { "python3" })
            .current_dir(I18N)
            .args([
                "-c",
                r#"
import json, sys
def entries(pairs):
    result = {}
    for key, value in pairs:
        if key in result or not isinstance(value, str) or '\0' in key + value:
            raise ValueError(f'Invalid or duplicate catalog entry: {key}')
        result[key] = value
    return result

with open(sys.argv[1], encoding='utf-8') as source:
    for key, value in json.load(source, object_pairs_hook=entries).items():
        sys.stdout.buffer.write(f'{key}\0{value}\0'.encode())
"#,
                name,
            ])
            .output()
            .expect("run Python to parse catalog JSON");
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let data = String::from_utf8(output.stdout).unwrap();
        let mut fields = data.split_terminator('\0');
        let mut values = BTreeMap::new();
        while let Some(key) = fields.next() {
            values.insert(key.to_owned(), fields.next().unwrap().to_owned());
        }
        values
    }

    type Areas = BTreeMap<String, Catalog>;

    fn areas(tag: &str) -> Areas {
        fs::read_dir(format!("{I18N}/{tag}"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".json"))
            .map(|name| {
                let values = catalog(&format!("{tag}/{name}"));
                (name, values)
            })
            .collect()
    }

    #[test]
    fn notes_match_english_keys() {
        let english = areas("en-US");
        let notes = areas("context");
        assert!(
            english.keys().eq(notes.keys()),
            "context areas differ from en-US"
        );
        for (area, values) in english {
            assert_eq!(
                values.keys().collect::<Vec<_>>(),
                notes[&area].keys().collect::<Vec<_>>(),
                "context/{area}"
            );
        }
    }

    #[test]
    fn notes_are_nonempty_and_explain_placeholders() {
        for (area, english) in areas("en-US") {
            let notes = catalog(&format!("context/{area}"));
            for (key, note) in &notes {
                assert!(!note.trim().is_empty(), "empty note for {key}");
            }
            for (key, message) in english {
                for part in message.split('{').skip(1) {
                    let (name, _) = part.split_once('}').unwrap();
                    let token = format!("{{{name}}}");
                    assert!(notes[&key].contains(&token), "{key} must mention {token}");
                }
            }
        }
    }

    fn registry_errors(files: &BTreeSet<String>, source: &str) -> Vec<String> {
        let included: BTreeSet<_> = source
            .lines()
            .filter_map(|line| {
                let code = line.split("//").next()?;
                let (_, path) = code.split_once("include_str!(\"../../i18n/")?;
                Some(path.split_once('"')?.0)
            })
            .collect();
        let names: BTreeSet<_> = files.iter().map(String::as_str).collect();
        names
            .difference(&included)
            .map(|name| format!("{name}: missing include in locales.rs"))
            .chain(
                included
                    .difference(&names)
                    .map(|name| format!("{name}: missing catalog file")),
            )
            .collect()
    }

    fn has_access_key(value: &str) -> bool {
        let mut chars = value.chars();
        let mut found = false;
        while let Some(ch) = chars.next() {
            if ch == '&' {
                match chars.next() {
                    Some('&') => continue,
                    Some(key) if !found && key.is_alphanumeric() => found = true,
                    _ => return false,
                }
            }
        }
        found
    }

    fn catalog_errors(name: &str, values: &Catalog, english: &Catalog) -> Vec<String> {
        let mut errors = Vec::new();
        for (key, value) in values {
            let mut report = |reason| errors.push(format!("{name}: {key}: {reason}"));
            if value.trim().is_empty() {
                report("empty value");
            }
            if let Some(source) = english.get(key) {
                if (value.starts_with(' ') && !source.starts_with(' '))
                    || (value.ends_with(' ') && !source.ends_with(' '))
                {
                    report("unexpected leading or trailing space");
                }
                // Count separators so a final empty line is significant.
                if value.matches('\n').count() != source.matches('\n').count() {
                    report("line count differs from en-US");
                }
            }
            if key.starts_with("menu_") && !has_access_key(value) {
                report("expected one access key");
            }
        }
        errors
    }

    fn base_keys(values: &Catalog) -> BTreeSet<&str> {
        values
            .keys()
            .map(|key| match key.rsplit_once('_') {
                Some((base, "zero" | "one" | "two" | "few" | "many" | "other")) => base,
                _ => key.as_str(),
            })
            .collect()
    }

    fn area_errors(tag: &str, files: &Areas, english: &Areas) -> Vec<String> {
        let mut errors = Vec::new();
        let mut seen = BTreeMap::new();
        for area in english.keys() {
            if !files.contains_key(area) {
                errors.push(format!("{tag}/{area}: missing area file"));
            }
        }
        for (area, values) in files {
            let path = format!("{tag}/{area}");
            let keys = base_keys(values);
            for &key in &keys {
                if let Some(previous) = seen.insert(key, area) {
                    errors.push(format!("{path}: {key} also in {previous}"));
                }
            }
            let Some(reference) = english.get(area) else {
                errors.push(format!("{path}: unexpected area file"));
                continue;
            };
            for key in keys.symmetric_difference(&base_keys(reference)) {
                errors.push(format!("{path}: base key {key} differs from en-US"));
            }
            errors.extend(catalog_errors(&path, values, reference));
        }
        errors
    }

    #[test]
    fn catalogs_match_registry_and_english() {
        let english = areas("en-US");
        assert!(!english.is_empty());
        let mut files = BTreeSet::new();
        let mut errors = Vec::new();
        for entry in fs::read_dir(I18N).unwrap() {
            let entry = entry.unwrap();
            let tag = entry.file_name().into_string().unwrap();
            if tag == "context" || !entry.file_type().unwrap().is_dir() {
                continue;
            }
            let catalogs = areas(&tag);
            files.extend(catalogs.keys().map(|area| format!("{tag}/{area}")));
            errors.extend(area_errors(&tag, &catalogs, &english));
        }
        let source = include_str!("../../apps/desktop/src/localization/locales.rs");
        errors.extend(registry_errors(&files, source));
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn rejects_orphans_and_missing_includes() {
        let files = BTreeSet::from(["en-US/a.json".into()]);
        let source = r#"("b", include_str!("../../i18n/en-US/b.json"))"#;
        let errors = registry_errors(&files, source);
        assert!(errors.iter().any(|e| e.contains("en-US/a.json")));
        assert!(errors.iter().any(|e| e.contains("en-US/b.json")));
    }

    fn fixture(keys: &[&str]) -> Catalog {
        keys.iter()
            .map(|key| (String::from(*key), "value".into()))
            .collect()
    }

    #[test]
    fn rejects_missing_area() {
        let english = Areas::from([("common.json".into(), fixture(&["label"]))]);
        assert_eq!(
            area_errors("es-ES", &Areas::new(), &english),
            ["es-ES/common.json: missing area file"]
        );
    }

    #[test]
    fn rejects_base_key_in_two_areas() {
        let files = Areas::from([
            ("a.json".into(), fixture(&["items_one"])),
            ("b.json".into(), fixture(&["items_other"])),
        ]);
        assert_eq!(
            area_errors("en-US", &files, &files),
            ["en-US/b.json: items also in a.json"]
        );
    }

    #[test]
    fn accepts_local_plural_categories_for_the_same_base() {
        let english = Areas::from([("common.json".into(), fixture(&["items_one", "items_other"]))]);
        let japanese = Areas::from([("common.json".into(), fixture(&["items_other"]))]);
        assert!(area_errors("ja", &japanese, &english).is_empty());
    }

    fn check_value(key: &str, value: &str, source: &str) -> Vec<String> {
        let entry = |text: &str| Catalog::from([(key.into(), text.into())]);
        catalog_errors("test.json", &entry(value), &entry(source))
    }

    #[test]
    fn rejects_empty_values_and_unexpected_spaces() {
        for value in ["", "  ", " x", "x "] {
            assert!(!check_value("label", value, "x").is_empty());
        }
        assert!(check_value("status_shape", " x", " y").is_empty());
    }

    #[test]
    fn rejects_changed_line_counts() {
        assert!(!check_value("label", "x", "x\ny").is_empty());
        assert!(!check_value("label", "x\n", "x").is_empty());
    }

    #[test]
    fn rejects_missing_duplicate_and_invalid_access_keys() {
        for value in ["x", "x&&y", "&x&y", "x&", "&!"] {
            assert!(!check_value("menu_x", value, "&x").is_empty());
        }
        for value in ["ファイル(&F)", "&&&1", "&É&&"] {
            assert!(check_value("menu_x", value, "&x").is_empty());
        }
    }
}
