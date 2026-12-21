//! Translator notes must stay in sync with the English source catalog.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::process::Command;

    // Keep xtask dependency-free. Use the scripts suite's Python interpreter
    // for JSON decoding, with NUL separators to preserve multiline messages.
    fn catalog(name: &str) -> BTreeMap<String, String> {
        let output = Command::new(if cfg!(windows) { "python" } else { "python3" })
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/desktop/i18n"))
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

    #[test]
    fn notes_match_english_keys() {
        let english = catalog("en-US.json");
        let notes = catalog("context.json");
        let missing: Vec<_> = english.keys().filter(|k| !notes.contains_key(*k)).collect();
        let extra: Vec<_> = notes.keys().filter(|k| !english.contains_key(*k)).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "context.json missing {missing:?}, extra {extra:?}"
        );
    }

    #[test]
    fn notes_are_nonempty_and_explain_placeholders() {
        let notes = catalog("context.json");
        for (key, note) in &notes {
            assert!(!note.trim().is_empty(), "empty note for {key}");
        }
        for (key, message) in catalog("en-US.json") {
            for part in message.split('{').skip(1) {
                let (name, _) = part.split_once('}').unwrap();
                let token = format!("{{{name}}}");
                assert!(notes[&key].contains(&token), "{key} must mention {token}");
            }
        }
    }
}
