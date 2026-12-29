#!/usr/bin/env python3
"""Project health metrics for the dashboard described in docs/HEALTH.md.

    python3 scripts/health.py collect --out site
    python3 scripts/health.py mutants --out site shard1/outcomes.json ...
    python3 scripts/health.py agents --out site   (scripts/health_agents.py)
    python3 scripts/health.py backfill --out site --days 60   (scripts/health_backfill.py)

`collect` writes site/health.json (today's numbers), appends to
site/history.json (one point per day) and copies the dashboard page. Each
metric is collected on its own: one that fails is shown as unavailable with
its reason, and the others still publish.

GitHub is read through the `gh` CLI (GH_TOKEN in Actions). The OpenAI spend
metric needs OPENAI_ADMIN_KEY; without it the metric says so. Standard
library only, so the workflow needs no Python packages.
"""

from __future__ import annotations

import argparse
import datetime as dt
import io
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = os.environ.get("GITHUB_REPOSITORY", "Hoshiko86/hoshi-paint")
DASHBOARD = Path(__file__).resolve().parent / "health_dashboard.html"
WINDOW_DAYS = 30
ISSUE_WINDOW_DAYS = 90
HISTORY_LIMIT = 400


# ---------------------------------------------------------------- helpers


def parse_time(value: str | None) -> dt.datetime | None:
    if not value:
        return None
    return dt.datetime.fromisoformat(value.replace("Z", "+00:00"))


def hours_between(start: dt.datetime, end: dt.datetime) -> float:
    return round((end - start).total_seconds() / 3600, 2)


def percentile(values: list[float], fraction: float) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    index = min(len(ordered) - 1, max(0, round(fraction * (len(ordered) - 1))))
    return round(ordered[index], 2)


def median(values: list[float]) -> float | None:
    return round(statistics.median(values), 2) if values else None


def ratio(part: int, whole: int) -> float | None:
    return round(100 * part / whole, 1) if whole else None


class GitHub:
    """Thin `gh api` wrapper; page through lists with per_page=100&page=N."""

    def __init__(self, repo: str = REPO, token: str | None = None):
        self.repo = repo
        self.token = token

    def get(self, path: str, raw: bool = False):
        path = path.replace("{repo}", self.repo)
        command = ["gh", "api", "-X", "GET", path]
        env = {**os.environ, "GH_TOKEN": self.token} if self.token else None
        result = subprocess.run(command, capture_output=True, check=False, env=env)
        if result.returncode != 0:
            message = result.stderr.decode(errors="replace").strip()
            raise RuntimeError(f"gh api {path}: {message[:300]}")
        return result.stdout if raw else json.loads(result.stdout or b"null")

    def pages(self, path: str, key: str | None = None, limit: int = 10, stop=None):
        separator = "&" if "?" in path else "?"
        items = []
        for page in range(1, limit + 1):
            data = self.get(f"{path}{separator}per_page=100&page={page}")
            batch = data[key] if key else data
            items.extend(batch)
            if len(batch) < 100 or (stop and batch and stop(batch[-1])):
                break
        return items


def guarded(name: str, collect, *args) -> dict:
    """Runs one collector; a failure becomes an `ok: false` entry."""
    try:
        result = collect(*args)
        result.setdefault("ok", True)
        return result
    except Exception as error:  # noqa: BLE001 - one metric must not sink the rest
        print(f"health: {name} unavailable: {error}", file=sys.stderr)
        return {"ok": False, "error": str(error)[:400]}


# ------------------------------------------------------------- coverage


def parse_floors(source: str) -> list[dict]:
    """Floors from xtask/src/coverage.rs, so the dashboard shows the same gates."""
    pattern = re.compile(
        r'package:\s*"([^"]+)",\s*path:\s*"([^"]+)",(?:\s*//[^\n]*\n)*\s*lines:\s*(\d+)'
    )
    return [
        {"package": p, "path": path, "floor": int(floor)}
        for p, path, floor in pattern.findall(source)
    ]


def parse_lcov(text: str, floors: list[dict]) -> dict:
    """Line coverage per floor crate and in total, from an lcov.info report."""
    found = {f["package"]: 0 for f in floors}
    hit = dict(found)
    current = None
    for line in text.splitlines():
        if line.startswith("SF:"):
            path = line[3:].replace("\\", "/")
            current = next((f["package"] for f in floors if f"/{f['path']}" in path
                            or path.startswith(f["path"])), None)
        elif current and line.startswith("LF:"):
            found[current] += int(line[3:])
        elif current and line.startswith("LH:"):
            hit[current] += int(line[3:])
        elif line == "end_of_record":
            current = None
    crates = [
        {**f, "lines": found[f["package"]], "covered": hit[f["package"]],
         "percent": round(100 * hit[f["package"]] / found[f["package"]], 2)
         if found[f["package"]] else None}
        for f in floors
    ]
    total_found, total_hit = sum(found.values()), sum(hit.values())
    return {
        "crates": crates,
        "percent": round(100 * total_hit / total_found, 2) if total_found else None,
    }


def latest_main_artifact(gh: GitHub, name: str) -> tuple[bytes, dict]:
    runs = gh.get("repos/{repo}/actions/workflows/ci.yml/runs"
                  "?branch=main&event=push&status=success&per_page=20")["workflow_runs"]
    for run in runs:
        artifacts = gh.get(f"repos/{{repo}}/actions/runs/{run['id']}/artifacts")["artifacts"]
        for artifact in artifacts:
            if artifact["name"] == name and not artifact["expired"]:
                data = gh.get(f"repos/{{repo}}/actions/artifacts/{artifact['id']}/zip", raw=True)
                return data, {"run": run["html_url"], "sha": run["head_sha"][:7],
                              "date": run["created_at"]}
    raise RuntimeError(f"no unexpired '{name}' artifact on recent green main runs")


def unzip_member(data: bytes, suffix: str) -> str:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for member in archive.namelist():
            if member.endswith(suffix):
                return archive.read(member).decode()
    raise RuntimeError(f"{suffix} not in artifact")


def collect_coverage(gh: GitHub) -> dict:
    floors = parse_floors((ROOT / "xtask/src/coverage.rs").read_text())
    data, source = latest_main_artifact(gh, "coverage")
    return {**parse_lcov(unzip_member(data, "lcov.info"), floors), "source": source}


# ------------------------------------------------------------ test types

TEST_ATTR = re.compile(r"^\s*#\[(?:test|tokio::test)\]", re.MULTILINE)


def count_attrs(directory: Path) -> int:
    if not directory.is_dir():
        return 0
    return sum(len(TEST_ATTR.findall(p.read_text(errors="replace")))
               for p in directory.rglob("*.rs"))


def count_test_types(root: Path = ROOT) -> dict:
    """Tests by kind, counted from the sources (see docs/HEALTH.md)."""
    domain = ["crates/hoshi-core", "crates/hoshi-controller"]
    smoke = (root / "xtask/src/smoke.rs").read_text()
    python = sum(len(re.findall(r"^\s*def test_", p.read_text(), re.MULTILINE))
                 for p in (root / "scripts").glob("test_*.py"))
    kinds = [
        {"kind": "Logic (unit)", "what": "core and controller unit tests in src/",
         "count": sum(count_attrs(root / d / "src") for d in domain)},
        {"kind": "Integration", "what": "core and controller tests/ through the public API",
         "count": sum(count_attrs(root / d / "tests") for d in domain)},
        {"kind": "UI (headless)", "what": "desktop tests on Slint's testing backend",
         "count": count_attrs(root / "apps/desktop/src") + count_attrs(root / "apps/desktop/tests")},
        {"kind": "Native smoke", "what": "real windows on Linux, Windows and macOS",
         "count": len(re.findall(r'^\s*name:\s*"', smoke, re.MULTILINE))},
        {"kind": "Tooling", "what": "xtask and scripts/ tests",
         "count": count_attrs(root / "xtask/src") + python},
    ]
    return {"kinds": kinds, "total": sum(k["count"] for k in kinds)}


def junit_totals(xml: str) -> dict:
    match = re.search(r"<testsuites[^>]*\btests=\"(\d+)\"[^>]*\bfailures=\"(\d+)\"", xml)
    if not match:
        raise RuntimeError("junit.xml has no <testsuites> totals")
    time = re.search(r"<testsuites[^>]*\btime=\"([\d.]+)\"", xml)
    return {"executed": int(match.group(1)), "failures": int(match.group(2)),
            "seconds": round(float(time.group(1)), 1) if time else None}


def collect_test_types(gh: GitHub) -> dict:
    result = count_test_types()
    try:
        data, source = latest_main_artifact(gh, "junit-ubuntu-latest")
        result["ci"] = {**junit_totals(unzip_member(data, "junit.xml")), "source": source}
    except Exception as error:  # noqa: BLE001 - static counts still stand
        result["ci"] = {"error": str(error)[:200]}
    return result


# -------------------------------------------------------- test strength


