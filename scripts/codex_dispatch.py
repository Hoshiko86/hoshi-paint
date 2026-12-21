"""Starts queued Codex tasks when a slot is free and their files are disjoint.

Owner, 2026-12-21: auto-dispatch on merge, at most CODEX_MAX_RUNS (default 4)
Codex runs at once, and never two tasks that touch the same file.

Queue: open issues labelled `codex-queue`, `codex-queue-first` ones first,
then by issue number. Issues labelled blocked, needs-owner or hold wait.
Starting one posts `/codex-implement` with the owner token (the issue
workflow only obeys the owner) and swaps `codex-queue` for `codex-running`.

In flight, for the overlap check: the "Files" section of every open issue
labelled `codex-running`, plus the changed files of every open codex/* PR.

Stops without starting anything when the repo variable
CODEX_DISPATCH_PAUSED is "true" or the latest finished CI run on main failed.
"""

import json
import os
import re
import subprocess
import sys

QUEUE = "codex-queue"
FIRST = "codex-queue-first"
RUNNING = "codex-running"
WAITING = {"blocked", "needs-owner", "hold"}
ISSUE_WORKFLOW = "agent-answer.yml"
CI_WORKFLOW = "ci.yml"
TOP_LEVEL = ("apps/", "crates/", "xtask/", "docs/", "scripts/", "licenses/", ".github/")
ROOT_FILES = {"Cargo.toml", "Cargo.lock", "THIRD_PARTY_NOTICES.md", "AGENTS.md", "CLAUDE.md"}
# Where unnamed files of a type live; anything else blocks every overlap check.
EXTENSION_FOLDERS = {".slint": "apps/desktop/ui/", ".json": "apps/desktop/i18n/"}
# Exactly what the owner types: the issue workflow reads a word after the
# command as the branch name, so add nothing else.
COMMAND = "/codex-implement"


def files_section(body):
    """The bullet lines of an issue's '## Files' section."""
    match = re.search(r"^##\s+Files\b[^\n]*\n(.*?)(?=^##\s|\Z)", body or "", re.M | re.S)
    return match.group(1) if match else ""


def _crate_root(path):
    """`crates/x/src/a.rs` -> `crates/x/`; `apps/desktop/ui/a.slint` -> `apps/desktop/`."""
    parts = path.split("/")
    if parts[0] in ("apps", "crates") and len(parts) > 2:
        return "/".join(parts[:2]) + "/"
    return parts[0] + "/" if len(parts) > 1 else ""


def issue_files(body):
    """Repository paths an issue lists under Files, normalised.

    Handles the shorthand issues use: a bare file name after a full path in
    the same bullet shares that path's folder, and a `src/…` path after a
    crate path is relative to that crate.
    """
    paths = set()
    for line in files_section(body).splitlines():
        previous = None
        for token in re.findall(r"`([^`\s]+)`", line):
            token = token.strip().rstrip(":,")
            if re.fullmatch(r"\.[a-z]+", token):  # "the 12 `.slint` files": unnamed files
                paths.add(EXTENSION_FOLDERS.get(token, "*"))
                continue
            if not re.search(r"[./]", token) or token.startswith(("cargo", "#")):
                continue
            if "{" in token:  # e.g. panel_windows/{a.rs, b.rs}: be conservative
                token = token.split("{", 1)[0]
            if token in ROOT_FILES or token.startswith(TOP_LEVEL):
                path = token
            elif previous and "/" in token:
                path = _crate_root(previous) + token
            elif previous and "/" not in token:
                path = previous.rsplit("/", 1)[0] + "/" + token
            else:
                continue
            paths.add(path)
            previous = path
    return paths


def overlaps(candidate, busy):
    """Paths in `candidate` that collide with `busy` (equal, or one is a folder of the other)."""
    hits = set()
    for a in candidate:
        for b in busy:
            if a == "*" or b == "*" or a == b or (a.endswith("/") and b.startswith(a)) or (b.endswith("/") and a.startswith(b)):
                hits.add(a)
    return hits


def labels(issue):
    return {label["name"] for label in issue.get("labels", [])}


def queue_order(issues):
    ready = [i for i in issues if QUEUE in labels(i) and not (labels(i) & WAITING)
             and "pull_request" not in i]
    return sorted(ready, key=lambda i: (FIRST not in labels(i), i["number"]))


def main_is_red(jobs):
    """A failed CI run counts as red only if a real job failed.

    The `ci-ok` summary job fails whenever another job was cancelled, and
    macOS jobs are cancelled when no runner picks them up (no steps run).
    """
    return any(job["conclusion"] in ("failure", "timed_out") and job["name"] != "ci-ok" for job in jobs)


def stale_running(issues, pulls, runs):
    """`codex-running` issues with neither a Codex run in flight nor an open codex/N PR."""
    branches = [pr["head"]["ref"] for pr in pulls]
    # Issue-comment runs are titled with the issue's title.
    titles = {run.get("display_title") for run in runs}
    return [issue for issue in issues
            if RUNNING in labels(issue) and "pull_request" not in issue
            and issue["title"] not in titles
            and not any(b.startswith(f"codex/{issue['number']}-") for b in branches)]


