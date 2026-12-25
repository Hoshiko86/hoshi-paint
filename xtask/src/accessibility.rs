//! Static checks for ADR 0017 seam 1. The English lint checks the copy itself.
#[cfg(test)]
mod tests {
    use crate::english::{slint_sources, with_nested_layout};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    // Keep punctuation for bindings, element ids and callback signatures.
    // Quoted braces and nested comments must not change the scope stack.
    fn tokens(source: &str) -> Vec<&str> {
        let mut chars = source.char_indices().peekable();
        let mut result = Vec::new();
        while let Some((start, ch)) = chars.next() {
            match ch {
                c if c.is_whitespace() => continue,
                '/' if chars.next_if(|(_, c)| *c == '/').is_some() => {
                    while chars.next_if(|(_, c)| *c != '\n').is_some() {}
                    continue;
                }
                '/' if chars.next_if(|(_, c)| *c == '*').is_some() => {
                    let mut depth = 1;
                    while let Some((_, c)) = chars.next() {
                        match c {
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
                    continue;
                }
                '"' => {
                    let mut escaped = false;
                    for (_, c) in chars.by_ref() {
                        if c == '"' && !escaped {
                            break;
                        }
                        escaped = !escaped && c == '\\';
                    }
                }
                c if c.is_alphanumeric() || c == '_' => {
                    while chars
                        .next_if(|(_, c)| c.is_alphanumeric() || matches!(c, '-' | '_'))
                        .is_some()
                    {}
                }
                _ => {}
            }
            let end = chars.peek().map_or(source.len(), |&(i, _)| i);
            result.push(&source[start..end]);
        }
        result
    }

    #[derive(Default)]
    struct Block<'a> {
        kind: &'a str,
        location: String,
        root: usize,
        body: Vec<&'a str>,
    }

    // Retain only direct tokens in each block. Inspect the completed blocks
    // afterwards so root bindings may appear before or after their children.
    fn blocks(source: &str) -> Vec<Block<'_>> {
        let mut blocks = vec![Block::default()];
        let mut stack = vec![0];
        let mut child_counts = BTreeMap::new();
        for token in tokens(source) {
            let current = *stack.last().unwrap();
            match token {
                "{" => {
                    let index = blocks.len();
                    let parent = &blocks[current];
                    let kind = parent.body.last().copied().unwrap_or_default();
                    let (root, id) = match parent.body.as_slice() {
                        [.., "component", name, "inherits", _] | [.., "component", name] => {
                            (index, Some(*name))
                        }
                        [.., id, ":", "=", _] => (parent.root, Some(*id)),
                        _ => (parent.root, None),
                    };
                    // Count all same-type siblings, including named and accessible ones.
                    // Inserting one earlier intentionally shifts later unnamed indices.
                    let ordinal = child_counts.entry((current, kind)).or_insert(0usize);
                    *ordinal += 1;
                    let location = match id {
                        Some(name) => name.to_owned(),
                        None if parent.location.is_empty() => format!("{kind}[{ordinal}]"),
                        None => format!("{}/{kind}[{ordinal}]", parent.location),
                    };
                    blocks.push(Block {
                        kind,
                        location,
                        root,
                        body: Vec::new(),
                    });
                    blocks[current].body.push("{");
                    stack.push(index);
                }
                "}" => {
                    stack.pop();
                    blocks[*stack.last().unwrap()].body.push("}");
                }
                _ => blocks[current].body.push(token),
            }
        }
        blocks
    }

    impl Block<'_> {
        fn binding(&self, name: &str) -> Option<&str> {
            self.body.iter().enumerate().find_map(|(i, &token)| {
                if token != name || (i > 0 && !matches!(self.body[i - 1], ";" | "}")) {
                    return None;
                }
                match &self.body[i + 1..] {
                    [":", "AccessibleRole", ".", role, ..] => Some(*role),
                    [":", value, ..] | ["<", "=", ">", value, ..] => Some(*value),
                    _ => None,
                }
            })
        }

        fn has(&self, name: &str) -> bool {
            self.binding(name).is_some_and(|value| value != "\"\"")
        }