def summarize_mutants(outcome_files: list[dict]) -> dict:
    """Totals over cargo-mutants outcomes.json files (one per shard)."""
    totals = {"caught": 0, "missed": 0, "timeout": 0, "unviable": 0}
    missed = []
    for data in outcome_files:
        for outcome in data.get("outcomes", []):
            summary = outcome.get("summary", "")
            scenario = outcome.get("scenario")
            if not isinstance(scenario, dict) or "Mutant" not in scenario:
                continue
            key = {"CaughtMutant": "caught", "MissedMutant": "missed",
                   "Timeout": "timeout", "Unviable": "unviable"}.get(summary)
            if key:
                totals[key] += 1
            if key == "missed" and len(missed) < 25:
                mutant = scenario["Mutant"]
                span = mutant.get("span", {}).get("start", {})
                missed.append({"file": mutant.get("file"), "line": span.get("line"),
                               "change": f"{mutant.get('function', {}).get('function_name', '')}: "
                                         f"{mutant.get('replacement', '')}".strip(": ")})
    tested = totals["caught"] + totals["missed"] + totals["timeout"]
    return {**totals, "score": ratio(totals["caught"], tested), "sample_missed": missed}


def collect_mutants(out: Path) -> dict:
    path = out / "mutants.json"
    if not path.exists():
        raise RuntimeError("no mutation run yet (weekly job, or run the workflow with mutants)")
    return json.loads(path.read_text())

# ------------------------------------------------------------------ speed

# tool_profile workload → the name the Speed card shows, in display order.
SPEED_LABELS = {
    "move_pixels_400": "Move Selected Pixels, 400×400, per step",
    "move_pixels_all": "Move Selected Pixels, Select All, per step",
    "move_release_frame": "Releasing a move drag (next frame)",
    "move_finish_frame": "Finishing a move (next frame)",
    "undo_frame": "Undo of Finish (next frame)",
    "wand_click": "Magic Wand click",
    "line_drag": "Line/Curve drag step",
    "rect_drag": "Rectangle drag step",
    "idle_active_shape": "Frame with an active shape, no change",
    "color_change_active_shape": "Color change with an active shape",
    "layer_opacity": "Layer opacity change",
    "pan_step": "Pan step",
    "brush_move": "Brush move",
}
SPEED_KEEP_DAYS = 90
SPEED_BASELINE_DAYS = 7
SPEED_MIN_BASELINE = 3
SPEED_FLAG_RATIO = 1.25


def append_speed(trend: list[dict], result: dict, day: dt.date) -> list[dict]:
    """Adds one nightly tool_profile result; a re-run the same day replaces it."""
    point = {"date": day.isoformat(), "commit": result.get("commit", "")[:7],
             "cpus": result.get("cpus"), "cpu_model": result.get("cpu_model", "unknown"),
             "p50": {k: v["p50"] for k, v in result.get("results", {}).items() if "p50" in v}}
    oldest = (day - dt.timedelta(days=SPEED_KEEP_DAYS)).isoformat()
    kept = [p for p in trend if p.get("date") != point["date"] and p.get("date", "") > oldest]
    return sorted([*kept, point], key=lambda p: p["date"])


def summarize_speed(trend: list[dict]) -> dict:
    """Latest p50 per workload against the median of the previous 7 days.

    Only nights on the same, known CPU model count towards the median (and
    the sparkline), and a row is flagged slower when its latest p50 is more
    than 25% above the unrounded median with at least three nights to
    compare."""
    if not trend:
        raise RuntimeError("no speed run yet (nightly Speed trend workflow)")
    latest = trend[-1]
    since = (dt.date.fromisoformat(latest["date"])
             - dt.timedelta(days=SPEED_BASELINE_DAYS)).isoformat()
    model = latest.get("cpu_model") or "unknown"
    same = (lambda p: p.get("cpu_model") == model) if model != "unknown" else (lambda p: False)
    baseline = [p for p in trend[:-1] if p["date"] >= since and same(p)]
    rows = []
    for key, label in SPEED_LABELS.items():
        value = latest["p50"].get(key)
        if value is None:
            continue
        previous = [p["p50"][key] for p in baseline if key in p["p50"]]
        typical = statistics.median(previous) if len(previous) >= SPEED_MIN_BASELINE else None
        series = [p for p in trend[-30:] if p is latest or same(p)]
        rows.append({"key": key, "label": label, "p50": round(value, 2),
                     "median_7d": None if typical is None else round(typical, 2),
                     "nights": len(previous),
                     "slower": typical is not None and value > SPEED_FLAG_RATIO * typical,
                     "series": [{"date": p["date"], "p50": p["p50"].get(key)} for p in series]})
    return {"date": latest["date"], "commit": latest.get("commit", ""),
            "cpu_model": latest.get("cpu_model"), "cpus": latest.get("cpus"),
            "rows": rows, "slower": sum(r["slower"] for r in rows)}


def collect_speed(out: Path) -> dict:
    path = out / "speed.json"
    trend = json.loads(path.read_text()) if path.exists() else []
    return summarize_speed(trend)


# ------------------------------------------------------------------ parity

STATUS_MARKS = {"✅": "done", "🟡": "partial", "📋": "planned", "❌": "missing"}


def parse_parity(markdown: str) -> dict:
    """Counts PARITY.md rows by status mark, per `## ` area, before the extras."""
    areas: dict[str, dict] = {}
    area = None
    for line in markdown.splitlines():
        if line.startswith("## "):
            area = line[3:].strip()
            if area.lower().startswith(("hoshi-only", "summary")):
                area = None
            continue
        if not area or not line.startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 3:
            continue
        status = next((v for k, v in STATUS_MARKS.items() if cells[2].startswith(k)), None)
        if status:
            bucket = areas.setdefault(area, {"area": area, "done": 0, "partial": 0,
                                             "planned": 0, "missing": 0})
            bucket[status] += 1
    rows = list(areas.values())
    totals = {k: sum(r[k] for r in rows) for k in STATUS_MARKS.values()}
    count = sum(totals.values())
    as_of = re.search(r"As of \*\*(\d{4}-\d{2}-\d{2})\*\*", markdown)
    return {"areas": rows, **totals, "rows": count,
            "percent": round(100 * (totals["done"] + 0.5 * totals["partial"]) / count, 1)
            if count else None,
            "done_percent": ratio(totals["done"], count),
            "as_of": as_of.group(1) if as_of else None}


def collect_parity(gh: GitHub | None = None) -> dict:
    result = parse_parity((ROOT / "docs/PARITY.md").read_text())
    if gh is not None:
        try:
            result.update(parity_freshness(gh))
        except Exception as error:  # noqa: BLE001 - the score must survive an API hiccup
            print(f"health: parity freshness unavailable: {error}", file=sys.stderr)
    return result


def parity_freshness(gh: GitHub) -> dict:
    """When PARITY.md last changed and how many PRs merged since: the score only
    moves when someone updates the doc, so a long gap means it is behind."""
    commits = gh.get("repos/{repo}/commits?path=docs/PARITY.md&per_page=1")
    if not commits:
        return {}
    changed = commits[0]["commit"]["committer"]["date"]
    found = gh.get("search/issues?q=" + urllib.parse.quote(
        f"repo:{gh.repo} is:pr is:merged merged:>{changed}"))
    return {"doc_changed": changed, "merged_since": found.get("total_count", 0)}


# ------------------------------------------- issue quality and cycle time

CONNECTOR = "chatgpt-codex-connector"


def is_scope_question(comment: dict) -> bool:
    body = comment.get("body") or ""
    app = (comment.get("performed_via_github_app") or {}).get("slug")
    if app == CONNECTOR:
        return "?" in body
    return body.lstrip().startswith("❓ **Codex** stopped with a scope question")


def is_start_signal(comment: dict) -> bool:
    body = (comment.get("body") or "").lstrip()
    app = (comment.get("performed_via_github_app") or {}).get("slug")
    return body.startswith("/codex-implement") or app == CONNECTOR


def issue_story(issue: dict, comments: list[dict], timeline: list[dict]) -> dict:
    """Questions, follow-ups and start/finish times for one codex-task issue."""
    starts = [parse_time(c["created_at"]) for c in comments if is_start_signal(c)]
    for event in timeline:
        source = (event.get("source") or {}).get("issue") or {}
        # Any pull request that links the issue marks work as started.
        if event.get("event") == "cross-referenced" and source.get("pull_request"):
            starts.append(parse_time(source.get("created_at")))
    starts = [s for s in starts if s]
    questions = [c for c in comments if is_scope_question(c)]
    owner_pings = sum(1 for e in timeline if e.get("event") == "labeled"
                      and (e.get("label") or {}).get("name") == "needs-owner")
    start = min(starts) if starts else None
    closed = parse_time(issue.get("closed_at"))
    completed = issue.get("state_reason") in (None, "completed")
    return {
        "number": issue["number"], "title": issue["title"], "url": issue["html_url"],
        "questions": len(questions), "owner_pings": owner_pings,
        "started": start.isoformat() if start else None,
        "closed": closed.isoformat() if closed else None,
        "cycle_hours": hours_between(start, closed)
        if start and closed and completed and closed >= start else None,
    }


