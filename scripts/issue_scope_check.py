"""Advisory scope check for a codex-task issue, run before it is queued.

Lists tracked files under apps/, crates/ and xtask/ that use a code name the
issue mentions in backticks but that its `## Files` section doesn't list.
Those are the usual reasons Codex stops to ask: a test that asserts the old
behavior, a re-export, a struct literal or a count in another file.

It only reports. It never edits the issue, never blocks, and always exits 0
once it has read the issue. The issue writer adds each file the change needs
or leaves it out on purpose.

    python3 scripts/issue_scope_check.py 1028
    python3 scripts/issue_scope_check.py --body-file issue.md
"""

import argparse
import re
import subprocess
import sys

import codex_dispatch

SEARCH_ROOTS = ("apps", "crates", "xtask")
# Past this many unlisted files a name is too common to list one by one.
MAX_LISTED = 12
MIN_LENGTH = 5
# Language words and app-wide types that match almost every file.
COMMON = {"in-out", "include_str", "RefCell", "AppWindow", "SharedController", "cfg_attr"}
_WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*(?:-[A-Za-z0-9_]+)*")
# Slint names are kebab-case; Rust reaches them as snake_case, often behind
# a generated accessor prefix.
_RUST_PREFIX = "(get_|set_|invoke_|on_)?"


def _without_files_section(body):
    return re.sub(r"^##\s+Files\b[^\n]*\n.*?(?=^##\s|\Z)", "", body or "", flags=re.M | re.S)


def _code_like(word):
    if len(word) < MIN_LENGTH:
        return False
    return "_" in word or "-" in word or bool(re.search(r"[a-z][A-Z]", word))


def names(body):
    """Code names in the issue's inline backticks, outside `## Files`, in order."""
    found = []
    text = re.sub(r"```.*?```", "", _without_files_section(body), flags=re.S)
    for span in re.findall(r"`([^`\n]+)`", text):
        span = span.strip()
        if span.startswith(("cargo ", "git ", "python")) or "/" in span:
            continue
        if re.fullmatch(r"[\w.-]+\.[a-z]{1,5}", span):  # a file name
            continue
        for word in _WORD.findall(span):
            word = word.strip("-_")
            if _code_like(word) and word not in COMMON and word not in found:
                found.append(word)
    return found


def pattern(name):
    """A POSIX extended regex (git grep -E) for `name` and its Slint/Rust spelling.

    Names hold only letters, digits, `_` and `-`, so they need no escaping."""
    snake = name.replace("-", "_")
    kebab = name.replace("_", "-")
    parts = [rf"(^|[^A-Za-z0-9_]){_RUST_PREFIX}{snake}([^A-Za-z0-9_]|$)"]
    if kebab != snake:
        parts.append(rf"(^|[^A-Za-z0-9_-]){kebab}([^A-Za-z0-9_-]|$)")
    return "|".join(f"({p})" for p in parts)


def git_grep(regex):
    """Tracked files under SEARCH_ROOTS whose text matches `regex`."""
    result = subprocess.run(["git", "grep", "-l", "-I", "-E", "-e", regex, "--", *SEARCH_ROOTS],
                            capture_output=True, text=True, check=False)
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr.strip() or "git grep failed")
    return sorted(filter(None, result.stdout.splitlines()))


_BRACES = re.compile(r"([\w./-]*)\{([^{}\n]*)\}([\w./-]*)")


def expand_braces(body):
    """`dir/{a.rs,b.rs}` as `dir/a.rs dir/b.rs`.

    The dispatcher reads a brace list as its whole folder, which is right for
    reserving files but would hide unlisted siblings here."""
    def expand(match):
        items = [i for i in re.split(r"[,\s`]+", match[2]) if i]
        return " ".join(f"{match[1]}{item}{match[3]}" for item in items)
    return _BRACES.sub(expand, body or "")


def listed_paths(body):
    """The issue's Files paths, or None when the section can't be parsed."""
    try:
        return codex_dispatch.issue_files(expand_braces(body))
    except ValueError:
        return None


def covered(path, listed):
    return any(item == "*" or path == item or (item.endswith("/") and path.startswith(item))
               for item in listed)


def check(body, grep=git_grep):
    """{name: unlisted files} plus the names found nowhere and the parse state."""
    listed = listed_paths(body)
    unlisted, missing = {}, []
    for name in names(body):
        files = grep(pattern(name))
        if not files:
            missing.append(name)
            continue
        extra = [f for f in files if not covered(f, listed or set())]
        if extra:
            unlisted[name] = extra
    return {"unlisted": unlisted, "missing": missing, "parsed": listed is not None,
            "wildcard": bool(listed) and "*" in listed}


def report(result):
    lines = ["Scope check (advisory): files that use the issue's names but aren't in `## Files`."]
    if not result["parsed"]:
        lines.append("- The `## Files` section didn't parse, so every match is shown.")
    if result["wildcard"]:
        lines.append("- `## Files` lists a folder or extension that covers everything.")
    if not result["unlisted"]:
        lines.append("- None found.")
    by_files = {}
    for name, files in result["unlisted"].items():
        by_files.setdefault(tuple(files), []).append(name)
    for files, group in by_files.items():
        label = ", ".join(f"`{n}`" for n in group)
        if len(files) > MAX_LISTED:
            lines.append(f"- {label}: {len(files)} unlisted files (too common to list)")
        else:
            lines.append(f"- {label}:")
            lines.extend(f"  - {f}" for f in files)
    if result["missing"]:
        lines.append("New names (no match yet): " + ", ".join(f"`{n}`" for n in result["missing"]))
    return "\n".join(lines)


def issue_body(number):
    result = subprocess.run(["gh", "api", f"repos/{{owner}}/{{repo}}/issues/{number}", "--jq", ".body"],
                            capture_output=True, text=True, check=False)
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or "gh api failed")
    return result.stdout


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("issue", nargs="?", type=int, help="issue number")
    source.add_argument("--body-file", help="read the issue body from this file")
    args = parser.parse_args(argv)
    try:
        if args.body_file:
            with open(args.body_file, encoding="utf-8") as f:
                body = f.read()
        else:
            body = issue_body(args.issue)
        print(report(check(body)))
    except (OSError, RuntimeError) as error:
        print(f"scope check: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