        fn key_handler(&self) -> bool {
            self.body
                .windows(6)
                .any(|w| matches!(w, ["key-pressed", "(", _, ")", "=", ">"]))
                || self.body.windows(3).any(|w| w == ["key-pressed", "=", ">"])
        }

        fn role(&self) -> Option<&str> {
            self.binding("accessible-role")
                .filter(|role| *role != "none")
        }

        fn missing(&self, root: &Self) -> Vec<&'static str> {
            let standard = match self.kind {
                "Button" | "LineEdit" | "SpinBox" | "Slider" | "ComboBox" | "CheckBox"
                | "Switch" => true,
                "TouchArea" | "FocusScope" => false,
                _ => return Vec::new(),
            };
            // A label on a different node from the role does not name it.
            let own_role =
                self.role().is_some() || (standard && self.binding("accessible-role").is_none());
            let own_label = self.has("accessible-label")
                || (matches!(self.kind, "Button" | "CheckBox" | "Switch") && self.has("text"));
            let root_role = root.role().is_some();
            let root_label = root.has("accessible-label");
            let mut missing = Vec::new();
            if !own_role && !root_role {
                missing.push("accessible-role");
            }
            let labelled = match (own_role, root_role) {
                (true, false) => own_label,
                (false, true) => root_label,
                _ => own_label || root_label,
            };
            if !labelled {
                missing.push("accessible-label");
            }
            if !standard
                && matches!(
                    self.role().or_else(|| root.role()),
                    Some(
                        "slider"
                            | "spinbox"
                            | "spin-box"
                            | "number-box"
                            | "toggle"
                            | "switch"
                            | "checkbox"
                            | "check-box"
                            | "combobox"
                            | "combo-box"
                    )
                )
                && !self.has("accessible-value")
                && !root.has("accessible-value")
            {
                missing.push("accessible-value");
            }
            if self.kind == "FocusScope" && !self.key_handler() {
                missing.push("key-pressed");
            }
            missing
        }
    }

    fn gaps(file: &str, source: &str) -> Vec<String> {
        let blocks = blocks(source);
        let mut result = Vec::new();
        for block in &blocks {
            let missing = block.missing(&blocks[block.root]);
            if !missing.is_empty() {
                result.push(format!(
                    "{file}:{} # missing {}",
                    block.location,
                    missing.join(", ")
                ));
            }
        }
        result
    }

    fn check_baseline(actual: &[String], baseline: &str) {
        let expected: BTreeSet<_> = baseline.lines().collect();
        assert!(
            expected.iter().copied().eq(baseline.lines()),
            "baseline must be sorted and unique"
        );
        let found: BTreeSet<_> = actual.iter().map(String::as_str).collect();
        assert_eq!(
            found.len(),
            actual.len(),
            "duplicate accessibility gap locations"
        );
        let new = found.difference(&expected).copied().collect::<Vec<_>>();
        let stale = expected.difference(&found).copied().collect::<Vec<_>>();
        assert!(
            new.is_empty() && stale.is_empty(),
            "new or changed gaps:\n{}\nremove fixed or outdated entries:\n{}",
            new.join("\n"),
            stale.join("\n")
        );
    }

    fn layout_gaps(ui: &Path) -> Vec<String> {
        slint_sources(ui)
            .flat_map(|(name, source)| gaps(&name, &source))
            .collect()
    }

    #[test]
    fn nested_layout_reports_relative_gap_name() {
        with_nested_layout("accessibility", "Button {}", |ui| {
            assert_eq!(
                layout_gaps(ui),
                ["sub/bad.slint:Button[1] # missing accessible-label"]
            );
        });
    }

    #[test]
    fn interactive_slint_elements_are_labelled() {
        let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/desktop/ui");
        let actual = layout_gaps(&ui);
        check_baseline(&actual, include_str!("../a11y-baseline.txt"));
    }

    #[test]
    fn unnamed_gap_indices_only_shift_for_same_type_siblings() {
        let scan = |before: &str| {
            let source = format!(
                "component Panel inherits Rectangle {{
                    dialog := Rectangle {{ {before} TouchArea {{}} }}
                }}"
            );
            gaps("ui", &source)
        };
        let original = scan("");
        assert_eq!(
            original,
            ["ui:dialog/TouchArea[1] # missing accessible-role, accessible-label"]
        );
        assert_eq!(scan("\n\n\n"), original);
        assert_eq!(scan("Text {}"), original);
        assert_eq!(
            scan("TouchArea { accessible-role: button; accessible-label: root.name; }"),
            ["ui:dialog/TouchArea[2] # missing accessible-role, accessible-label"]
        );
    }

    #[test]
    fn unnamed_parents_distinguish_gaps_inside_a_component() {
        let source = "component Panel inherits Rectangle {
            Rectangle { Button {} }
            Rectangle { Button {} }
        }";
        assert_eq!(
            gaps("ui", source),
            [
                "ui:Panel/Rectangle[1]/Button[1] # missing accessible-label",
                "ui:Panel/Rectangle[2]/Button[1] # missing accessible-label",
            ]
        );
    }

    #[test]
    fn touch_area_needs_its_own_or_component_semantics() {
        let source = r#"
            component A inherits Rectangle {
                TouchArea { accessible-role: button; accessible-label: root.name; }
                empty := TouchArea {
                    // accessible-role: button;
                    /* } /* nested */ accessible-label: root.name; */
                    Text { text: "} accessible-role: button; {"; accessible-label: root.name; }
                }
            }
            component B inherits Rectangle {
                touch := TouchArea {}
                accessible-role: button;
                accessible-label: Translations.restore;
            }
        "#;
        assert_eq!(
            gaps("ui", source),
            ["ui:empty # missing accessible-role, accessible-label"]
        );
    }

    #[test]
    fn role_and_label_belong_on_the_same_node() {
        let source = "component Wrapper inherits Rectangle {
            accessible-label: root.name;
            touch := TouchArea { accessible-role: button; }
        }";
        assert_eq!(gaps("ui", source), ["ui:touch # missing accessible-label"]);
    }

    #[test]
    fn custom_value_controls_need_a_value_binding() {
        for role in [
            "slider",
            "spinbox",
            "switch",
            "checkbox",
            "combobox",
            "toggle",
            "number-box",
        ] {
            let source = format!(
                "component Control inherits Rectangle {{
                accessible-role: AccessibleRole.{role}; accessible-label: root.label;
                drag := TouchArea {{ accessible-value-step: 1; }}
            }}"
            );
            assert_eq!(gaps("ui", &source), ["ui:drag # missing accessible-value"]);
            let fixed = source.replace(
                "accessible-value-step: 1",
                "accessible-value <=> root.value",
            );
            assert!(gaps("ui", &fixed).is_empty());
        }
    }

    #[test]
    fn focus_scope_requires_its_own_handler() {
        let source = "component Control inherits FocusScope {
            accessible-role: button; accessible-label: root.label;
            FocusScope { key-pressed(event) => { accept } }
        }";
        assert_eq!(gaps("ui", source), ["ui:Control # missing key-pressed"]);
    }

    #[test]
    fn standard_widgets_supply_role_value_and_keyboard_handling() {
        let source = "Slider { accessible-label: Translations.opacity; }
            CheckBox { text: Translations.visible; }
            Switch { text: root.label; }
            Button { text: Translations.save; }
            LineEdit { text: root.input; }";
        assert_eq!(
            gaps("ui", source),
            ["ui:LineEdit[1] # missing accessible-label"]
        );
    }

    #[test]
    #[should_panic(expected = "remove fixed or outdated entries")]
    fn fixed_baseline_entries_must_be_removed() {
        let actual = gaps(
            "ui",
            "touch := TouchArea { accessible-role: button; accessible-label: root.label; }",
        );
        check_baseline(
            &actual,
            "ui:touch # missing accessible-role, accessible-label",
        );
    }

    #[test]
    #[should_panic(expected = "new or changed gaps")]
    fn an_existing_gap_cannot_hide_a_new_reason() {
        let actual = gaps("ui", "touch := TouchArea {}");
        check_baseline(&actual, "ui:touch # missing accessible-label");
    }
}