def summarize_issues(stories: list[dict], now: dt.datetime) -> dict:
    started = [s for s in stories if s["started"]]
    with_questions = [s for s in started if s["questions"]]
    cycle_window = now - dt.timedelta(days=WINDOW_DAYS)
    cycles = [s["cycle_hours"] for s in started if s["cycle_hours"] is not None
              and parse_time(s["closed"]) >= cycle_window]
    in_progress = [s for s in started if not s["closed"]]
    return {
        "quality": {
            "issues": len(started), "with_questions": len(with_questions),
            "percent_clean": ratio(len(started) - len(with_questions), len(started)),
            "questions": sum(s["questions"] for s in started),
            "owner_pings": sum(s["owner_pings"] for s in started),
            "worst": sorted(with_questions, key=lambda s: -s["questions"])[:6],
        },
        "cycle": {
            "closed": len(cycles), "median_hours": median(cycles),
            "p85_hours": percentile(cycles, 0.85),
            "in_progress": [{k: s[k] for k in ("number", "title", "url", "started")}
                            for s in in_progress][:10],
            "recent": sorted((s for s in started if s["cycle_hours"] is not None),
                             key=lambda s: s["closed"])[-30:],
        },
    }


def fetch_issue_stories(gh: GitHub, since: dt.datetime) -> list[dict]:
    """issue_story() for every codex-task issue updated since `since`."""
    stamp = since.strftime("%Y-%m-%dT%H:%M:%SZ")
    stories = []
    for issue in gh.pages(f"repos/{{repo}}/issues?labels=codex-task&state=all&since={stamp}"):
        if issue.get("pull_request"):
            continue
        number = issue["number"]
        comments = gh.pages(f"repos/{{repo}}/issues/{number}/comments", limit=3)
        timeline = gh.pages(f"repos/{{repo}}/issues/{number}/timeline", limit=3)
        stories.append(issue_story(issue, comments, timeline))
    return stories


def collect_issues(gh: GitHub, now: dt.datetime, stories: list[dict] | None = None) -> dict:
    since = now - dt.timedelta(days=ISSUE_WINDOW_DAYS)
    if stories is None:
        stories = fetch_issue_stories(gh, since)
    recent = [s for s in stories if not s["started"] or parse_time(s["started"]) >= since
              or not s["closed"]]
    return {**summarize_issues(recent, now), "window_days": ISSUE_WINDOW_DAYS}


# ------------------------------------------------------ project throughput

AUTHORS = (("codex/", "codex"), ("claude/", "claude"))


def pr_author(branch: str) -> str:
    """Who did the work, by branch: every PR is opened with the owner's token."""
    return next((who for prefix, who in AUTHORS if branch.startswith(prefix)), "owner")


def week_start(day: dt.date) -> dt.date:
    return day - dt.timedelta(days=day.weekday())


def summarize_throughput(merged: list[dict], stories: list[dict], today: dt.date) -> dict:
    """Weekly and daily output over the project's life, with its best and worst weeks."""
    weeks: dict[dt.date, dict] = {}
    days: dict[str, int] = {}
    first = min([parse_time(p["merged_at"]).date() for p in merged] or [today])
    cursor = week_start(first)
    while cursor <= today:
        weeks[cursor] = {"week": cursor.isoformat(), "codex": 0, "claude": 0, "owner": 0,
                         "issues_closed": 0, "cycles": [], "questions": 0}
        cursor += dt.timedelta(days=7)
    for pull in merged:
        day = parse_time(pull["merged_at"]).date()
        weeks[week_start(day)][pr_author(pull["head"]["ref"])] += 1
        days[day.isoformat()] = days.get(day.isoformat(), 0) + 1
    for story in stories:
        if story["cycle_hours"] is None:
            continue
        week = weeks.get(week_start(parse_time(story["closed"]).date()))
        if week:
            week["issues_closed"] += 1
            week["cycles"].append(story["cycle_hours"])
            week["questions"] += story["questions"]
    rows = []
    for week in weeks.values():
        cycles = week.pop("cycles")
        week["merged"] = week["codex"] + week["claude"] + week["owner"]
        week["median_cycle_hours"] = median(cycles)
        week["partial"] = week_start(today).isoformat() == week["week"]
        rows.append(week)
    full = [w for w in rows if not w["partial"]]
    ranked = sorted(full, key=lambda w: w["merged"])
    span = (today - first).days + 1
    return {
        "since": first.isoformat(), "weeks": rows,
        "days": [{"date": (first + dt.timedelta(days=i)).isoformat(),
                  "merged": days.get((first + dt.timedelta(days=i)).isoformat(), 0)}
                 for i in range(span)],
        "best_weeks": [w["week"] for w in ranked[::-1][:3]],
        "slowest_weeks": [w["week"] for w in ranked[:3]],
        "totals": {"merged": len(merged),
                   "codex": sum(w["codex"] for w in rows), "claude": sum(w["claude"] for w in rows),
                   "owner": sum(w["owner"] for w in rows),
                   "issues_closed": sum(w["issues_closed"] for w in rows),
                   "per_active_day": round(len(merged) / max(1, len(days)), 1),
                   "active_days": len(days), "days": span},
    }


def collect_throughput(gh: GitHub, now: dt.datetime, stories: list[dict] | None) -> dict:
    pulls = gh.pages("repos/{repo}/pulls?state=closed&sort=created&direction=asc", limit=30)
    merged = [p for p in pulls if p.get("merged_at")]
    return summarize_throughput(merged, stories or [], now.date())


# ------------------------------------------------------- CI health, flakes


# Steps that install tools or fetch code: a failure there is infrastructure,
# not a test. Anything else that fails (tests, smokes, coverage) is a test.
SETUP_STEP = re.compile(r"prerequisites|^set up|^install|^checkout|^download|^run actions/|"
                        r"rust-cache|^(restore |save )?cache\b", re.IGNORECASE)
AGGREGATE_JOBS = {"ci-ok"}


def classify_rerun(first_conclusion: str | None, final_conclusion: str | None) -> str | None:
    """A re-run that went green: flaky after a failure, infra after a cancel.

    `classify_attempt` refines this from the first attempt's jobs."""
    if final_conclusion != "success":
        return None
    if first_conclusion == "failure":
        return "flaky"
    if first_conclusion in ("cancelled", "startup_failure"):
        return "infra"
    return None


def classify_attempt(jobs: list[dict]) -> dict:
    """Why a first attempt went red, from its jobs.

    `runner`: every broken job was cancelled before a step ran (no machine).
    `infra`: a setup step failed, or a job was cancelled mid-run.
    `flaky`: a real test step failed (and the re-run passed).
    """
    broken = [j for j in jobs if j.get("name") not in AGGREGATE_JOBS
              and j.get("conclusion") not in ("success", "skipped", "neutral", None)]
    tests, infra, runner = [], [], []
    for job in broken:
        steps = job.get("steps") or []
        failed = [st["name"] for st in steps if st.get("conclusion") == "failure"]
        if not any(st.get("conclusion") for st in steps if st.get("name") != "Set up job") \
                and job.get("conclusion") == "cancelled":
            runner.append(job)
        elif failed and not all(SETUP_STEP.search(name) for name in failed):
            tests.append({"job": job["name"], "step": next(
                (n for n in failed if not SETUP_STEP.search(n)), failed[0]),
                "url": job.get("html_url")})
        else:
            infra.append(job)
    if tests:
        return {"kind": "flaky", "tests": tests}
    if infra or not runner:
        return {"kind": "infra"}
    return {"kind": "runner", "platforms": sorted({job_platform(j["name"]) for j in runner})}


def job_platform(name: str) -> str:
    for os_name, label in (("ubuntu", "Linux"), ("windows", "Windows"), ("macos", "macOS")):
        if os_name in name.lower():
            return label
    return name


def fetch_ci_runs(gh: GitHub, since: dt.datetime, limit: int = 6) -> list[dict]:
    """Completed CI runs since `since`, newest first; green re-runs get
    `rerun_kind`, red pushes to main get `red_kind` (see `classify_attempt`)."""
    runs = gh.pages("repos/{repo}/actions/workflows/ci.yml/runs?status=completed",
                    key="workflow_runs", limit=limit,
                    stop=lambda r: parse_time(r["created_at"]) < since)
    runs = [r for r in runs if parse_time(r["created_at"]) >= since]
    for run in runs:
        if run.get("run_attempt", 1) > 1:
            first = gh.get(f"repos/{{repo}}/actions/runs/{run['id']}/attempts/1")
            run["rerun_kind"] = classify_rerun(first.get("conclusion"), run.get("conclusion"))
            if run["rerun_kind"] is not None:
                jobs = gh.get(
                    f"repos/{{repo}}/actions/runs/{run['id']}/attempts/1/jobs?per_page=100")
                run.update(rerun_detail(jobs.get("jobs", []), first, run))
        if is_main_push(run) and run.get("conclusion") in RED:
            jobs = gh.get(f"repos/{{repo}}/actions/runs/{run['id']}/jobs?per_page=100")
            run["red_kind"] = classify_attempt(jobs.get("jobs", []))["kind"]
    return runs


RED = ("failure", "timed_out")


def is_main_push(run: dict) -> bool:
    return run.get("head_branch") == "main" and run.get("event") == "push"


