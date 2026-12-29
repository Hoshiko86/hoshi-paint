"""Schedule page data: every recurring job, when it runs, and who does what.

`python3 scripts/health.py agents` writes `schedule.json` next to
`agents.json`, so the page's "last run" column is as fresh as the Agents page.
The jobs and roles are listed here by hand; `test_health` checks every GitHub
cron below against the workflow files, so a schedule change that forgets this
list fails the tests.

Public page: the owner is "Owner", and private jobs are left out on purpose.
"""

from __future__ import annotations

import base64
import datetime as dt
import json
from zoneinfo import ZoneInfo

CENTRAL = ZoneInfo("America/Chicago")
UTC = dt.timezone.utc

# kind "github": a workflow's `schedule:` cron (UTC), with the workflow file
# whose runs give "last run". kind "claude": a Claude scheduled task, cron in
# the zone given (these run outside GitHub, so there is no last run to read).
JOBS = [
    {"id": "health", "name": "Dashboard refresh", "kind": "github",
     "workflow": "health.yml", "cron": "40 * * * *", "tz": "UTC",
     "owner": "GitHub Actions (script)",
     "what": "Recomputes every number on the health dashboard and the History page."},
    {"id": "mutants", "name": "Mutation testing", "kind": "github",
     "workflow": "mutants.yml", "cron": "0 2 * * 0", "tz": "UTC", "from_mutants": True,
     "owner": "GitHub Actions (script)",
     "what": "Mutates core and controller code to check the tests catch it (test strength). 20 parts, 10 at a time, so other work keeps its runners."},
    {"id": "agents", "name": "Agents page and this page", "kind": "github",
     "workflow": "agents.yml", "cron": "*/15 * * * *", "tz": "UTC",
     "owner": "GitHub Actions (script)",
     "what": "Refreshes the live Codex view. Also runs whenever an agent or CI run starts or ends."},
    {"id": "dispatch", "name": "Codex queue", "kind": "github",
     "workflow": "codex-dispatch.yml", "cron": "*/15 * * * *", "tz": "UTC",
     "owner": "Dispatcher (script)",
     "what": "Starts the next queued Codex task when a slot is free. Also runs after every merge and Codex run."},
    {"id": "codeql", "name": "Security code scan", "kind": "github",
     "workflow": "codeql.yml", "cron": "17 6 * * 1", "tz": "UTC", "event": "schedule",
     "owner": "GitHub code scanning",
     "what": "Full weekly CodeQL scan of main. Pull requests are scanned as they open."},
    {"id": "speed", "name": "Speed trend", "kind": "github",
     "workflow": "speed.yml", "cron": "30 8 * * *", "tz": "UTC",
     "owner": "GitHub Actions (script)",
     "what": "Times the most used tools in a release build and adds the night to the dashboard's Speed card. Advisory, not a merge gate."},
    {"id": "parity", "name": "Paint.NET parity update", "kind": "claude",
     "cron": "37 17 * * *", "tz": "America/Chicago", "owner": "Claude",
     "what": "Updates docs/PARITY.md from the day's feature merges and merges that PR when it touches only that file."},
    {"id": "dash-watch", "name": "Dashboard watchdog", "kind": "claude",
     "cron": "5 * * * *", "tz": "UTC", "owner": "Claude",
     "what": "Restarts the dashboard refresh or the Agents page if GitHub skipped their schedule."},
    {"id": "queue-watch", "name": "Codex queue watchdog", "kind": "claude",
     "cron": "39 * * * *", "tz": "UTC", "owner": "Claude",
     "what": "Restarts the Codex queue if it stalls and re-runs CI that never got a Mac."},
]

# Work that runs on events, not on a clock.
ON_EVENTS = [
    {"name": "First review of a PR", "owner": "Claude (reviewer)",
     "when": "A PR opens or leaves draft, or the owner or Codex comments @claude review."},
    {"name": "Fix rounds", "owner": "Codex, Gemini as fallback",
     "when": "A review asks for in-scope fixes; at most three rounds, each re-checked by Claude."},
    {"name": "Independent audit", "owner": "OpenAI or Gemini (auditor)",
     "when": "A PR touches ADRs, workflows, or the saving, history or memory code."},
    {"name": "Auto-merge", "owner": "GitHub Actions (script)",
     "when": "A codex/* PR is reviewed ready and every check, including macOS and code scanning, is green."},
    {"name": "Implement an issue", "owner": "Codex (implementer)",
     "when": "The dispatcher or the owner comments /codex-implement on a queued issue."},
    {"name": "CI", "owner": "GitHub Actions",
     "when": "Every push to a PR and to main, on Linux, Windows and macOS."},
]

ROLES = [
    {"role": "Owner", "who": "Owner", "does":
     "Sets direction (Paint.NET 5.2 parity, then iPad), makes the decisions, and merges anything that isn't auto-merged."},
    {"role": "Coordinator", "who": "Claude", "does":
     "Talks with the owner, splits asks into threads, keeps the notes and the Claude scheduled tasks."},
    {"role": "Architect", "who": "Claude", "does":
     "Owns the design and ADRs, writes the Codex task issues, and answers Codex's scope questions."},
    {"role": "Reviewer", "who": "Claude", "does":
     "Reviews every PR against the checklist and gives a verdict: ready, fixes, or needs the owner."},
    {"role": "Implementer", "who": "Codex", "does":
     "Implements one task issue in exactly its listed files and opens a codex/N PR."},
    {"role": "Fixer", "who": "Codex, then Gemini", "does":
     "Pushes the in-scope fixes a review asks for."},
    {"role": "Independent auditor", "who": "OpenAI or Gemini", "does":
     "Gives an advisory second opinion on guarded PRs; Claude answers every finding."},
    {"role": "Dispatcher", "who": "Script", "does":
     "Starts queued Codex tasks, never two at once whose files overlap."},
    {"role": "Dashboard", "who": "Script", "does":
     "Publishes these pages from GitHub data; no AI involved."},
]


