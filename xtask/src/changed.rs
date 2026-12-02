//! Selective testing: which suites and packages a set of changed paths needs.

use std::collections::BTreeSet;

/// A workspace package, its directory, and the workspace packages it uses.
pub struct Package {
    pub name: &'static str,
    pub dir: &'static str,
    pub depends_on: &'static [&'static str],
}

/// Workspace members with tests. `xtask` itself is the harness: a change to it
/// runs everything. A test checks `depends_on` against each Cargo.toml.
pub const PACKAGES: &[Package] = &[
    Package {
        name: "hoshi-core",
        dir: "crates/hoshi-core",
        depends_on: &[],
    },
    Package {
        name: "hoshi-controller",
        dir: "crates/hoshi-controller",
        depends_on: &["hoshi-core"],
    },
    Package {
        name: "hoshi-desktop",
        dir: "apps/desktop",
        depends_on: &["hoshi-controller", "hoshi-core"],
    },
];

const SPIKE: &str = "hoshi-desktop";

/// Paths that never affect a build or test result.
fn is_inert(path: &str) -> bool {
    path.ends_with(".md")
        || path == "LICENSE"
        || path == ".gitignore"
        || path.starts_with("docs/")
        || path.starts_with("licenses/")
        || path.starts_with(".github/ISSUE_TEMPLATE/")
        || is_agent_workflow(path)
}

/// The review/fix agent workflows (`agent-claude.yml`, `agent-codex.yml`, …)
/// never affect a build or test result; `ci.yml` itself still runs everything.
fn is_agent_workflow(path: &str) -> bool {
    path.strip_prefix(".github/workflows/agent-")
        .is_some_and(|rest| !rest.contains('/') && rest.ends_with(".yml"))
}

/// What a change needs to run.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Run every suite: workspace manifests, toolchain, CI or the harness changed,
    /// or a path is not recognised.
    pub everything: bool,
    /// Packages whose tests must run (changed ones plus their dependents).
    pub packages: BTreeSet<&'static str>,
    pub smoke: bool,
    pub scripts: bool,
}

impl Selection {
    /// Every suite, for pushes to `main` and manual runs.
    pub fn all() -> Self {
        Self {
            everything: true,
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.everything && self.packages.is_empty() && !self.smoke && !self.scripts
    }

    /// Rust builds and tests (lint, unit) are needed. Smoke implies this:
    /// it always selects the spike package.
    pub fn rust(&self) -> bool {
        self.everything || !self.packages.is_empty()
    }

    /// A crate with a coverage floor is affected.
    pub fn coverage(&self) -> bool {
        self.everything
            || crate::coverage::FLOORS
                .iter()
                .any(|floor| self.packages.contains(floor.package))
    }

    /// The plan as GitHub step outputs, one `key=value` per line. `packages`
    /// is empty when the whole workspace runs (`cargo xtask test unit`).
    pub fn ci_outputs(&self) -> String {
        let packages = if self.everything {
            String::new()
        } else {
            self.packages.iter().copied().collect::<Vec<_>>().join(" ")
        };
        format!(
            "rust={}\npackages={packages}\nsmoke={}\nscripts={}\ncoverage={}\n",
            self.rust(),
            self.everything || self.smoke,
            self.everything || self.scripts,
            self.coverage(),
        )
    }
}

pub fn select<'a>(paths: impl IntoIterator<Item = &'a str>) -> Selection {
    let mut selection = Selection::default();
    for path in paths {
        if is_inert(path) {
            continue;
        }
        if let Some(package) = PACKAGES
            .iter()
            .find(|package| path.starts_with(&format!("{}/", package.dir)))
        {
            add_with_dependents(&mut selection.packages, package.name);
        } else if path.starts_with("scripts/") {
            selection.scripts = true;
            // The native cursor smoke (a spike example) drives this script.
            if path == "scripts/check_x11_cursor.py" {
                add_with_dependents(&mut selection.packages, SPIKE);
            }
        } else {
            selection.everything = true;
        }
    }
    if selection.packages.contains(SPIKE) {
        selection.smoke = true;
    }
    selection
}

