//! Rust dependency and bundled asset inventories and release license policy.

use crate::run::Error;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const INVENTORY: &str = "licenses/RUST_CRATES.md";

/// License choices accepted by the project's GPL-3.0-only release policy.
const ALLOWED_LICENSES: &[&str] = &[
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "MPL-2.0",
    "BSL-1.0",
    "CC0-1.0",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "LGPL-2.1-or-later",
    "LGPL-3.0-or-later",
];
const ALLOWED_EXCEPTIONS: &[&str] = &["LLVM-exception"];

/// Reviewed (name, version, declared file, license) entries for file-only crates.
const LICENSE_FILE_CRATES: &[(&str, &str, &str, &str)] = &[];

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Package<'a> {
    name: &'a str,
    version: &'a str,
    source: &'a str,
}

fn invalid(message: String) -> Error {
    Error::Io {
        context: "rust crate license inventory".into(),
        source: io::Error::new(io::ErrorKind::InvalidData, message),
    }
}

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|source| Error::Io {
        context: format!("reading {}", path.display()),
        source,
    })
}

fn assignment(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim()))
}

fn quoted(value: &str) -> Option<&str> {
    let quote = value.chars().next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let (value, tail) = value.strip_prefix(quote)?.split_once(quote)?;
    let tail = tail.trim();
    (tail.is_empty() || tail.starts_with('#')).then_some(value)
}

fn packages(lock: &str) -> Result<Vec<Package<'_>>, Error> {
    let mut packages = Vec::new();
    for entry in lock.split("[[package]]").skip(1) {
        let mut name = None;
        let mut version = None;
        let mut source = None;
        for line in entry
            .lines()
            .map(str::trim)
            .take_while(|line| !line.starts_with('['))
        {
            let Some((key, value)) = assignment(line) else {
                continue;
            };
            let field = match key {
                "name" => &mut name,
                "version" => &mut version,
                "source" => &mut source,
                _ => continue,
            };
            *field = Some(
                quoted(value)
                    .ok_or_else(|| invalid(format!("invalid Cargo.lock {key}: {value}")))?,
            );
        }
        let (Some(name), Some(version)) = (name, version) else {
            return Err(invalid(
                "package missing name or version in Cargo.lock".into(),
            ));
        };
        if let Some(source) = source {
            packages.push(Package {
                name,
                version,
                source,
            });
        }
    }
    packages.sort_unstable();
    Ok(packages)
}

#[derive(Clone, Copy)]
enum Declaration<'a> {
    Spdx(&'a str),
    File(&'a str),
    Missing,
}

fn declaration(manifest: &str) -> Declaration<'_> {
    let mut file = None;
    let fields = manifest
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[package]")
        .skip(1)
        .take_while(|line| !line.starts_with('['));
    for (key, value) in fields.filter_map(assignment) {
        match key {
            "license" => return Declaration::Spdx(quoted(value).unwrap_or(value)),
            "license-file" => file = quoted(value),
            _ => {}
        }
    }
    file.map_or(Declaration::Missing, Declaration::File)
}

fn registry_dirs() -> Result<Vec<PathBuf>, Error> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".cargo")))
        .ok_or_else(|| invalid("cannot locate cargo home".into()))?;
    let root = home.join("registry/src");
    let entries = fs::read_dir(&root).map_err(|source| Error::Io {
        context: format!("listing {}", root.display()),
        source,
    })?;
    let mut dirs = entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()
        .map_err(|source| Error::Io {
            context: format!("listing {}", root.display()),
            source,
        })?;
    dirs.sort_unstable();
    Ok(dirs)
}

