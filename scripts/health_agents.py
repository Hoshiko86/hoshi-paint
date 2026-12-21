"""Live view of Codex work for the dashboard's Agents page (docs/HEALTH.md).

    python3 scripts/health.py agents --out site

Writes site/agents.json: one row per codex-task issue that Codex has started
and that is still open or finished in the last day, with its phase, the
question-and-answer and review-fix rounds so far, start time, end time and
the link to look at. `.github/workflows/agents.yml` runs it whenever an
agent workflow starts or ends and on new comments, so it is minutes fresh.
"""

from __future__ import annotations

import datetime as dt
import re

import health
from health import parse_time

COMMENT_DAYS = 14
RUN_PAGES = 3
FINISHED_HOURS = 24
BRANCH = re.compile(r"^codex/(\d+)-")

# (workflow name, job-name fragment) -> phase, most specific first.
PHASES = [
    ("Claude and Codex (issues)", "answer", "answering", "Claude is answering Codex's question"),
    ("Claude and Codex (issues)", "owner", "owner", "Codex asked again: waiting on you"),
    ("Claude and Codex (issues)", "implement", "coding", "Codex is implementing"),
    ("Claude and Codex (issues)", "", "starting", "Starting Codex"),
    ("Codex (PR fixes)", "", "fixing", "Codex is fixing review findings"),
    ("Claude (architect and reviewer)", "round", "fixing", "Codex is fixing review findings"),
    ("Claude (architect and reviewer)", "merge", "merging", "Merging"),
    ("Claude (architect and reviewer)", "", "review", "Claude is reviewing"),
    ("Agent auto-merge", "", "merging", "Merging"),
    ("Desktop canvas and core", "", "ci", "CI is running"),
    ("CodeQL", "", "ci", "Code scanning is running"),
]
PHASE_RANK = {"answering": 0, "owner": 0, "coding": 1, "starting": 1, "fixing": 2,
              "review": 3, "merging": 4, "ci": 5}
AGENT_PHASES = {"coding", "fixing"}


def phase_for(workflow: str, job_names: list[str]) -> tuple[str, str] | None:
    for name, fragment, phase, label in PHASES:
        if workflow != name:
            continue
        if not fragment or any(fragment in job for job in job_names):
            return phase, label
    return None


def issue_number(url: str) -> int:
    return int(url.rstrip("/").rsplit("/", 1)[1])


def tally_comments(comments: list[dict]) -> dict[int, dict]:
    """Per issue or PR number: starts, scope questions, answers and verdicts."""
    tallies: dict[int, dict] = {}
    for comment in comments:
        number = issue_number(comment["issue_url"])
        tally = tallies.setdefault(number, {"starts": [], "runs": [], "questions": [],
                                            "answers": 0, "verdicts": []})
        body = (comment.get("body") or "").lstrip()
        at = parse_time(comment["created_at"])
        if health.is_start_signal(comment):
            tally["starts"].append(at)
        if body.startswith("/codex-implement"):
            tally["runs"].append(at)
        if health.is_scope_question(comment):
            tally["questions"].append(at)
        if body.startswith("**Architect:"):
            tally["answers"] += 1
        match = health.VERDICT.search(body)
        if match and comment["user"]["login"].endswith("[bot]"):
            tally["verdicts"].append((at, match.group(1).strip()))
    return tallies


def active_phase(runs: list[dict], titles: set[str], pr_number: int | None):
    """The most telling in-progress run for this item: (phase, label, run)."""
    best = None
    for run in runs:
        prs = {p["number"] for p in run.get("pull_requests") or []}
        if run.get("display_title") not in titles and (pr_number is None or pr_number not in prs):
            continue
        found = phase_for(run["name"], run.get("job_names", []))
        if found and (best is None or PHASE_RANK[found[0]] < PHASE_RANK[best[0]]):
            best = (*found, run)
    return best