def choose(queue, busy_files, free_slots):
    """Issues to start now, in order, each disjoint from the busy files and each other."""
    started, busy = [], set(busy_files)
    skipped = {}
    for issue in queue:
        if len(started) >= free_slots:
            break
        files = issue_files(issue.get("body"))
        if not files:
            skipped[issue["number"]] = "no Files section"
            continue
        hits = overlaps(files, busy)
        if hits:
            skipped[issue["number"]] = "overlaps " + ", ".join(sorted(hits))
            continue
        started.append(issue)
        busy |= files
    return started, skipped


# ------------------------------------------------------------------ GitHub I/O


def gh(arguments, token, payload=None):
    environment = dict(os.environ, GH_TOKEN=token)
    result = subprocess.run(["gh", "api", *arguments], env=environment, text=True,
                            capture_output=True, input=payload)
    if result.returncode:
        # Never echo request headers or credentials.
        raise RuntimeError(f"GitHub API request failed: {arguments[0].split('?')[0]}")
    return json.loads(result.stdout) if result.stdout.strip() else None


def paged(path, token):
    items, page = [], 1
    while True:
        sep = "&" if "?" in path else "?"
        batch = gh([f"{path}{sep}per_page=100&page={page}"], token)
        batch = batch.get("workflow_runs", batch) if isinstance(batch, dict) else batch
        items.extend(batch)
        if len(batch) < 100:
            return items
        page += 1


def main():
    repo = os.environ["GITHUB_REPOSITORY"]
    token = os.environ["GITHUB_TOKEN"]
    owner_token = os.environ.get("OWNER_TOKEN", "")
    max_runs = int(os.environ.get("CODEX_MAX_RUNS") or 4)
    dry_run = os.environ.get("DRY_RUN") == "true"

    if os.environ.get("CODEX_DISPATCH_PAUSED") == "true":
        print("Paused by CODEX_DISPATCH_PAUSED.")
        return 0
    recent = gh([f"repos/{repo}/actions/workflows/{CI_WORKFLOW}/runs?branch=main&status=completed&per_page=10"], token)
    finished = [r for r in recent["workflow_runs"] if r["conclusion"] in ("success", "failure")]
    if finished and finished[0]["conclusion"] == "failure":
        jobs = gh([f"repos/{repo}/actions/runs/{finished[0]['id']}/jobs?per_page=100"], token)["jobs"]
        if main_is_red(jobs):
            print(f"Main is red ({finished[0]['html_url']}): not starting anything.")
            return 0
        print(f"Main's last CI ({finished[0]['html_url']}) failed only on cancelled jobs "
              "(a macOS runner that never started): not treated as red.")
    runs = []
    for status in ("in_progress", "queued"):
        runs += paged(f"repos/{repo}/actions/workflows/{ISSUE_WORKFLOW}/runs?status={status}", token)
    # Counts every run of the issue workflow, architect answers included:
    # conservative, it can only leave a slot empty for a minute.
    free = max_runs - len(runs)
    print(f"Codex runs in flight: {len(runs)} of {max_runs}.")

    issues = paged(f"repos/{repo}/issues?state=open", token)
    queue = queue_order(issues)
    if free <= 0 or not queue:
        print(f"Nothing to start: {max(free, 0)} free slots, {len(queue)} queued.")
        return 0
    if not owner_token and not dry_run:
        print("::warning::CODEX_TRIGGER_TOKEN is not set: the issue workflow ignores non-owner commands.")
        return 1

    busy = set()
    pulls = [pr for pr in paged(f"repos/{repo}/pulls?state=open", token)
             if pr["head"]["ref"].startswith("codex/")]
    for pr in pulls:
        busy |= {f["filename"] for f in paged(f"repos/{repo}/pulls/{pr['number']}/files", token)}
    for issue in stale_running(issues, pulls, runs):
        print(f"::warning::#{issue['number']} is labelled {RUNNING} but has no Codex run or open PR "
              f"(failed run or closed PR?): its files are free again. Relabel it {QUEUE} to retry.")
    stale = {i["number"] for i in stale_running(issues, pulls, runs)}
    for issue in issues:
        if RUNNING in labels(issue) and "pull_request" not in issue and issue["number"] not in stale:
            busy |= issue_files(issue.get("body"))
    started, skipped = choose(queue, busy, free)
    for number, reason in skipped.items():
        print(f"#{number} waits: {reason}")
    for issue in started:
        number = issue["number"]
        print(f"Starting #{number}: {issue['title']}")
        if dry_run:
            continue
        gh([f"repos/{repo}/issues/{number}/comments", "--input", "-"], owner_token,
           json.dumps({"body": COMMAND}))
        gh([f"repos/{repo}/issues/{number}/labels", "--input", "-"], token,
           json.dumps({"labels": [RUNNING]}))
        try:
            gh(["-X", "DELETE", f"repos/{repo}/issues/{number}/labels/{QUEUE}"], token)
        except RuntimeError:
            pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