fn add_with_dependents(selected: &mut BTreeSet<&'static str>, name: &'static str) {
    if !selected.insert(name) {
        return;
    }
    for package in PACKAGES {
        if package.depends_on.contains(&name) {
            add_with_dependents(selected, package.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn packages(selection: &Selection) -> Vec<&str> {
        selection.packages.iter().copied().collect()
    }

    #[test]
    fn core_change_runs_core_and_every_dependent_plus_smoke() {
        let selection = select(["crates/hoshi-core/src/painting.rs"]);
        assert_eq!(
            packages(&selection),
            ["hoshi-controller", "hoshi-core", "hoshi-desktop"]
        );
        assert!(selection.smoke && !selection.everything && !selection.scripts);
    }

    #[test]
    fn controller_change_skips_core() {
        let selection = select(["crates/hoshi-controller/tests/eyedropper.rs"]);
        assert_eq!(packages(&selection), ["hoshi-controller", "hoshi-desktop"]);
    }

    #[test]
    fn spike_change_runs_spike_and_smoke_only() {
        let selection = select(["apps/desktop/ui/app-chrome.slint"]);
        assert_eq!(packages(&selection), ["hoshi-desktop"]);
        assert!(selection.smoke);
    }

    #[test]
    fn docs_only_change_selects_nothing() {
        let selection = select(["docs/TESTING.md", "README.md", "CLAUDE.md"]);
        assert!(selection.is_empty(), "{selection:?}");
    }

    #[test]
    fn nested_markdown_alone_skips_tests() {
        for path in [
            "apps/desktop/README.md",
            "crates/hoshi-core/tests/fixtures/blend/paintnet/README.md",
            "apps/desktop/icons/README.md",
        ] {
            assert!(select([path]).is_empty(), "{path}");
        }
    }

    #[test]
    fn markdown_does_not_hide_a_source_change() {
        let selection = select(["apps/desktop/README.md", "apps/desktop/src/lib.rs"]);
        assert_eq!(packages(&selection), ["hoshi-desktop"]);
        assert!(selection.smoke);
    }

    // Scan tokens so calls in comments or string literals don't count.
    fn rust_token<'a>(source: &mut &'a str) -> Option<(bool, &'a str)> {
        loop {
            *source = source.trim_start();
            if let Some(comment) = source.strip_prefix("//") {
                *source = comment.split_once('\n').map_or("", |(_, rest)| rest);
            } else if let Some(comment) = source.strip_prefix("/*") {
                *source = comment.split_once("*/").map_or("", |(_, rest)| rest);
            } else {
                break;
            }
        }
        let text = *source;
        if let Some(raw) = text.strip_prefix('r') {
            let body = raw.trim_start_matches('#');
            if let Some(body) = body.strip_prefix('"') {
                let delimiter = &raw[..raw.len() - body.len() - 1];
                let (value, rest) = body.split_once(&format!("\"{delimiter}"))?;
                *source = rest;
                return Some((true, value));
            }
        }
        if let Some(body) = text.strip_prefix('"') {
            let mut escaped = false;
            let end = body.char_indices().find_map(|(index, ch)| {
                if std::mem::take(&mut escaped) {
                    return None;
                }
                escaped = ch == '\\';
                (ch == '"').then_some(index)
            })?;
            *source = &body[end + 1..];
            return Some((true, &body[..end]));
        }
        let first = text.chars().next()?;
        if first == '\'' {
            // Character literals can contain punctuation used by the scanner.
            // An apostrophe without a nearby closing apostrophe is a lifetime.
            let mut chars = text[1..].char_indices();
            if let Some((_, character)) = chars.next() {
                if character == '\\' {
                    chars.next();
                }
                if let Some((index, '\'')) = chars.next() {
                    *source = &text[index + 2..];
                    return Some((false, &text[..index + 2]));
                }
            }
        }
        let word = text.trim_start_matches(|ch: char| ch.is_alphanumeric() || ch == '_');
        let end = if word.len() == text.len() {
            first.len_utf8()
        } else {
            text.len() - word.len()
        };
        *source = &text[end..];
        Some((false, &text[..end]))
    }

    // An active read can contain a path expression such as root.join("README.md").
    fn reads_markdown(mut source: &str) -> bool {
        let mut recent = [""; 4];
        let mut calls = Vec::new();
        while let Some((literal, token)) = rust_token(&mut source) {
            if literal {
                if token.ends_with(".md") && calls.contains(&true) {
                    return true;
                }
            } else if matches!(token, "(" | "[" | "{") {
                let read = (token == "("
                    && (recent[3] == "read_to_string" || recent == ["fs", ":", ":", "read"]))
                    || matches!(&recent[2..], ["include_str" | "include_bytes", "!"]);
                calls.push(read);
            } else if matches!(token, ")" | "]" | "}") {
                calls.pop();
            }
            recent.rotate_left(1);
            recent[3] = if literal { "" } else { token };
        }
        false
    }

    #[test]
    fn markdown_read_detection_covers_the_supported_calls() {
        for source in [
            r#"include_str! ("README.md")"#,
            r##"include_bytes!(r#"README.md"#)"##,
            "std::fs::read_to_string\n(\nroot.join(\"README.md\"))",
            r#"std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))"#,
        ] {
            assert!(reads_markdown(source), "{source}");
        }
        assert!(!reads_markdown(
            r#"matches!(fs::read("data.bin"), _) && path == "README.md""#
        ));
        assert!(!reads_markdown(r#"// fs::read("README.md")"#));
    }

    fn rust_paths(dir: &Path, paths: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                rust_paths(&path, paths);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                paths.push(path);
            }
        }
    }

    #[test]
    fn rust_code_does_not_read_markdown() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut paths = Vec::new();
        for dir in PACKAGES.iter().map(|package| package.dir).chain(["xtask"]) {
            rust_paths(&root.join(dir), &mut paths);
        }
        for path in paths {
            let source = std::fs::read_to_string(&path).unwrap();
            assert!(
                !reads_markdown(&source),
                "{} reads Markdown; remove the .md rule or exempt that file in is_inert",
                path.display()
            );
        }
    }

    #[test]
    fn agent_workflow_only_change_selects_nothing() {
        let selection = select([
            ".github/workflows/agent-claude.yml",
            ".github/workflows/agent-codex.yml",
            ".github/workflows/agent-merge.yml",
            ".github/workflows/agent-round.yml",
            "GEMINI.md",
        ]);
        assert!(selection.is_empty(), "{selection:?}");
    }

    #[test]
    fn only_top_level_agent_yml_files_are_inert() {
        for path in [
            ".github/workflows/agent-x/nested.yml",
            ".github/workflows/agent-notes.txt",
            ".github/workflows/agents.yml",
            ".github/workflows/project-sync.yml",
        ] {
            assert!(select([path]).everything, "{path}");
        }
    }

    #[test]
    fn scripts_change_runs_scripts_and_cursor_script_adds_smoke() {
        let selection = select(["scripts/sync_project.py"]);
        assert!(selection.scripts && !selection.smoke && selection.packages.is_empty());
        let cursor = select(["scripts/check_x11_cursor.py"]);
        assert!(cursor.scripts && cursor.smoke && cursor.rust());
        assert_eq!(packages(&cursor), ["hoshi-desktop"]);
    }

    #[test]
    fn manifests_ci_harness_and_unknown_paths_run_everything() {
        for path in [
            "Cargo.lock",
            "Cargo.toml",
            "rust-toolchain.toml",
            ".cargo/config.toml",
            ".config/nextest.toml",
            ".github/workflows/ci.yml",
            "xtask/src/main.rs",
            "something/new.rs",
        ] {
            assert!(select([path]).everything, "{path}");
        }
    }

    #[test]
    fn a_crate_directory_prefix_is_not_a_match() {
        assert!(select(["crates/hoshi-core-extra/src/lib.rs"]).everything);
    }

    #[test]
    fn ci_outputs_for_docs_only_skip_everything() {
        assert_eq!(
            select(["docs/TESTING.md"]).ci_outputs(),
            "rust=false\npackages=\nsmoke=false\nscripts=false\ncoverage=false\n"
        );
    }

    #[test]
    fn ci_outputs_for_a_desktop_change_run_coverage() {
        assert_eq!(
            select(["apps/desktop/src/lib.rs"]).ci_outputs(),
            "rust=true\npackages=hoshi-desktop\nsmoke=true\nscripts=false\ncoverage=true\n"
        );
    }

    #[test]
    fn ci_outputs_for_a_controller_change_list_its_dependents() {
        assert_eq!(
            select(["crates/hoshi-controller/src/lib.rs"]).ci_outputs(),
            "rust=true\npackages=hoshi-controller hoshi-desktop\nsmoke=true\nscripts=false\ncoverage=true\n"
        );
    }

    #[test]
    fn ci_outputs_for_everything_run_the_whole_workspace() {
        let expected = "rust=true\npackages=\nsmoke=true\nscripts=true\ncoverage=true\n";
        assert_eq!(Selection::all().ci_outputs(), expected);
        assert_eq!(select(["Cargo.lock"]).ci_outputs(), expected);
    }

    /// `depends_on` must match the path dependencies in each Cargo.toml, so the
    /// selector cannot silently skip a dependent.
    #[test]
    fn dependency_table_matches_manifests() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for package in PACKAGES {
            let manifest = std::fs::read_to_string(root.join(package.dir).join("Cargo.toml"))
                .unwrap_or_else(|error| panic!("{}: {error}", package.dir));
            let mut found: Vec<&str> = PACKAGES
                .iter()
                .filter(|other| {
                    manifest.lines().any(|line| {
                        line.starts_with(&format!("{} ", other.name)) && line.contains("path =")
                    })
                })
                .map(|other| other.name)
                .collect();
            found.sort_unstable();
            let mut declared = package.depends_on.to_vec();
            declared.sort_unstable();
            assert_eq!(found, declared, "{} depends_on", package.name);
        }
    }

    /// Each package builds its integration tests as one binary
    /// (`tests/main.rs`, `autotests = false`), so a `tests/*.rs` file that is
    /// neither a module of it nor its own `[[test]]` would never run.
    #[test]
    fn every_integration_test_file_is_built() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for package in PACKAGES {
            let dir = root.join(package.dir);
            let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
            assert!(
                manifest.contains("autotests = false"),
                "{}: integration tests must be one binary",
                package.dir
            );
            let main = std::fs::read_to_string(dir.join("tests/main.rs")).unwrap();
            for entry in std::fs::read_dir(dir.join("tests")).unwrap() {
                let file = entry.unwrap().file_name().into_string().unwrap();
                let Some(module) = file.strip_suffix(".rs") else {
                    continue;
                };
                let built = module == "main"
                    || main.lines().any(|line| line == format!("mod {module};"))
                    || manifest.contains(&format!("path = \"tests/{file}\""));
                assert!(
                    built,
                    "{}/tests/{file} is not in tests/main.rs",
                    package.dir
                );
            }
        }
    }

    #[test]
    fn every_workspace_member_is_known() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let members = manifest
            .lines()
            .find(|line| line.starts_with("members"))
            .unwrap();
        for member in members.split('"').skip(1).step_by(2) {
            assert!(
                member == "xtask" || PACKAGES.iter().any(|package| package.dir == member),
                "workspace member {member} missing from PACKAGES"
            );
        }
    }
}
