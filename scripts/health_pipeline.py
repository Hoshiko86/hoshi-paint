"""Queue and merge line for the Agents page (owner, 2026-12-22).

Up next: open `codex-task` issues in the dispatcher's own pick order, with what
each one waits on. The order and the file-overlap rules come from
`codex_dispatch.py` itself, so the page can't drift from what really starts.

Waiting to merge: open PRs with what each one waits on. Merging has no fixed
order: PRs merge one at a time, whichever finishes review, CI and code
scanning first, so the list is sorted by how close each one is.
"""

from __future__ import annotations

import os
import re

import codex_dispatch as dispatch

ISSUE_WORKFLOW_PATH = ".github/workflows/" + dispatch.ISSUE_WORKFLOW
OWNER_ONLY = re.compile(r"^(\.github/|docs/adr/)")
NOT_FAILURES = {"ci-ok"}  # summary job: fails whenever another job was cancelled


def pr_for_issue(pr_numbers) -> dict[int, int]:
    """Issue number -> its open codex/N- PR."""
    out = {}
    for number, ref in pr_numbers:
        if m := re.match(r"codex/(\d+)-", ref or ""):
            out[int(m[1])] = number
    return out


def holders(running: list[dict], pr_files: dict[int, set[str]],
            prs: dict[int, int] | None = None) -> dict[str, str]:
    """Busy path -> what holds it, exactly as the dispatcher counts it.
    A running issue that already has a PR is named by the PR, which is
    what has to merge to free its files."""
    busy = {}
    prs = prs or {}
    for issue in running:
        try:
            files = dispatch.issue_files(issue.get("body")) or {"*"}
        except ValueError:
            files = {"*"}
        label = f"PR {prs[issue['number']]}" if issue["number"] in prs else f"#{issue['number']}"
        for path in files:
            busy.setdefault(path, label)
    for number, files in pr_files.items():
        for path in files:
            busy.setdefault(path, f"PR {number}")
    return busy


def plan_queue(issues: list[dict], pr_files: dict[int, set[str]], linked: set[int],
               answer_runs: int, max_runs: int, prs: dict[int, int] | None = None) -> dict:
    """What the dispatcher would start next, and why the rest wait."""
    running = [i for i in issues if dispatch.RUNNING in dispatch.labels(i) and "pull_request" not in i]
    reserved = {i["number"] for i in running}
    used = answer_runs + len(reserved - linked)
    free = max(0, max_runs - used)
    busy = holders(running, pr_files, prs)
    rows = []
    for issue in dispatch.queue_order(issues):
        number = issue["number"]
        if number in reserved or number in linked:
            continue
        row = {"issue": number, "title": issue["title"], "url": issue["html_url"],
               "first": dispatch.FIRST in dispatch.labels(issue)}
        try:
            files = dispatch.issue_files(issue.get("body"))
        except ValueError:
            files = None
        if files is None:
            row.update(state="stuck", waits="Its Files list can't be read")
        elif not files:
            row.update(state="stuck", waits="It has no Files section")
        elif hits := dispatch.overlaps(files, set(busy)):
            by = sorted({holder for path, holder in busy.items() if dispatch.overlaps({path}, hits)})
            row.update(state="files", waits=f"{', '.join(sorted(hits))} in use by {', '.join(by)}", held_by=by)
        elif free > 0:
            free -= 1
            row.update(state="next", waits="Starts at the next dispatch")
            for path in files:
                busy.setdefault(path, f"#{number}")
        else:
            row.update(state="slot", waits="Waits for a free Codex slot")
        rows.append(row)
    held = []
    for issue in sorted(issues, key=lambda i: i["number"]):
        names = dispatch.labels(issue)
        if {dispatch.QUEUE, dispatch.TASK} <= names and names & dispatch.WAITING and "pull_request" not in issue:
            held.append({"issue": issue["number"], "title": issue["title"], "url": issue["html_url"],
                         "state": "held", "waits": "Labelled " + ", ".join(sorted(names & dispatch.WAITING))})
    return {"slots_used": min(used, max_runs), "slots": max_runs, "up_next": rows, "held": held}