def summarize_main(main: list[dict]) -> dict:
    """Main CI health. A red run whose only problem was a job that never got a
    runner says nothing about the code, so it is counted apart, like cancels."""
    green = sum(1 for r in main if r["conclusion"] == "success")
    red = [r for r in main if r["conclusion"] in RED]
    starved = sum(1 for r in red if r.get("red_kind") == "runner")
    real = len(red) - starved
    return {"runs": len(main), "green": green, "red": real, "red_no_runner": starved,
            "cancelled": len(main) - green - len(red),
            "percent": ratio(green, green + real),
            "percent_with_no_runner": ratio(green, green + len(red)),
            "last": main[0]["conclusion"] if main else None}


def rerun_detail(jobs: list[dict], first: dict, final: dict) -> dict:
    """Cause of a green re-run plus the delay it added (first red to final green)."""
    detail = classify_attempt(jobs)
    out = {"rerun_kind": detail["kind"], "rerun_tests": detail.get("tests", []),
           "rerun_platforms": detail.get("platforms", [])}
    start, end = parse_time(first.get("updated_at")), parse_time(final.get("updated_at"))
    if start and end and end > start:
        out["rerun_delay_minutes"] = round((end - start).total_seconds() / 60, 1)
    return out


def summarize_reruns(runs: list[dict]) -> dict:
    """Green re-runs split by cause: real test flakes, runner waits, other infra.

    `percent` counts only real test flakes; machines that never started and
    setup failures get their own counts so they can't pass for flaky tests."""
    flaky, infra = [], 0
    runner: dict[str, dict] = {}
    reruns = 0
    for run in runs:
        if run.get("run_attempt", 1) <= 1:
            continue
        reruns += 1
        kind = run.get("rerun_kind")
        if kind == "flaky":
            flaky.append({"url": run["html_url"], "branch": run["head_branch"],
                          "date": run["created_at"], "tests": run.get("rerun_tests", [])})
        elif kind == "runner":
            for platform in run.get("rerun_platforms") or ["unknown"]:
                entry = runner.setdefault(platform, {"platform": platform, "count": 0,
                                                     "delay_minutes": 0.0})
                entry["count"] += 1
                entry["delay_minutes"] = round(
                    entry["delay_minutes"] + run.get("rerun_delay_minutes", 0.0), 1)
        elif kind == "infra":
            infra += 1
    runner_runs = sum(1 for r in runs if r.get("run_attempt", 1) > 1
                      and r.get("rerun_kind") == "runner")
    return {"count": len(flaky), "percent": ratio(len(flaky), len(runs)),
            "runner": {"count": runner_runs, "percent": ratio(runner_runs, len(runs)),
                       "by_platform": sorted(runner.values(), key=lambda e: -e["count"])},
            "infra": {"count": infra, "percent": ratio(infra, len(runs))},
            "infra_reruns": infra + runner_runs, "reruns": reruns, "recent": flaky[:8]}


def collect_ci(gh: GitHub, now: dt.datetime) -> dict:
    # ~35 runs a day; GitHub lists at most 1,000 runs (10 pages), about 30 days now.
    runs = fetch_ci_runs(gh, now - dt.timedelta(days=WINDOW_DAYS), limit=10)
    rerun_summary = summarize_reruns(runs)
    main = [r for r in runs if is_main_push(r)]
    durations: dict[str, list[float]] = {}
    for run in main[:15]:
        jobs = gh.get(f"repos/{{repo}}/actions/runs/{run['id']}/jobs?per_page=100")["jobs"]
        for job in jobs:
            start, end = parse_time(job.get("started_at")), parse_time(job.get("completed_at"))
            if job.get("conclusion") == "success" and start and end:
                durations.setdefault(job_platform(job["name"]), []).append(
                    (end - start).total_seconds() / 60)
    first_attempt_failures = sum(1 for r in runs if r["conclusion"] != "success"
                                 and r.get("run_attempt", 1) == 1)
    try:
        together = collect_merge_overlap(gh, runs, now)
    except Exception as error:  # noqa: BLE001 - keep the other CI numbers
        together = {"ok": False, "error": str(error)[:300]}
    return {
        "window_days": WINDOW_DAYS, "runs": len(runs),
        "flaky": rerun_summary,
        "main": summarize_main(main),
        "together": together,
        "red_first_try": first_attempt_failures,
        "minutes": [{"job": k, "median": median(v), "runs": len(v)}
                    for k, v in sorted(durations.items())],
    }


# --------------------------------------- merges landing on an unseen main


def main_verdicts(gh: GitHub, runs: list[dict]) -> dict[str, str]:
    """Per main commit: green, red-test, red-other or cancelled, from every
    CI run on it (push or dispatched). Any green run makes the commit green;
    a red run counts as a test failure only if a real test step failed."""
    by_sha: dict[str, list[dict]] = {}
    for run in runs:
        if run.get("head_branch") == "main" and run.get("event") in ("push", "workflow_dispatch"):
            by_sha.setdefault(run["head_sha"], []).append(run)
    verdicts_by_sha = {}
    for sha, group in by_sha.items():
        if any(r.get("conclusion") == "success" for r in group):
            verdicts_by_sha[sha] = "green"
            continue
        reds = [r for r in group if r.get("conclusion") in RED]
        if not reds:
            verdicts_by_sha[sha] = "cancelled"
            continue
        kinds = set()
        for run in reds:
            kind = run.get("red_kind")
            if kind is None:
                jobs = gh.get(f"repos/{{repo}}/actions/runs/{run['id']}/jobs?per_page=100")
                kind = classify_attempt(jobs.get("jobs", []))["kind"]
            kinds.add(kind)
        verdicts_by_sha[sha] = "red-test" if "flaky" in kinds else "red-other"
    return verdicts_by_sha


def summarize_merge_overlap(pulls: list[dict], commits: list[dict], runs: list[dict],
                            verdicts_by_sha: dict[str, str]) -> dict:
    """How often a PR merged onto a main its own CI never saw, and how often
    main's tests then broke.

    A merge "landed on an unseen main" when another PR merged after the
    PR's last green CI run started: that run tested the PR against an older
    main. A "break" is a main commit whose tests failed right after a green
    main, where at least one merge since that green landed on an unseen main.
    Main runs that only lacked a runner, or were cancelled, are skipped."""
    ordered = sorted(commits, key=lambda c: c["commit"]["committer"]["date"])
    times = [parse_time(c["commit"]["committer"]["date"]) for c in ordered]
    position = {c["sha"]: i for i, c in enumerate(ordered)}
    green_ci: dict[str, dt.datetime] = {}
    for run in runs:
        if run.get("conclusion") == "success" and run.get("head_branch") != "main":
            start = parse_time(run.get("run_started_at") or run.get("created_at"))
            if start and (run["head_sha"] not in green_ci or start > green_ci[run["head_sha"]]):
                green_ci[run["head_sha"]] = start
    merges: dict[str, dict] = {}
    unknown = 0
    for pull in pulls:
        sha = pull.get("merge_commit_sha")
        if not pull.get("merged_at") or sha not in position:
            continue
        tested = green_ci.get((pull.get("head") or {}).get("sha"))
        if tested is None:
            unknown += 1
            continue
        index = position[sha]
        landed_since = sum(1 for k in range(index) if times[k] > tested)
        merges[sha] = {"number": pull["number"], "title": pull.get("title") or "",
                       "date": pull["merged_at"], "unseen": landed_since}
    breaks = []
    last_green, gap = None, []
    for commit in ordered:
        verdict = verdicts_by_sha.get(commit["sha"])
        gap.append(commit["sha"])
        if verdict == "green":
            last_green, gap = commit["sha"], []
        elif verdict == "red-test" and last_green is not None:
            suspects = [merges[s] for s in gap if merges.get(s, {}).get("unseen")]
            if suspects:
                breaks.append({"date": commit["commit"]["committer"]["date"],
                               "sha": commit["sha"],
                               "merges": [{"number": m["number"], "title": m["title"]}
                                          for m in suspects]})
            last_green = None  # one break per red streak
    unseen = [m for m in merges.values() if m["unseen"]]
    breaks.sort(key=lambda b: b["date"], reverse=True)
    return {"merges": len(merges), "unseen": len(unseen),
            "percent": ratio(len(unseen), len(merges)), "unknown": unknown,
            "breaks": len(breaks), "recent": breaks[:5],
            "last_break": breaks[0]["date"] if breaks else None}


def collect_merge_overlap(gh: GitHub, runs: list[dict], now: dt.datetime) -> dict:
    since = now - dt.timedelta(days=WINDOW_DAYS)
    commits = gh.pages(f"repos/{{repo}}/commits?sha=main&since={since:%Y-%m-%dT%H:%M:%SZ}", limit=10)
    pulls = gh.pages("repos/{repo}/pulls?state=closed&base=main&sort=updated&direction=desc",
                     limit=10, stop=lambda p: parse_time(p["updated_at"]) < since)
    summary = summarize_merge_overlap(pulls, commits, runs, main_verdicts(gh, runs))
    summary["window_days"] = WINDOW_DAYS
    return summary


# ------------------------------------------ reviews, stuck PRs, owner inbox