def _field(spec: str, lo: int, hi: int) -> set[int]:
    """One cron field: `*`, `*/n`, `a`, `a-b` or a comma list of those."""
    values: set[int] = set()
    for part in spec.split(","):
        step = 1
        if "/" in part:
            part, step_text = part.split("/", 1)
            step = int(step_text)
        if part == "*":
            start, stop = lo, hi
        elif "-" in part:
            start_text, stop_text = part.split("-", 1)
            start, stop = int(start_text), int(stop_text)
        else:
            start = stop = int(part)
        values.update(range(start, stop + 1, step))
    return values


def next_runs(cron: str, tz: str, after: dt.datetime, count: int = 8) -> list[str]:
    """The next `count` fire times of a 5-field cron in zone `tz`, as UTC ISO strings.

    Day-of-month and month must be `*` (every job here uses only minute,
    hour and weekday); weekday 0 and 7 are Sunday.
    """
    minute, hour, dom, month, dow = cron.split()
    if dom != "*" or month != "*":
        raise ValueError(f"unsupported cron: {cron}")
    minutes, hours = _field(minute, 0, 59), _field(hour, 0, 23)
    days = {d % 7 for d in _field(dow, 0, 7)}
    zone = UTC if tz == "UTC" else ZoneInfo(tz)
    local = after.astimezone(zone).replace(second=0, microsecond=0) + dt.timedelta(minutes=1)
    out: list[str] = []
    # Walk local wall-clock days, so DST shifts move the UTC time, as cron does.
    day = local.date()
    while len(out) < count and day <= local.date() + dt.timedelta(days=15):
        if (day.isoweekday() % 7) in days:
            for h in sorted(hours):
                for m in sorted(minutes):
                    at = dt.datetime(day.year, day.month, day.day, h, m, tzinfo=zone)
                    if at >= local and len(out) < count:
                        out.append(at.astimezone(UTC).isoformat(timespec="minutes"))
        day += dt.timedelta(days=1)
    return out


def describe(cron: str, tz: str, now: dt.datetime) -> str:
    """Plain-language schedule in Central time at its next run, e.g. "Daily at 5:37 PM".

    A UTC cron's Central time moves an hour with daylight saving, so the text
    follows the next occurrence after `now`.
    """
    minute, hour, _, _, dow = cron.split()
    if minute.startswith("*/") and hour == "*":
        return f"Every {minute[2:]} minutes"
    if hour == "*":
        return f"Hourly at :{int(minute):02d}"
    first = next_runs(cron, tz, now, 1)[0]
    at = dt.datetime.fromisoformat(first).astimezone(CENTRAL)
    clock = at.strftime("%I:%M %p").lstrip("0")
    if dow == "*":
        return f"Daily at {clock}"
    return f"{at.strftime('%A')}s at {clock}"


def _last_run(gh, job: dict) -> dict | None:
    if job.get("from_mutants"):
        # Only mutants.json says when the tests were last mutated and how many parts came back.
        meta = gh.get("repos/{repo}/contents/mutants.json?ref=health")
        data = json.loads(base64.b64decode(meta["content"]))
        shards, expected = data.get("shards"), data.get("expected_shards")
        partial = bool(shards and expected and shards < expected)
        note = f"Score {data.get('score')}%"
        if partial:
            note += f" from {shards} of {expected} shards"
        # This is the last published score; a run that published nothing leaves it
        # here, which the date shows.
        return {"at": data.get("date"), "status": "completed",
                "conclusion": "partial" if partial else "success", "note": note, "url": None}
    query = "per_page=10" + (f"&event={job['event']}" if job.get("event") else "")
    runs = gh.get(f"repos/{{repo}}/actions/workflows/{job['workflow']}/runs?{query}")
    # Only finished runs count: a skipped run did nothing (its jobs' conditions
    # said no), and the Agents refresh would otherwise always see itself running.
    done = [r for r in runs.get("workflow_runs", [])
            if r.get("status") == "completed" and r.get("conclusion") != "skipped"]
    for run in done[:1]:
        return {"at": run.get("run_started_at") or run.get("created_at"),
                "status": run.get("status"), "conclusion": run.get("conclusion"),
                "event": run.get("event"), "url": run.get("html_url")}
    return None


def collect_schedule(gh, now: dt.datetime) -> dict:
    """schedule.json: jobs with plain schedules, last and next runs, and the roles."""
    jobs = []
    for job in JOBS:
        row = {key: job[key] for key in ("id", "name", "kind", "owner", "what")}
        row["schedule"] = describe(job["cron"], job["tz"], now)
        row["next"] = next_runs(job["cron"], job["tz"], now)
        row["last"] = None
        if job["kind"] == "github":
            try:
                row["last"] = _last_run(gh, job)
            except Exception as error:  # noqa: BLE001 - one job's lookup must not drop the page
                row["last_error"] = str(error)[:200]
        jobs.append(row)
    return {"generated": now.isoformat(timespec="seconds"), "timezone": "America/Chicago",
            "jobs": jobs, "on_events": ON_EVENTS, "roles": ROLES}