STAGES = ["merging", "owner_merge", "ci", "review", "fixes", "refused", "ci_failed", "blocked", "draft"]


def step_since(stage: str, pr: dict, review: dict | None, checks: list[dict]) -> tuple[str | None, str | None]:
    """(when the current step began, when a check started waiting for a runner)."""
    def first(times):
        times = [t for t in times if t]
        return min(times) if times else None
    queued = first(c.get("started_at") for c in checks if c.get("status") == "queued")
    if stage == "ci":
        return first(c.get("started_at") for c in checks if c.get("status") != "completed"), queued
    if stage == "ci_failed":
        return first(c.get("completed_at") for c in checks
                     if c.get("conclusion") in ("failure", "timed_out", "cancelled")), None
    if stage in ("fixes", "merging", "owner_merge", "refused") and review:
        return review.get("updated_at") or review.get("created_at"), None
    if stage == "review":
        return first(c.get("started_at") for c in checks) or pr.get("updated_at"), None
    return pr.get("updated_at"), None


def latest_checks(checks: list[dict]) -> list[dict]:
    """One check per name: the newest attempt. A commit carries every run's
    checks, so a PR whose CI was dispatched again (after a fix push or a
    starved macOS runner) also still shows the older, cancelled attempt."""
    newest: dict[str, dict] = {}
    for check in checks:
        key = (check.get("started_at") or "", check.get("id") or 0)
        held = newest.get(check["name"])
        if held is None or key > (held.get("started_at") or "", held.get("id") or 0):
            newest[check["name"]] = check
    return list(newest.values())


def merge_wait(pr: dict, files: set[str], review: dict | None, checks: list[dict],
               required: list[str] | None = None, awaiting_approval: bool = False) -> tuple[str, str]:
    """(stage, what the PR waits on) for one open PR."""
    checks = latest_checks(checks)
    names = {label["name"] for label in pr.get("labels", [])}
    auto = pr["head"]["ref"].startswith("codex/") and not any(OWNER_ONLY.match(f) for f in files) \
        and "hold" not in names
    if pr.get("draft"):
        return "draft", "Draft"
    if pr.get("mergeable_state") == "dirty":
        return "blocked", "Merge conflict"
    if "hold" in names:
        return "blocked", "On hold"
    if "needs-owner" in names:
        return "blocked", "Needs you"
    failed = sorted({c["name"] for c in checks if c.get("conclusion") in ("failure", "timed_out")
                     and c["name"] not in NOT_FAILURES})
    if failed:
        return "ci_failed", "CI failed: " + ", ".join(failed)
    cancelled = sorted({c["name"] for c in checks if c.get("conclusion") == "cancelled"
                        and c["name"] not in NOT_FAILURES})
    if cancelled:
        return "ci_failed", "CI cancelled, needs a re-run: " + ", ".join(cancelled)
    state = (review or {}).get("state")
    if state in ("failure", "error"):
        return "fixes", (review or {}).get("description") or "Review asked for fixes"
    running = sorted({c["name"] for c in checks if c.get("status") != "completed"})
    if state != "success":
        return "review", "Claude's review is running" if state == "pending" else "Waiting for Claude's review"
    if running:
        shown = ", ".join(running[:3]) + (f" and {len(running) - 3} more" if len(running) > 3 else "")
        return "ci", f"CI running: {shown}"
    if pr.get("mergeable_state") == "blocked":
        # Every gate we know is green, yet GitHub won't merge: a repository
        # rule (a required check) isn't met for this PR.
        why = f"required check {', '.join(required)} not met" if required else "a repository rule isn't met"
        if awaiting_approval:
            why += "; the PR's own CI run is waiting for approval"
        return "refused", f"GitHub refuses the merge: {why}"
    if not auto:
        return "owner_merge", "Ready: waits for your merge"
    return "merging", "Ready: merges automatically"