VERDICT = re.compile(r"\*\*Verdict:\*\*\s*([A-Za-z][A-Za-z ]*)")


def verdicts(comments: list[dict]) -> list[tuple[dt.datetime, str]]:
    found = []
    for comment in comments:
        match = VERDICT.search(comment.get("body") or "")
        if match and comment["user"]["login"].endswith("[bot]"):
            found.append((parse_time(comment["created_at"]), match.group(1).strip()))
    return sorted(found)


def fetch_codex_pulls(gh: GitHub, since: dt.datetime, limit: int = 4) -> list[dict]:
    """codex/* PRs opened since `since`, each with its `verdicts` list."""
    pulls = gh.pages("repos/{repo}/pulls?state=all&sort=created&direction=desc", limit=limit,
                     stop=lambda p: parse_time(p["created_at"]) < since)
    codex = [p for p in pulls if p["head"]["ref"].startswith("codex/")
             and parse_time(p["created_at"]) >= since]
    for pull in codex:
        comments = gh.pages(f"repos/{{repo}}/issues/{pull['number']}/comments", limit=2)
        pull["verdicts"] = verdicts(comments)
    return codex


def collect_reviews(gh: GitHub, now: dt.datetime) -> dict:
    codex = fetch_codex_pulls(gh, now - dt.timedelta(days=ISSUE_WINDOW_DAYS))
    first_pass, reviewed, latencies, stuck = 0, 0, [], []
    for pull in codex:
        found = pull["verdicts"]
        if found:
            reviewed += 1
            first_pass += found[0][1].lower().startswith("ready")
        ready = [t for t, v in found if v.lower().startswith("ready")]
        merged = parse_time(pull.get("merged_at"))
        if merged and ready:
            latencies.append((merged - ready[-1]).total_seconds() / 3600)
        if pull["state"] == "open" and any(l["name"] == "agent-ready" for l in pull["labels"]):
            waited = (now - ready[-1]).total_seconds() / 3600 if ready else None
            if waited is None or waited > 1:
                stuck.append({"number": pull["number"], "title": pull["title"],
                              "url": pull["html_url"],
                              "hours": round(waited, 1) if waited is not None else None})
    return {
        "first_pass": {"reviewed": reviewed, "ready_first": first_pass,
                       "percent": ratio(first_pass, reviewed)},
        "stuck": {"open": stuck, "count": len(stuck),
                  "median_ready_to_merge_hours": median(latencies),
                  "merged": len(latencies)},
    }


def collect_owner_inbox(gh: GitHub) -> dict:
    items = gh.pages("repos/{repo}/issues?labels=needs-owner&state=open", limit=2)
    return {"count": len(items), "items": [
        {"number": i["number"], "title": i["title"], "url": i["html_url"],
         "kind": "PR" if i.get("pull_request") else "issue", "since": i["created_at"]}
        for i in items]}


def collect_defects(gh: GitHub, now: dt.datetime) -> dict:
    since = now - dt.timedelta(days=ISSUE_WINDOW_DAYS)
    stamp = since.strftime("%Y-%m-%dT%H:%M:%SZ")
    bugs = [i for i in gh.pages(f"repos/{{repo}}/issues?labels=bug&state=all&since={stamp}")
            if not i.get("pull_request") and parse_time(i["created_at"]) >= since]
    pulls = gh.pages("repos/{repo}/pulls?state=closed&sort=updated&direction=desc", limit=5,
                     stop=lambda p: parse_time(p["updated_at"]) < since)
    merged = [p for p in pulls if p.get("merged_at") and parse_time(p["merged_at"]) >= since]
    return {"window_days": ISSUE_WINDOW_DAYS, "bugs": len(bugs), "merged_prs": len(merged),
            "per_10_prs": round(10 * len(bugs) / len(merged), 2) if merged else None,
            "open": [{"number": b["number"], "title": b["title"], "url": b["html_url"]}
                     for b in bugs if b["state"] == "open"][:8]}


# ---------------------------------------------------------------- AI spend


PROVIDERS = ("anthropic", "openai", "google")
ROLES = {  # (provider, role): label shown on the dashboard
    ("openai", "implement"): "Codex: implement an issue",
    ("openai", "fix"): "Codex: fix a PR after review",
    ("google", "fix"): "Gemini: fix a PR (fallback)",
    ("openai", "audit"): "Auditor: independent audit (OpenAI)",
    ("google", "audit"): "Auditor: independent audit (Gemini)",
    ("anthropic", "review"): "Claude: first PR review",
    ("anthropic", "recheck"): "Claude: re-check after fixes",
    ("anthropic", "scope"): "Claude: answer a Codex question",
    ("anthropic", "architect"): "Claude: architect requests",
}
TOKENS_RE = re.compile(r"Codex tokens used: ([\d,]+)")


def classify_agent_comment(comment: dict) -> tuple[str, str] | None:
    """(provider, role) of an agent run's result comment, else None."""
    login = (comment.get("user") or {}).get("login", "")
    body = (comment.get("body") or "").lstrip()
    if (comment.get("author_association") == "OWNER" and "@claude" in body
            and "@claude review" not in body):
        return ("anthropic", "architect")  # the owner's request starts the run
    if login != "github-actions[bot]":
        return None
    marker = auditor_marker(body)
    if marker and marker[0] == "audit":  # the guest provider's audit
        provider = {"openai": "openai", "gemini": "google"}.get(marker[1].get("provider"))
        return (provider, "audit") if provider else None
    if body.startswith("**Verdict:**"):
        return ("anthropic", "review")
    if body.startswith("**Re-check"):
        return ("anthropic", "recheck")
    if body.startswith("**Architect:"):
        return ("anthropic", "scope")
    head = body.split("\n", 1)[0]
    if "**Gemini" in head:
        return ("google", "fix")
    if re.search(r"\*\*Codex\*\* (opened|pushed|stopped|did not|run failed|finished)", head):
        return ("openai", "fix" if comment.get("_on_pr") else "implement")
    return None


def summarize_agent_runs(comments: list[dict]) -> dict[tuple[str, str], dict]:
    roles: dict[tuple[str, str], dict] = {}
    for comment in comments:
        kind = classify_agent_comment(comment)
        if not kind:
            continue
        roles.setdefault(kind, {"runs": 0, "tokens": 0})["runs"] += 1
        if kind[1] == "audit":  # the audit records its own tokens in its marker
            marker = auditor_marker((comment.get("body") or "").lstrip())
            tokens = marker[1].get("tokens") if marker else None
            if type(tokens) is int and tokens >= 0:
                roles[kind]["tokens"] += tokens
            continue
        found = TOKENS_RE.search(comment.get("body") or "")
        if found:  # Codex tokens, even on a Gemini reply after Codex failed
            codex = ("openai", "fix" if comment.get("_on_pr") else "implement")
            roles.setdefault(codex, {"runs": 0, "tokens": 0})["tokens"] += int(found.group(1).replace(",", ""))
    return roles


def fetch_agent_comments(gh: GitHub, since: dt.datetime) -> list[dict]:
    comments = gh.pages("repos/{repo}/issues/comments?sort=created&direction=asc"
                        f"&since={since.strftime('%Y-%m-%dT%H:%M:%SZ')}", limit=300)
    comments = [c for c in comments if parse_time(c["created_at"]) >= since]
    for comment in comments:  # PR comments link to /pull/N, issue comments to /issues/N
        comment["_on_pr"] = "/pull/" in (comment.get("html_url") or "")
    return comments


def fetch_audit_issues(gh: GitHub, since: dt.datetime) -> list[dict]:
    """Manual repository audits, which are posted as issues instead of PR comments."""
    issues = gh.pages("repos/{repo}/issues?state=all&labels=second-opinion"
                      f"&since={since.strftime('%Y-%m-%dT%H:%M:%SZ')}")
    return [i for i in issues if "pull_request" not in i and parse_time(i["created_at"]) >= since]


def auditor_marker(body: str) -> tuple[str, dict] | None:
    match = re.match(r"<!-- second-opinion-(audit|dispositions) (.*) -->", body)
    if not match:
        return None
    try:
        record = json.loads(match[2])
    except (ValueError, RecursionError):
        return None
    return (match[1], record) if isinstance(record, dict) else None