impl Package<'_> {
    fn error(&self, detail: &str) -> Error {
        invalid(format!("{} {}: {detail}", self.name, self.version))
    }

    fn license(&self, dirs: &[PathBuf]) -> Result<String, Error> {
        if !self.source.starts_with("registry+") {
            return Err(self.error(&format!("unsupported source `{}`", self.source)));
        }
        let safe_component = |value: &str| {
            !value.is_empty()
                && value.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'+')
                })
        };
        if !safe_component(self.name) || !safe_component(self.version) {
            return Err(self.error("invalid name or version in Cargo.lock"));
        }
        let relative = PathBuf::from(format!("{}-{}", self.name, self.version)).join("Cargo.toml");
        let mut license = None;
        for dir in dirs {
            let path = dir.join(&relative);
            let manifest = match read(&path) {
                Err(Error::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                    continue;
                }
                result => result?,
            };
            let expression = self.checked_license(declaration(&manifest))?;
            if license
                .as_deref()
                .is_some_and(|previous| previous != expression)
            {
                return Err(self.error(&format!(
                    "conflicting cached license declaration `{expression}`"
                )));
            }
            license = Some(expression.to_owned());
        }
        license.ok_or_else(|| self.error("registry manifest missing after cargo fetch --locked"))
    }

    fn checked_license<'a>(&self, declared: Declaration<'a>) -> Result<&'a str, Error> {
        let (expression, allowed) = match declared {
            Declaration::Spdx(expression) => (expression, manifest_allowed(expression)),
            Declaration::File(file) => {
                let Some((_, _, _, expression)) =
                    LICENSE_FILE_CRATES
                        .iter()
                        .find(|&&(name, version, path, _)| {
                            (name, version, path) == (self.name, self.version, file)
                        })
                else {
                    return Err(self.error(&format!("unreviewed license-file `{file}`")));
                };
                (*expression, spdx_allowed(expression))
            }
            Declaration::Missing => return Err(self.error("missing license and license-file")),
        };
        if allowed {
            Ok(expression)
        } else {
            Err(self.error(&format!("unapproved license expression `{expression}`")))
        }
    }
}

fn identifier(token: &str) -> bool {
    !token.is_empty()
        && !matches!(token, "OR" | "AND" | "WITH")
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'+' | b':'))
}

fn manifest_allowed(expression: &str) -> bool {
    if !expression.contains('/') {
        return spdx_allowed(expression);
    }
    // Cargo used slash separators before adopting SPDX operators.
    expression.split('/').all(|part| identifier(part.trim()))
        && spdx_allowed(&expression.replace('/', " OR "))
}

fn spdx_allowed(expression: &str) -> bool {
    let tokens = expression.split_ascii_whitespace().flat_map(|word| {
        word.split_inclusive(['(', ')']).flat_map(|part| {
            let body = part.trim_end_matches(['(', ')']);
            let punctuation = part.strip_prefix(body).filter(|token| !token.is_empty());
            Some(body)
                .filter(|token| !token.is_empty())
                .into_iter()
                .chain(punctuation)
        })
    });
    let mut parser = Parser {
        tokens: tokens.peekable(),
    };
    parser.or(0) == Some(true) && parser.tokens.next().is_none()
}

struct Parser<I: Iterator> {
    tokens: std::iter::Peekable<I>,
}

impl<'a, I: Iterator<Item = &'a str>> Parser<I> {
    fn eat(&mut self, token: &str) -> bool {
        self.tokens.next_if_eq(&token).is_some()
    }

    fn or(&mut self, depth: usize) -> Option<bool> {
        let mut allowed = self.and(depth)?;
        while self.eat("OR") {
            allowed |= self.and(depth)?;
        }
        Some(allowed)
    }

    fn and(&mut self, depth: usize) -> Option<bool> {
        let mut allowed = self.atom(depth)?;
        while self.eat("AND") {
            allowed &= self.atom(depth)?;
        }
        Some(allowed)
    }

    fn atom(&mut self, depth: usize) -> Option<bool> {
        if self.eat("(") {
            if depth >= 64 {
                return None;
            }
            let allowed = self.or(depth + 1)?;
            return self.eat(")").then_some(allowed);
        }
        let license = self.tokens.next().filter(|token| identifier(token))?;
        let allowed = ALLOWED_LICENSES.contains(&license);
        if self.eat("WITH") {
            let exception = self.tokens.next().filter(|token| identifier(token))?;
            return Some(allowed && ALLOWED_EXCEPTIONS.contains(&exception));
        }
        Some(allowed)
    }
}