def merge_line(entries: list[dict]) -> list[dict]:
    rows = []
    for entry in entries:
        pr = entry["pr"]
        stage, waits = merge_wait(pr, entry["files"], entry["review"], entry["checks"],
                                  entry.get("required"), entry.get("awaiting_approval", False))
        since, runner = step_since(stage, pr, entry["review"], latest_checks(entry["checks"]))
        rows.append({"pr": pr["number"], "title": pr["title"], "url": pr["html_url"], "stage": stage,
                     "waits": waits, "auto": pr["head"]["ref"].startswith("codex/"),
                     "opened": pr["created_at"], "since": since, "runner_wait_since": runner,
                     "blocks": []})
    return sorted(rows, key=lambda r: (STAGES.index(r["stage"]), r["opened"]))


def collect_pipeline(gh, runs: list[dict]) -> dict:
    """Live queue and merge line. `runs` are the in-progress and queued workflow runs."""
    issues = [i for i in gh.pages("repos/{repo}/issues?state=open&labels=" + dispatch.TASK, limit=3)
              if "pull_request" not in i]
    pulls = gh.pages("repos/{repo}/pulls?state=open", limit=2)
    files = {pr["number"]: {f["filename"] for f in gh.pages(f"repos/{{repo}}/pulls/{pr['number']}/files", limit=3)}
             for pr in pulls}
    codex = [pr for pr in pulls if pr["head"]["ref"].startswith("codex/")]
    answer = [r for r in runs if r.get("path") == ISSUE_WORKFLOW_PATH]
    linked = dispatch._linked_issues(codex, answer)  # same matching the dispatcher uses
    max_runs = int(os.environ.get("CODEX_MAX_RUNS") or 4)
    prs = pr_for_issue((pr["number"], pr["head"]["ref"]) for pr in codex)
    queue = plan_queue(issues, {pr["number"]: files[pr["number"]] for pr in codex}, linked, len(answer),
                       max_runs, prs)

    main_red = False
    recent = gh.get(f"repos/{{repo}}/actions/workflows/{dispatch.CI_WORKFLOW}/runs?branch=main&status=completed&per_page=30")
    finished = dispatch.main_ci_runs(recent["workflow_runs"], gh.repo)
    if finished and finished[0]["conclusion"] == "failure":
        jobs = gh.get(f"repos/{{repo}}/actions/runs/{finished[0]['id']}/jobs?per_page=100")["jobs"]
        main_red = dispatch.main_is_red(jobs)

    required = required_checks(gh)
    entries = []
    for pr in pulls:
        detail = gh.get(f"repos/{{repo}}/pulls/{pr['number']}")
        sha = detail["head"]["sha"]
        statuses = gh.get(f"repos/{{repo}}/commits/{sha}/status")["statuses"]
        review = next((s for s in statuses if s["context"] == "agent-review"), None)
        checks = gh.get(f"repos/{{repo}}/commits/{sha}/check-runs?per_page=100")["check_runs"]
        suites = gh.get(f"repos/{{repo}}/commits/{sha}/check-suites?per_page=100")["check_suites"]
        entries.append({"pr": detail, "files": files[pr["number"]], "review": review, "checks": checks,
                        "required": required,
                        "awaiting_approval": any(x.get("conclusion") == "action_required" for x in suites)})
    line = merge_line(entries)
    add_blocks(line, queue["up_next"])
    return {**queue, "main_red": main_red, "codex_running": len(answer), "merge_line": line}


def required_checks(gh) -> list[str]:
    """Status checks main's rulesets require before a merge."""
    try:
        rules = gh.get("repos/{repo}/rules/branches/main")
    except Exception:  # noqa: BLE001 - the stage still shows, just without the name
        return []
    return sorted({c["context"] for r in rules if r.get("type") == "required_status_checks"
                   for c in (r.get("parameters") or {}).get("required_status_checks", [])})


def add_blocks(line: list[dict], up_next: list[dict]) -> None:
    """Each PR lists the queued issues waiting for its files."""
    for row in line:
        row["blocks"] = [q["issue"] for q in up_next if f"PR {row['pr']}" in q.get("held_by", [])]