def build_rows(issues: list[dict], pulls: list[dict], comments: list[dict],
               runs: list[dict], now: dt.datetime) -> list[dict]:
    tallies = tally_comments(comments)
    empty = {"starts": [], "runs": [], "questions": [], "answers": 0, "verdicts": []}
    pulls_by_issue: dict[int, dict] = {}
    for pull in pulls:
        match = BRANCH.match(pull["head"]["ref"])
        if match:
            number = int(match.group(1))
            current = pulls_by_issue.get(number)
            if current is None or pull["created_at"] > current["created_at"]:
                pulls_by_issue[number] = pull
    rows = []
    for issue in issues:
        number = issue["number"]
        tally = tallies.get(number, empty)
        pull = pulls_by_issue.get(number)
        pull_tally = tallies.get(pull["number"], empty) if pull else empty
        starts = list(tally["starts"]) + ([parse_time(pull["created_at"])] if pull else [])
        if not starts:
            continue  # not started yet
        started = min(starts)
        merged = parse_time(pull.get("merged_at")) if pull else None
        closed = parse_time(issue.get("closed_at"))
        finished = merged or closed
        if finished and now - finished > dt.timedelta(hours=FINISHED_HOURS):
            continue
        titles = {issue["title"]} | ({pull["title"]} if pull else set())
        active = None if finished else active_phase(runs, titles, pull["number"] if pull else None)
        labels = {l["name"] for l in issue.get("labels", [])} | \
            ({l["name"] for l in pull.get("labels", [])} if pull else set())
        verdicts = pull_tally["verdicts"]
        last_question = max(tally["questions"], default=None)
        last_start = max(tally["runs"], default=None)
        if finished:
            phase, label = ("merged", "Merged") if merged else ("closed", "Closed")
        elif active:
            phase, label = active[0], active[1]
        elif "needs-owner" in labels:
            phase, label = "owner", "Waiting on you"
        elif pull and verdicts and verdicts[-1][1].lower().startswith("ready"):
            phase, label = "merging", "Ready, waiting to merge"
        elif pull:
            phase, label = "review", "PR open, waiting for review"
        elif last_question and (not last_start or last_question > last_start):
            phase, label = "question", "Codex asked a question"
        else:
            phase, label = "idle", "Started, nothing running"
        link = active[2]["html_url"] if active else (pull["html_url"] if pull else issue["html_url"])
        rows.append({
            "issue": number, "title": issue["title"], "issue_url": issue["html_url"],
            "pr": pull["number"] if pull else None, "pr_url": pull["html_url"] if pull else None,
            "phase": phase, "label": label, "agent": phase in AGENT_PHASES,
            "questions": len(tally["questions"]), "answers": tally["answers"],
            "attempts": len(tally["runs"]),
            "fix_rounds": sum(1 for _, v in verdicts if not v.lower().startswith("ready")),
            "started": started.isoformat(), "finished": finished.isoformat() if finished else None,
            "run_started": active[2]["run_started_at"] if active else None,
            "link": link,
        })
    order = {"answering": 0, "owner": 0, "question": 1, "coding": 2, "fixing": 3, "starting": 3,
             "review": 4, "ci": 5, "merging": 6, "idle": 7, "merged": 8, "closed": 9}
    return sorted(rows, key=lambda r: (order.get(r["phase"], 9), r["started"]))


def collect_agents(gh: health.GitHub, now: dt.datetime) -> dict:
    since = now - dt.timedelta(hours=FINISHED_HOURS)
    stamp = since.strftime("%Y-%m-%dT%H:%M:%SZ")
    issues = [i for i in gh.pages(f"repos/{{repo}}/issues?labels=codex-task&state=all&since={stamp}",
                                  limit=3) if not i.get("pull_request")]
    pulls = gh.pages("repos/{repo}/pulls?state=all&sort=updated&direction=desc", limit=2,
                     stop=lambda p: parse_time(p["updated_at"]) < since)
    comment_stamp = (now - dt.timedelta(days=COMMENT_DAYS)).strftime("%Y-%m-%dT%H:%M:%SZ")
    comments = gh.pages(f"repos/{{repo}}/issues/comments?since={comment_stamp}", limit=20)
    runs = []
    for status in ("in_progress", "queued"):
        runs += gh.get(f"repos/{{repo}}/actions/runs?status={status}&per_page=100")["workflow_runs"]
    for run in runs:
        jobs = gh.get(f"repos/{{repo}}/actions/runs/{run['id']}/jobs?per_page=50")["jobs"]
        run["job_names"] = [j["name"] for j in jobs if j["status"] != "completed"]
    rows = build_rows(issues, pulls, comments, runs, now)
    return {
        "generated": now.isoformat(timespec="seconds"), "repo": gh.repo,
        "agents_working": sum(1 for r in rows if r["agent"]),
        "active": sum(1 for r in rows if not r["finished"]),
        "rows": rows,
    }