fn render(mut rows: Vec<(Package<'_>, String)>) -> String {
    rows.sort_unstable();
    let mut text = String::from(
        "<!-- generated by cargo xtask licenses -->\n# Rust crate licenses\n\n| Crate | Version | License expression |\n| --- | --- | --- |\n",
    );
    for (package, license) in rows {
        let _ = writeln!(
            text,
            "| {} | {} | {} |",
            package.name, package.version, license
        );
    }
    text
}

fn check_inventory(existing: &str, generated: &str) -> Result<(), Error> {
    if existing.lines().eq(generated.lines()) {
        Ok(())
    } else {
        Err(invalid(format!(
            "{INVENTORY} is stale; run cargo xtask licenses"
        )))
    }
}

const ASSETS: &str = "licenses/ASSETS.md";
const ICONS: &str = "apps/desktop/icons";

fn collect_icons(root: &Path, dir: &str, files: &mut BTreeSet<String>) -> io::Result<()> {
    for entry in fs::read_dir(root.join(dir))? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-utf8 icon filename"))?;
        let path = format!("{dir}/{name}");
        if entry.file_type()?.is_dir() {
            collect_icons(root, &path, files)?;
        } else if dir != ICONS || name != "README.md" {
            files.insert(path);
        }
    }
    Ok(())
}

fn check_assets(markdown: &str, mut files: BTreeSet<String>) -> Result<(), Error> {
    let invalid_row = |message: String| Error::Io {
        context: ASSETS.into(),
        source: io::Error::new(io::ErrorKind::InvalidData, message),
    };
    for line in markdown
        .lines()
        .map(str::trim)
        .filter(|line| line.contains('|'))
    {
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let path = match cells.as_slice() {
            ["", "path", "source", "licence", ""] | ["", "---", "---", "---", ""] => continue,
            ["", path, source, license, ""] if !path.is_empty() && !source.is_empty() => {
                if !matches!(*license, "ISC" | "MIT" | "GPL-3.0-only") {
                    return Err(invalid_row(format!(
                        "{path}: unapproved license `{license}`"
                    )));
                }
                *path
            }
            _ => return Err(invalid_row(format!("invalid asset row: {line}"))),
        };
        if !files.remove(path) {
            return Err(invalid_row(format!(
                "missing file or duplicate row: {path}"
            )));
        }
    }
    if let Some(path) = files.first() {
        return Err(invalid_row(format!("unlisted asset: {path}")));
    }
    Ok(())
}