def collect_auditor(gh: GitHub, now: dt.datetime) -> dict:
    since = now - dt.timedelta(days=ISSUE_WINDOW_DAYS)
    comments = fetch_agent_comments(gh, since)
    comments.extend(fetch_audit_issues(gh, since))
    audits = {}
    answers = {}
    for comment in sorted(comments, key=lambda c: (c["created_at"], c.get("id", 0))):
        # Only the workflow and the owner can publish or revise audit results.
        if ((comment.get("user") or {}).get("login") != "github-actions[bot]"
                and comment.get("author_association") != "OWNER"):
            continue
        marker = auditor_marker(comment.get("body") or "")
        if not marker:
            continue
        kind, data = marker
        if kind == "audit":
            url = comment["html_url"]
            if data.get("result") in ("evaluated", "not_evaluated"):
                tokens = data.get("tokens")
                audits[url] = {"url": url, "result": data["result"], "commit": str(data.get("commit") or ""),
                               "tokens": tokens if type(tokens) is int and tokens >= 0 else None,
                               "date": comment.get("created_at"), "number": audit_target(url),
                               "title": comment.get("title")}
        else:
            url = data.get("audit")
            findings = data.get("findings")
            if isinstance(url, str) and url in audits and isinstance(findings, list):
                answers.setdefault(url, []).append(findings)

    titles: dict[int, str] = {}
    for audit in audits.values():
        number = audit["number"]
        if audit["title"] or number is None:
            continue
        if number not in titles:
            try:
                title = gh.get(f"repos/{{repo}}/issues/{number}").get("title")
                titles[number] = title if isinstance(title, str) else ""
            except RuntimeError:
                titles[number] = ""
        audit["title"] = titles[number]
    summary = summarize_findings(answers, audits)
    for audit in audits.values():
        audit["findings"] = sum(1 for f in summary["findings"] if f["audit"] == audit["url"])
    ordered = sorted(audits.values(), key=lambda a: a.get("date") or "", reverse=True)
    return {"window_days": ISSUE_WINDOW_DAYS, "audits": ordered,
            "evaluated": sum(a["result"] == "evaluated" for a in audits.values()),
            "not_evaluated": sum(a["result"] == "not_evaluated" for a in audits.values()),
            **summary}


def audit_target(url: str) -> int | None:
    """The PR or issue number an audit comment belongs to."""
    match = re.search(r"/(?:pull|issues)/(\d+)", url or "")
    return int(match[1]) if match else None


def finding_text(finding: dict, limit: int = 220) -> str:
    """A plain one-line summary of a finding, cut at a word boundary."""
    text = " ".join(str(finding.get("summary") or "").split())
    if len(text) <= limit:
        return text
    return text[:limit].rsplit(" ", 1)[0] + "…"


def summarize_findings(answers: dict, audits: dict | None = None) -> dict:
    severity = dict.fromkeys(("high", "medium", "low"), 0)
    novelty = dict.fromkeys(("new_valid", "new_invalid", "already_known", "unclear"), 0)
    dispositions = dict.fromkeys(("accepted", "resolved", "declined", "deferred"), 0)
    unfiled = held = 0
    new_valid = []
    listed = []
    for url, markers in answers.items():
        audit = (audits or {}).get(url, {})
        # Follow-ups can revise a single finding without repeating the others.
        first = {}
        latest = {}
        for index, findings in enumerate(markers):
            for finding in findings:
                if not isinstance(finding, dict) or not isinstance(finding.get("id"), str):
                    continue
                key = finding["id"]
                if index == 0:
                    first[key] = finding
                if isinstance(finding.get("disposition"), str) and finding["disposition"] in dispositions:
                    latest[key] = finding
        for key, original in first.items():
            level, category = original.get("severity"), original.get("novelty")
            if isinstance(level, str) and level in severity:
                severity[level] += 1
            if isinstance(category, str) and category in novelty:
                novelty[category] += 1
            if category == "new_valid":
                new_valid.append({"id": key, "audit": url})
            finding = latest.get(key, {})
            disposition, issue = finding.get("disposition"), finding.get("issue")
            if disposition:
                dispositions[disposition] += 1
            owner = disposition == "deferred" and finding.get("owner") is True
            held += owner
            if disposition == "deferred" and not owner and not (type(issue) is int and issue > 0):
                unfiled += 1
            listed.append({
                "id": key, "audit": url, "number": audit.get("number", audit_target(url)),
                "title": audit.get("title") or "", "date": audit.get("date"),
                "severity": level if level in severity else None,
                "disposition": disposition or None,
                "issue": issue if type(issue) is int and issue > 0 else None,
                "owner": owner,
                "summary": finding_text(finding) or finding_text(original)})
    rank = {"high": 0, "medium": 1, "low": 2}
    listed.sort(key=lambda f: rank.get(f["severity"] or "", 3))  # high first within an audit
    listed.sort(key=lambda f: f["date"] or "", reverse=True)  # newest audit first (stable)
    return {"severity": severity, "novelty": novelty, "dispositions": dispositions,
            "deferred_unfiled": unfiled, "owner_held": held, "new_valid": new_valid, "findings": listed}


def openai_costs(key: str, since: dt.datetime) -> list[dict]:
    """Daily buckets from the organization Costs API, split by line item (model)."""
    url = ("https://api.openai.com/v1/organization/costs?bucket_width=1d&limit=31&group_by=line_item"
           f"&start_time={int(since.timestamp())}")
    request = urllib.request.Request(url, headers={"Authorization": f"Bearer {key}"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response).get("data", [])


def line_items(buckets: list[dict]) -> list[dict]:
    totals: dict[str, float] = {}
    for bucket in buckets:
        for result in bucket.get("results", []):
            name = result.get("line_item") or "other"
            totals[name] = totals.get(name, 0) + float((result.get("amount") or {}).get("value") or 0)
    return [{"item": k, "usd": round(v, 2)} for k, v in sorted(totals.items(), key=lambda kv: -kv[1])]


def flat_fee(name: str) -> float | None:
    raw = os.environ.get(name, "").strip().lstrip("$")
    try:
        return float(raw) if raw else None
    except ValueError:
        return None


COSTS_FILE = ROOT / "docs" / "AI_COSTS.md"
PLAN_RE = re.compile(r"^[-*]\s+Monthly:\s*\$?(\d+(?:\.\d+)?)", re.M)


USAGE_RE = re.compile(r"^[-*]\s+Credits used:\s*\$?(\d+(?:\.\d+)?)(?:\s+as of\s+(\d{4}-\d{2}-\d{2}))?", re.M)
USAGE_STALE_DAYS = 7


def credits_used(text: str, today: dt.date) -> dict | None:
    """Anthropic credits used this month, copied from the usage page:
    "- Credits used: $63.36 as of 2026-12-21". Stale after a week."""
    found = USAGE_RE.search(text or "")
    if not found:
        return None
    usage: dict = {"usd": float(found.group(1)), "as_of": found.group(2)}
    if found.group(2):
        try:
            age = (today - dt.date.fromisoformat(found.group(2))).days
        except ValueError:
            age = None
        usage["age_days"] = age
        usage["stale"] = age is not None and (age > USAGE_STALE_DAYS or found.group(2)[:7] != today.isoformat()[:7])
    return usage


def plan_price(text: str) -> float | None:
    """The Claude plan's monthly price from docs/AI_COSTS.md ("- Monthly: $21.52")."""
    found = PLAN_RE.search(text or "")
    return float(found.group(1)) if found else None


def parse_topups(text: str) -> dict:
    """One-off credit purchases from the list items of docs/AI_COSTS.md.

    Each item is a date and an amount, e.g. "- 2026-12-20 $100". A month
    alone ("- 2026-11 $40") means the day isn't known: it counts from the 1st
    and is marked approximate. Unreadable items are reported, not dropped."""
    items, bad = [], []
    for line in (text or "").splitlines():
        line = line.strip()
        if not line.startswith(("- ", "* ")):
            continue
        entry = line[2:].strip()
        if entry.startswith(("Monthly:", "Credits used:")):
            continue  # read by plan_price() and credits_used()
        found = re.match(r"(\d{4}-\d{2})(-\d{2})?\s+\$?(\d+(?:\.\d+)?)\b", entry)
        day = None
        if found:
            try:
                day = dt.date.fromisoformat(found.group(1) + (found.group(2) or "-01"))
            except ValueError:
                day = None
        if day is None:
            bad.append(entry)
            continue
        note = entry[found.end():].strip(" -—:")
        items.append({"date": day.isoformat(), "usd": round(float(found.group(3)), 2),
                      "approximate": found.group(2) is None, "note": note})
    items.sort(key=lambda i: i["date"])
    return {"items": items, "bad": bad}


def topup_summary(topups: dict, since: dt.date) -> dict:
    recent = [i for i in topups["items"] if i["date"] >= since.isoformat()]
    return {"usd_30d": round(sum(i["usd"] for i in recent), 2),
            "usd_all": round(sum(i["usd"] for i in topups["items"]), 2),
            "count_all": len(topups["items"]), "recent": recent, "bad": topups["bad"]}


def build_spend(roles: dict, openai_buckets: list[dict] | None, closed: int | None,
                anthropic_monthly: float | None, google_monthly: float | None,
                anthropic_topups: dict | None = None, anthropic_usage: dict | None = None) -> dict:
    """Spend per provider over the 30-day window, and per agent role.

    OpenAI is metered: real dollars from the Costs API, shared out to Codex roles
    by token count. Anthropic (Claude subscription) and Google (Gemini free tier)
    are flat, so their roles show runs, not dollars."""
    daily = daily_costs(openai_buckets) if openai_buckets is not None else None
    openai_usd = round(sum(d["usd"] for d in daily), 2) if daily is not None else None
    tokens = sum(r["tokens"] for (p, _), r in roles.items() if p == "openai")
    rows = []
    for (provider, role), label in ROLES.items():
        row = roles.get((provider, role), {"runs": 0, "tokens": 0})
        usd = None
        if provider == "openai" and openai_usd is not None and tokens:
            usd = round(openai_usd * row["tokens"] / tokens, 2)
        rows.append({"provider": provider, "role": role, "label": label, "runs": row["runs"],
                     "tokens": row["tokens"] or None, "usd": usd})
    providers = {
        "openai": {"billing": "metered", "usd": openai_usd, "connected": daily is not None,
                   "line_items": line_items(openai_buckets) if openai_buckets is not None else []},
        "anthropic": {"billing": "subscription", "usd": anthropic_monthly,
                      "plan_usd": anthropic_monthly, "topups": anthropic_topups},
        "google": {"billing": "free tier", "usd": google_monthly if google_monthly is not None else 0.0},
    }
    # Credits used (from the usage page) beat credits bought, when given.
    if anthropic_usage:
        credits = anthropic_usage["usd"]
        providers["anthropic"]["usage"] = anthropic_usage
        providers["anthropic"]["credits_basis"] = "used this month"
    else:
        credits = (anthropic_topups or {}).get("usd_30d") or 0.0
        providers["anthropic"]["credits_basis"] = "bought in 30 days"
    if credits:
        plan = anthropic_monthly or 0.0
        providers["anthropic"]["usd"] = round(plan + credits, 2) if anthropic_monthly is not None else None
        providers["anthropic"]["credits_usd"] = credits
    for name, info in providers.items():
        info["runs"] = sum(r["runs"] for r in rows if r["provider"] == name)
    complete = all(p["usd"] is not None for p in providers.values())
    paid = [providers[n]["usd"] for n in ("openai", "anthropic") if providers[n]["usd"] is not None]
    total = round(sum(paid) + providers["google"]["usd"], 2) if paid else None
    return {
        "window_days": WINDOW_DAYS, "issues_closed": closed, "configured": daily is not None,
        "providers": providers, "roles": rows, "daily": daily or [], "complete": complete,
        "usd_30d": total, "usd_7d": round(sum(d["usd"] for d in (daily or [])[-7:]), 2) if daily else None,
        "usd_per_issue": round(total / closed, 2) if complete and total is not None and closed else None,
        "openai_tokens": tokens,
    }


PRICE_STALE_DAYS = 182


def track_prices(archive: dict, prices: dict[str, float | None], today: dt.date) -> dict:
    """Remembers the first day each flat price was seen, so nobody has to record it.

    A new value restarts the clock; a removed one drops out."""
    tracked = {}
    for name, usd in prices.items():
        if usd is None:
            continue
        seen = archive.get(name) or {}
        tracked[name] = seen if seen.get("usd") == usd else {"usd": usd, "since": today.isoformat()}
    return tracked


def price_status(tracked: dict, name: str, today: dt.date) -> dict:
    entry = tracked.get(name)
    if not entry:
        return {}
    age = (today - dt.date.fromisoformat(entry["since"])).days
    return {"price_since": entry["since"], "price_age_days": age, "price_stale": age > PRICE_STALE_DAYS}


def collect_spend(gh: GitHub, issues: dict, now: dt.datetime, out: Path | None = None) -> dict:
    """AI spend by provider (Anthropic, OpenAI, Google) and agent role, last 30 days."""
    since = now - dt.timedelta(days=WINDOW_DAYS)
    roles = summarize_agent_runs(fetch_agent_comments(gh, since) + fetch_audit_issues(gh, since))
    key = os.environ.get("OPENAI_ADMIN_KEY")
    buckets = openai_costs(key, since) if key else None
    closed = (issues.get("cycle") or {}).get("closed") if isinstance(issues, dict) else None
    text = COSTS_FILE.read_text(encoding="utf-8") if COSTS_FILE.exists() else ""
    plan = plan_price(text)
    prices = {"anthropic": plan if plan is not None else flat_fee("ANTHROPIC_MONTHLY_USD"),
              "google": flat_fee("GOOGLE_MONTHLY_USD")}
    topups = topup_summary(parse_topups(text), since.date())
    result = build_spend(roles, buckets, closed, prices["anthropic"], prices["google"], topups,
                         credits_used(text, now.date()))
    if out is not None:
        path = out / "prices.json"
        archive = json.loads(path.read_text()) if path.exists() else {}
        tracked = track_prices(archive, prices, now.date())
        out.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(tracked, indent=1) + "\n")
        for name in prices:
            result["providers"][name].update(price_status(tracked, name, now.date()))
    return result


