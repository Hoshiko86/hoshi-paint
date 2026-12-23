"""Rebuilds past daily points of history.json from GitHub and git history.

    python3 scripts/health.py backfill --out site --days 60

Rebuilds, for each past day, what `collect` would have shown that day:
cycle time and issue quality (codex-task issues), flaky rate and main CI
health (Actions runs), first-pass reviews (codex/* PR verdicts), and parity
and test counts (docs/PARITY.md and the sources at main as of that day; needs
full git history). Coverage, mutation score, the owner inbox, spend and
dependencies have no history to rebuild and start from the first run.
A value already measured for a day is never overwritten.
"""

from __future__ import annotations

import datetime as dt
import subprocess

import health
from health import ISSUE_WINDOW_DAYS, WINDOW_DAYS, parse_time, ratio

TEST_PATTERN = r"^\s*#\[(test|tokio::test)\]"
RUST_TEST_PATHS = ["crates", "apps", "xtask"]


def git(*args: str) -> str:
    result = subprocess.run(["git", *args], cwd=health.ROOT, capture_output=True,
                            text=True, check=False)
    return result.stdout if result.returncode == 0 else ""


def revision_at(day: dt.date, branch: str = "HEAD") -> str | None:
    """Last commit on `branch` at the end of `day` (UTC), if any."""
    end = f"{day.isoformat()}T23:59:59Z"
    return git("rev-list", "-1", f"--before={end}", branch).strip() or None


def grep_count(rev: str, pattern: str, paths: list[str]) -> int:
    """Matches of `pattern` in `paths` at `rev` (git grep -c prints file:count)."""
    output = git("grep", "-c", "-E", pattern, rev, "--", *paths)
    return sum(int(line.rsplit(":", 1)[1]) for line in output.splitlines() if ":" in line)


def tests_at(rev: str) -> int:
    """The `count_test_types` total at `rev`."""
    return (grep_count(rev, TEST_PATTERN, [f"{p}/*.rs" for p in RUST_TEST_PATHS])
            + grep_count(rev, r'^\s*name:\s*"', ["xtask/src/smoke.rs"])
            + grep_count(rev, r"^\s*def test_", ["scripts/test_*.py"]))


def parity_at(rev: str) -> float | None:
    markdown = git("show", f"{rev}:docs/PARITY.md")
    return health.parse_parity(markdown)["percent"] if markdown else None


def day_end(day: dt.date) -> dt.datetime:
    return dt.datetime.combine(day, dt.time(23, 59, 59), dt.timezone.utc)


def issues_as_of(stories: list[dict], when: dt.datetime) -> dict:
    """summarize_issues() as it would have read at `when`."""
    window = when - dt.timedelta(days=ISSUE_WINDOW_DAYS)
    seen = []
    for story in stories:
        started = parse_time(story["started"])
        if not started or not window <= started <= when:
            continue
        closed = parse_time(story["closed"])
        if closed and closed > when:
            story = {**story, "closed": None, "cycle_hours": None}
        seen.append(story)
    return health.summarize_issues(seen, when)


def ci_as_of(runs: list[dict], when: dt.datetime) -> dict:
    since = when - dt.timedelta(days=WINDOW_DAYS)
    window = [r for r in runs if since <= parse_time(r["created_at"]) <= when]
    flaky = sum(1 for r in window if r.get("rerun_kind") == "flaky")
    starved = sum(1 for r in window if r.get("rerun_kind") == "runner")
    main = [r for r in window if r["head_branch"] == "main" and r["event"] == "push"]
    green = sum(1 for r in main if r["conclusion"] == "success")
    red = sum(1 for r in main if r["conclusion"] in ("failure", "timed_out"))
    return {"flaky_percent": ratio(flaky, len(window)),
            "runner_wait_percent": ratio(starved, len(window)),
            "main_green": ratio(green, green + red)}


def first_pass_as_of(pulls: list[dict], when: dt.datetime) -> float | None:
    since = when - dt.timedelta(days=ISSUE_WINDOW_DAYS)
    reviewed = ready = 0
    for pull in pulls:
        if not since <= parse_time(pull["created_at"]) <= when:
            continue
        found = [(t, v) for t, v in pull["verdicts"] if t <= when]
        if found:
            reviewed += 1
            ready += found[0][1].lower().startswith("ready")
    return ratio(ready, reviewed)


def backfill(days: int, today: dt.date | None = None, gh: health.GitHub | None = None) -> list[dict]:
    gh = gh or health.GitHub()
    today = today or dt.datetime.now(dt.timezone.utc).date()
    first = today - dt.timedelta(days=days)
    reach = day_end(first) - dt.timedelta(days=ISSUE_WINDOW_DAYS)
    stories = health.fetch_issue_stories(gh, reach)
    runs = health.fetch_ci_runs(gh, day_end(first) - dt.timedelta(days=WINDOW_DAYS), limit=30)
    pulls = health.fetch_codex_pulls(gh, reach, limit=15)
    full_git = has_history()
    points = []
    for offset in range(days, 0, -1):
        day = today - dt.timedelta(days=offset)
        when = day_end(day)
        issues = issues_as_of(stories, when)
        rev = revision_at(day) if full_git else None
        points.append({
            "date": day.isoformat(),
            "tests": tests_at(rev) if rev else None,
            "parity": parity_at(rev) if rev else None,
            "issues_clean": issues["quality"]["percent_clean"],
            "cycle_median_hours": issues["cycle"]["median_hours"],
            **ci_as_of(runs, when),
            "first_pass": first_pass_as_of(pulls, when),
            "backfilled": True,
        })
    return points


def has_history() -> bool:
    return git("rev-parse", "--is-shallow-repository").strip() == "false"


def summary(points: list[dict]) -> str:
    filled = {k for p in points for k, v in p.items() if v is not None and k != "date"}
    return f"{len(points)} days; fields: {', '.join(sorted(filled - {'backfilled'}))}"