/// Regenerates or checks the registry inventory and always checks bundled assets.
pub(super) fn run(check: bool) -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let lock = read(&root.join("Cargo.lock"))?;
    let dirs = registry_dirs()?;
    let rows = packages(&lock)?
        .into_iter()
        .map(|package| {
            let license = package.license(&dirs)?;
            Ok((package, license))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let count = rows.len();
    let generated = render(rows);
    let path = root.join(INVENTORY);
    if check {
        let existing = match read(&path) {
            Err(Error::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                String::new()
            }
            result => result?,
        };
        check_inventory(&existing, &generated)?;
    } else {
        fs::write(&path, generated).map_err(|source| Error::Io {
            context: format!("writing {}", path.display()),
            source,
        })?;
    }
    let mut files = BTreeSet::new();
    collect_icons(&root, ICONS, &mut files).map_err(|source| Error::Io {
        context: format!("listing {ICONS}"),
        source,
    })?;
    let assets = files.len();
    check_assets(&read(&root.join(ASSETS))?, files)?;
    println!("xtask: {count} rust crate licenses and {assets} bundled assets verified");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_spdx() {
        for expression in [
            "MIT OR Apache-2.0",
            "Apache-2.0 WITH LLVM-exception",
            "(MIT OR Apache-2.0) AND Unicode-3.0",
            "MIT OR Proprietary AND Zlib",
        ] {
            assert!(spdx_allowed(expression), "{expression}");
        }
        for expression in [
            "GPL-2.0-only",
            "MIT AND Proprietary",
            "",
            "(MIT",
            "MIT OR (Zlib))",
            "MIT OR Zlib WITH",
            "MIT WITH Unknown",
        ] {
            assert!(!spdx_allowed(expression), "{expression}");
        }
    }

    #[test]
    fn accepts_legacy_mit_apache_list() {
        assert!(manifest_allowed("MIT/Apache-2.0"));
    }

    #[test]
    fn accepts_legacy_unlicense_list_through_mit() {
        assert!(manifest_allowed("Unlicense/MIT"));
        assert!(!manifest_allowed("Unlicense"));
    }

    #[test]
    fn rejects_mixed_legacy_and_spdx_syntax() {
        for expression in [
            "MIT/Apache-2.0 AND Zlib",
            "MIT/Apache-2.0 OR Zlib",
            "MIT/Apache-2.0 WITH LLVM-exception",
            "MIT/(Apache-2.0)",
            "MIT//Zlib",
        ] {
            assert!(!manifest_allowed(expression), "{expression}");
        }
    }

    #[test]
    fn reads_registry_and_git_packages_but_skips_workspace_members() {
        let lock = r#"
[[package]]
name = "workspace"
version = "1.0.0"

[[package]]
name = "registry"
version = "2.0.0"
source = "registry+https://example.com/index"

[[package]]
name = "git"
version = "3.0.0"
source = "git+https://example.com/repo#commit"
"#;
        let packages = packages(lock).unwrap();
        assert_eq!(
            packages,
            [
                Package {
                    name: "git",
                    version: "3.0.0",
                    source: "git+https://example.com/repo#commit"
                },
                Package {
                    name: "registry",
                    version: "2.0.0",
                    source: "registry+https://example.com/index"
                },
            ]
        );
        assert!(
            packages[0]
                .license(&[])
                .unwrap_err()
                .to_string()
                .contains("unsupported source")
        );
    }

    #[test]
    fn sorts_inventory_and_reports_stale_content() {
        let package = |name| Package {
            name,
            version: "1.0.0",
            source: "registry+index",
        };
        let generated = render(vec![
            (package("z"), "MIT".into()),
            (package("a"), "MIT/Apache-2.0".into()),
        ]);
        assert!(generated.ends_with("| a | 1.0.0 | MIT/Apache-2.0 |\n| z | 1.0.0 | MIT |\n"));
        assert!(check_inventory(&generated.replace('\n', "\r\n"), &generated).is_ok());
        assert!(
            check_inventory("", &generated)
                .unwrap_err()
                .to_string()
                .contains("is stale")
        );
    }

    const TABLE: &str = "| path | source | licence |
| --- | --- | --- |
| a.svg | upstream | ISC |
| b.svg | upstream | MIT |
| c.cur | original | GPL-3.0-only |";

    fn icons() -> BTreeSet<String> {
        ["a.svg", "b.svg", "c.cur"].map(String::from).into()
    }

    #[test]
    fn accepts_complete_asset_inventory() {
        check_assets(TABLE, icons()).unwrap();
    }

    #[test]
    fn rejects_unlisted_icon() {
        let mut files = icons();
        files.insert("new.svg".into());
        let error = check_assets(TABLE, files).unwrap_err();
        assert!(error.to_string().contains("unlisted asset: new.svg"));
    }

    #[test]
    fn rejects_missing_icon() {
        let mut files = icons();
        files.remove("c.cur");
        let error = check_assets(TABLE, files).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("missing file or duplicate row: c.cur")
        );
    }

    #[test]
    fn rejects_unapproved_asset_license() {
        let error = check_assets(&TABLE.replace("MIT", "Apache-2.0"), icons()).unwrap_err();
        assert!(error.to_string().contains("unapproved license"));
    }

    #[test]
    fn rejects_missing_source_and_duplicate_rows() {
        assert!(check_assets(&TABLE.replace("original", " "), icons()).is_err());
        assert!(check_assets(&format!("{TABLE}\n| a.svg | upstream | ISC |"), icons()).is_err());
    }
}