def daily_costs(buckets: list[dict]) -> list[dict]:
    daily = []
    for bucket in buckets:
        amount = sum(float((r.get("amount") or {}).get("value") or 0)
                     for r in bucket.get("results", []))
        day = dt.datetime.fromtimestamp(bucket["start_time"], dt.timezone.utc).date()
        daily.append({"date": day.isoformat(), "usd": round(amount, 2)})
    return daily


# ------------------------------------------------------------ dependencies


def run_tool(command: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(command, cwd=ROOT, capture_output=True, text=True, check=False)


def parse_cargo_update(stderr: str) -> dict:
    """`cargo update --dry-run --verbose`: semver-compatible updates and crates
    held back by a major version ("Unchanged x v1 (available: v2)")."""
    updates, behind = [], []
    for line in stderr.splitlines():
        line = line.strip()
        if line.startswith("Updating ") and " -> " in line:
            updates.append(line.removeprefix("Updating ").strip())
        elif line.startswith("Unchanged ") and "(available:" in line:
            behind.append(line.removeprefix("Unchanged ").strip())
    return {"updates": updates, "behind": behind}


def collect_dependencies(gh: GitHub) -> dict:
    result: dict = {}
    audit = run_tool(["cargo", "audit", "--json"])
    if audit.stdout.strip().startswith("{"):
        report = json.loads(audit.stdout)
        vulns = report.get("vulnerabilities", {}).get("list", [])
        warnings = report.get("warnings", {})
        result["advisories"] = {
            "vulnerabilities": len(vulns),
            "warnings": sum(len(v) for v in warnings.values()),
            "items": [{"id": v["advisory"]["id"], "crate": v["package"]["name"],
                       "title": v["advisory"]["title"]} for v in vulns][:8]}
    else:
        result["advisories"] = {"error": (audit.stderr or "cargo audit not installed")[-200:]}
    update = run_tool(["cargo", "update", "--dry-run", "--verbose"])
    if update.returncode == 0:
        parsed = parse_cargo_update(update.stderr)
        result["updates"] = {"count": len(parsed["updates"]), "items": parsed["updates"][:12],
                             "behind_major": len(parsed["behind"]),
                             "behind_items": parsed["behind"][:12]}
    else:
        result["updates"] = {"error": update.stderr[-200:]}
    try:
        alerts = gh.pages("repos/{repo}/code-scanning/alerts?state=open", limit=3)
        result["code_scanning"] = summarize_scan_alerts(alerts)
    except Exception as error:  # noqa: BLE001
        result["code_scanning"] = {"error": str(error)[:200]}
    return result


def summarize_scan_alerts(alerts: list[dict]) -> dict:
    """Open CodeQL alerts by severity only. The page is public, so it never
    names an open alert, its rule, file or line (owner, 2026-12-22)."""
    severities: dict[str, int] = {}
    for alert in alerts:
        rule = alert.get("rule") or {}
        level = rule.get("security_severity_level") or rule.get("severity") or "unknown"
        severities[level] = severities.get(level, 0) + 1
    return {"open": len(alerts), "by_severity": severities}


# ------------------------------------------------------ traffic, interest


def merge_traffic(archive: dict, views: dict, clones: dict) -> dict:
    """Keeps every day GitHub reported; GitHub itself forgets after 14 days."""
    days = {d["date"]: d for d in archive.get("days", [])}
    for kind, data in (("views", views), ("clones", clones)):
        for entry in data.get(kind, []):
            date = entry["timestamp"][:10]
            day = days.setdefault(date, {"date": date})
            day[kind] = entry["count"]
            day[f"{kind}_unique"] = entry["uniques"]
    return {"days": [days[d] for d in sorted(days)]}


def collect_traffic(gh: GitHub, out: Path, now: dt.datetime) -> dict:
    repo = gh.get("repos/{repo}")
    since = (now - dt.timedelta(days=ISSUE_WINDOW_DAYS)).date().isoformat()
    owner = gh.repo.split("/")[0]
    outside = sum(gh.get("search/issues?q=" + urllib.parse.quote(
        f"repo:{gh.repo} is:{kind} created:>={since} -author:{owner} "
        "-author:app/github-actions -author:app/chatgpt-codex-connector -author:app/claude")
    ).get("total_count", 0) for kind in ("issue", "pull-request"))
    result = {"stars": repo.get("stargazers_count"), "forks": repo.get("forks_count"),
              "watchers": repo.get("subscribers_count"), "outside_issues_prs": outside}
    token = os.environ.get("HEALTH_TRAFFIC_TOKEN")
    if not token:
        return {**result, "configured": False}
    reader = GitHub(gh.repo, token)
    views = reader.get("repos/{repo}/traffic/views")
    clones = reader.get("repos/{repo}/traffic/clones")
    path = out / "traffic.json"
    archive = json.loads(path.read_text()) if path.exists() else {}
    archive = merge_traffic(archive, views, clones)
    out.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(archive, indent=1) + "\n")
    last30 = [d for d in archive["days"]
              if d["date"] >= (now - dt.timedelta(days=WINDOW_DAYS)).date().isoformat()]
    return {**result, "configured": True,
            "views_14d": views.get("count"), "visitors_14d": views.get("uniques"),
            "clones_14d": clones.get("count"), "cloners_14d": clones.get("uniques"),
            "views_30d": sum(d.get("views", 0) for d in last30),
            "days_archived": len(archive["days"]),
            "daily": archive["days"][-WINDOW_DAYS:],
            "referrers": reader.get("repos/{repo}/traffic/popular/referrers")[:6],
            "paths": [{"path": p["path"], "count": p["count"], "uniques": p["uniques"]}
                      for p in reader.get("repos/{repo}/traffic/popular/paths")[:6]]}


# ------------------------------------------------------------------ output


def headline(report: dict) -> dict:
    """The few numbers kept per day for the trend lines."""
    m = report["metrics"]

    def pick(name, *path):
        value = m.get(name, {})
        for key in path:
            value = value.get(key) if isinstance(value, dict) else None
        return value

    return {
        "date": report["generated"][:10],
        "coverage": pick("coverage", "percent"),
        "tests": pick("test_types", "total"),
        "mutation_score": pick("mutants", "score"),
        "parity": pick("parity", "percent"),
        "issues_clean": pick("issues", "quality", "percent_clean"),
        "cycle_median_hours": pick("issues", "cycle", "median_hours"),
        "flaky_percent": pick("ci", "flaky", "percent"),
        "runner_wait_percent": pick("ci", "flaky", "runner", "percent"),
        "main_green": pick("ci", "main", "percent"),
        "first_pass": pick("reviews", "first_pass", "percent"),
        "owner_inbox": pick("owner", "count"),
        "spend_7d": pick("spend", "usd_7d"),
        "visitors_14d": pick("traffic", "visitors_14d"),
        "merged_week": (pick("throughput", "weeks") or [{}])[-1].get("merged"),
        "stars": pick("traffic", "stars"),
    }


def merge_history(history: list[dict], point: dict) -> list[dict]:
    kept = [h for h in history if h.get("date") != point["date"]]
    return (kept + [point])[-HISTORY_LIMIT:]


def fill_history(history: list[dict], points: list[dict]) -> list[dict]:
    """Adds rebuilt points without overwriting a value that was measured."""
    by_date = {h["date"]: dict(h) for h in history}
    for point in points:
        current = by_date.setdefault(point["date"], {"date": point["date"]})
        for key, value in point.items():
            if current.get(key) is None:
                current[key] = value
    return [by_date[d] for d in sorted(by_date)][-HISTORY_LIMIT:]


def collect(out: Path) -> dict:
    gh = GitHub()
    now = dt.datetime.now(dt.timezone.utc)
    sha = run_tool(["git", "rev-parse", "--short", "HEAD"]).stdout.strip()
    try:  # every codex-task issue since the project began, shared by two metrics
        created = parse_time(gh.get("repos/{repo}")["created_at"])
        stories = fetch_issue_stories(gh, created)
    except Exception as error:  # noqa: BLE001 - both metrics then report their own failure
        print(f"health: issue history unavailable: {error}", file=sys.stderr)
        stories = None
    metrics = {
        "coverage": guarded("coverage", collect_coverage, gh),
        "test_types": guarded("test types", collect_test_types, gh),
        "mutants": guarded("mutants", collect_mutants, out),
        "speed": guarded("speed", collect_speed, out),
        "parity": guarded("parity", collect_parity, gh),
        "issues": guarded("issues", collect_issues, gh, now, stories),
        "ci": guarded("ci", collect_ci, gh, now),
        "reviews": guarded("reviews", collect_reviews, gh, now),
        "auditor": guarded("auditor", collect_auditor, gh, now),
        "owner": guarded("owner inbox", collect_owner_inbox, gh),
        "defects": guarded("defects", collect_defects, gh, now),
        "dependencies": guarded("dependencies", collect_dependencies, gh),
        "traffic": guarded("traffic", collect_traffic, gh, out, now),
    }
    metrics["spend"] = guarded("spend", collect_spend, gh, metrics["issues"], now, out)
    metrics["throughput"] = guarded("throughput", collect_throughput, gh, now, stories)
    report = {"generated": now.isoformat(timespec="seconds"), "repo": REPO, "sha": sha,
              "metrics": metrics}
    out.mkdir(parents=True, exist_ok=True)
    history_path = out / "history.json"
    history = json.loads(history_path.read_text()) if history_path.exists() else []
    history = merge_history(history, headline(report))
    (out / "health.json").write_text(json.dumps(report, indent=1) + "\n")
    history_path.write_text(json.dumps(history, indent=1) + "\n")
    shutil.copyfile(DASHBOARD, out / "index.html")
    shutil.copyfile(DASHBOARD.with_name("health_history.html"), out / "history.html")
    (out / ".nojekyll").write_text("")
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    collect_cmd = sub.add_parser("collect", help="gather every metric into OUT")
    collect_cmd.add_argument("--out", type=Path, required=True)
    agents_cmd = sub.add_parser("agents", help="write OUT/agents.json (live Codex work)")
    agents_cmd.add_argument("--out", type=Path, required=True)
    backfill_cmd = sub.add_parser("backfill", help="rebuild past days of OUT/history.json")
    backfill_cmd.add_argument("--out", type=Path, required=True)
    backfill_cmd.add_argument("--days", type=int, default=60)
    mutants_cmd = sub.add_parser("mutants", help="sum cargo-mutants shards into OUT/mutants.json")
    mutants_cmd.add_argument("--out", type=Path, required=True)
    mutants_cmd.add_argument("--sha", default="")
    mutants_cmd.add_argument("--expected", type=int, default=0, help="shards the run started")
    mutants_cmd.add_argument("outcomes", type=Path, nargs="+")
    speed_cmd = sub.add_parser("speed", help="append a tool_profile --json result to OUT/speed.json")
    speed_cmd.add_argument("--out", type=Path, required=True)
    speed_cmd.add_argument("result", type=Path)
    args = parser.parse_args(argv)
    if args.command == "collect":
        report = collect(args.out)
        failed = [k for k, v in report["metrics"].items() if not v.get("ok")]
        print(f"health: wrote {args.out}; unavailable: {', '.join(failed) or 'none'}")
        return 0
    if args.command == "agents":
        import health_agents  # noqa: PLC0415 - only this command needs it

        view = health_agents.collect_agents(GitHub(), dt.datetime.now(dt.timezone.utc))
        args.out.mkdir(parents=True, exist_ok=True)
        (args.out / "agents.json").write_text(json.dumps(view, indent=1) + "\n")
        shutil.copyfile(Path(__file__).resolve().parent / "health_agents.html",
                        args.out / "agents.html")
        print(f"health: {view['active']} active, {view['agents_working']} agents working")
        import health_schedule  # noqa: PLC0415 - only this command needs it

        try:
            schedule = health_schedule.collect_schedule(GitHub(), dt.datetime.now(dt.timezone.utc))
            (args.out / "schedule.json").write_text(json.dumps(schedule, indent=1) + "\n")
        except Exception as error:  # noqa: BLE001 - the Agents page must still publish
            print(f"health: schedule unavailable: {error}", file=sys.stderr)
        shutil.copyfile(Path(__file__).resolve().parent / "health_schedule.html",
                        args.out / "schedule.html")
        return 0
    if args.command == "speed":
        path = args.out / "speed.json"
        trend = json.loads(path.read_text()) if path.exists() else []
        today = dt.datetime.now(dt.timezone.utc).date()
        trend = append_speed(trend, json.loads(args.result.read_text()), today)
        args.out.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(trend, indent=1) + "\n")
        summary = summarize_speed(trend)
        print(f"Speed trend: {len(trend)} nights, {summary['slower']} workload(s) flagged slower")
        for row in summary["rows"]:
            mark = " (slower)" if row["slower"] else ""
            print(f"- {row['label']}: {row['p50']} ms{mark}")
        return 0
    if args.command == "backfill":
        import health_backfill  # noqa: PLC0415 - only this command needs it

        points = health_backfill.backfill(args.days)
        history_path = args.out / "history.json"
        history = json.loads(history_path.read_text()) if history_path.exists() else []
        args.out.mkdir(parents=True, exist_ok=True)
        history_path.write_text(json.dumps(fill_history(history, points), indent=1) + "\n")
        print(f"health: backfilled {health_backfill.summary(points)}")
        return 0
    files = [json.loads(p.read_text()) for p in args.outcomes if p.exists()]
    if not files:
        print("health: no mutants outcomes found", file=sys.stderr)
        return 1
    summary = {**summarize_mutants(files), "shards": len(files),
               "expected_shards": max(args.expected, len(files)), "sha": args.sha,
               "date": dt.datetime.now(dt.timezone.utc).date().isoformat(),
               "packages": ["hoshi-core", "hoshi-controller"]}
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "mutants.json").write_text(json.dumps(summary, indent=1) + "\n")
    print(f"health: mutation score {summary['score']}% over {len(files)} shard(s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
