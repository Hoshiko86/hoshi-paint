"""Starts queued Codex tasks when a slot is free and their files are disjoint.

Owner, 2026-12-21: auto-dispatch on merge, at most CODEX_MAX_RUNS (default 4)
Codex runs at once, and never two tasks that touch the same file.

Queue: open `codex-task` issues labelled `codex-queue`, `codex-queue-first` ones first,
then by issue number. Issues labelled blocked, needs-owner or hold wait.
Starting one swaps `codex-queue` for `codex-running` before posting
`/codex-implement` with the owner token.

In flight, for the overlap check: the "Files" section of every open issue
labelled `codex-running`, plus the changed files of every open codex/* PR.

Stops without starting anything when the repo variable
CODEX_DISPATCH_PAUSED is "true", the latest finished CI run on main failed,
or an open merge race issue needs owner verification.
"""

from datetime import datetime, timedelta, timezone
import json
import os
import re
import subprocess
import sys

QUEUE = "codex-queue"
TASK = "codex-task"
TRUSTED = {"Hoshiko86", "github-actions[bot]"}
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


def _file_tokens(line):
    # Include plain paths as well as Markdown code, including split brace lists.
    for code, plain in re.findall(r"`([^`]*)`|([^`\s]+)", line):
        if code.startswith("cargo "):
            continue
        group = re.sub(r"\{[^{}]*\}", "{}", code or plain)
        for token in re.split(r"[,\s]+", group):
            token = token.strip("():;")
            if not code:
                token = token.removesuffix(".")
            if token and re.search(r"[./{}]", token.rstrip(".")) and not token.startswith("#"):
                yield token


def issue_files(body):
    """Resolve Files shorthand, raising ValueError if any path is ambiguous."""
    paths = set()
    last_folder = None
    for line in files_section(body).splitlines():
        previous = None
        for token in _file_tokens(line):
            if re.fullmatch(r"\.[a-z]+", token):
                paths.add(EXTENSION_FOLDERS.get(token, "*"))
                continue
            if "{" in token or "}" in token:
                prefix = token.partition("{")[0]
                if "/" not in prefix:
                    paths.add(last_folder or "*")
                    continue
                token = prefix.rsplit("/", 1)[0] + "/"
            if (not re.fullmatch(r"[\w./-]+", token)
                    or any(part in ("", ".", "..") for part in token.removesuffix("/").split("/"))):
                raise ValueError("unparsed files")
            if token in ROOT_FILES or token.startswith(TOP_LEVEL):
                path = token
            elif previous and last_folder and token.startswith(("src/", "tests/", "ui/", "examples/")):
                path = _crate_root(previous) + token
            elif previous and last_folder and "/" not in token:
                path = last_folder + token
            else:
                raise ValueError("unparsed files")
            paths.add(path)
            previous = path
            last_folder = path.rsplit("/", 1)[0] + "/" if "/" in path else None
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
    ready = [i for i in issues if {QUEUE, TASK} <= labels(i) and not (labels(i) & WAITING)
             and "pull_request" not in i]
    return sorted(ready, key=lambda i: (FIRST not in labels(i), i["number"]))


def race_hold(issues):
    """Return the number of an open merge race issue blocking dispatch, if any."""
    for issue in issues:
        if ("pull_request" not in issue and issue.get("state", "open") == "open"
                and "needs-owner" in labels(issue)
                and issue.get("title", "").startswith("Check main after #")):
            return issue["number"]
    return None


def main_ci_runs(runs, repo):
    """Finished CI runs of main itself: same repository, push or dispatch.

    `?branch=main` also matches pull requests from a fork's `main` branch.
    """
    return [r for r in runs
            if r["conclusion"] in ("success", "failure")
            and r.get("event") in ("push", "workflow_dispatch")
            and (r.get("head_repository") or {}).get("full_name") == repo]


def main_is_red(jobs):
    """A failed CI run counts as red only if a real job failed.

    The `ci-ok` summary job fails whenever another job was cancelled, and
    macOS jobs are cancelled when no runner picks them up (no steps run).
    """
    return any(job["conclusion"] in ("failure", "timed_out") and job["name"] != "ci-ok" for job in jobs)


STARVED = "not acquired by Runner"
MAX_CI_ATTEMPTS = 8


def starved_jobs(jobs, annotations):
    """The failed jobs to re-run if every one of them never got a runner, else [].

    `annotations` maps a job id to its annotation messages. `ci-ok` only
    summarizes the others and re-runs with them, unless it failed alone
    (the same rule as ci-requeue.yml and agent-merge.yml).
    """
    failed = [j for j in jobs if j.get("conclusion") in ("failure", "cancelled", "timed_out")]
    others = [j for j in failed if j["name"] != "ci-ok"]
    check = others or failed
    if not check or not all(any(STARVED in m for m in annotations.get(j["id"], [])) for j in check):
        return []
    return failed


def _branch_numbers(branches):
    return {int(m[1]) for branch in branches if (m := re.match(r"codex/(\d+)-", branch or ""))}


def _linked_issues(pulls, runs):
    return (_branch_numbers(run.get("head_branch") for run in runs)
            | _branch_numbers(pr["head"]["ref"] for pr in pulls))


def stale_running(issues, pulls, runs):
    """Keep branch/PR matches and recent reservations even for anonymous comment runs."""
    active = _linked_issues(pulls, runs)
    cutoff = datetime.now(timezone.utc) - timedelta(hours=3)
    return [issue for issue in issues
            if RUNNING in labels(issue) and "pull_request" not in issue
            and issue["number"] not in active
            and "running_since" in issue and issue["running_since"] <= cutoff]


def choose(queue, busy_files, free_slots):
    """Issues to start now, in order, each disjoint from the busy files and each other."""
    started, busy = [], set(busy_files)
    skipped = {}
    for issue in queue:
        if len(started) >= free_slots:
            break
        try:
            files = issue_files(issue.get("body"))
        except ValueError:
            skipped[issue["number"]] = "unparsed files"
            continue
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


def _latest_labels(path, token):
    latest = {}
    for event in paged(f"{path}/events", token):
        if event["event"] == "labeled":
            name = event["label"]["name"]
            if event["created_at"] >= latest.get(name, {}).get("created_at", ""):
                latest[name] = event
    return latest


def _trusted(event):
    return (event.get("actor") or {}).get("login") in TRUSTED


def _posted(path, since, token):
    # GitHub timestamps have second precision. The label and post often tie.
    return any(c["created_at"] >= since and re.match(r"^/codex-implement\b", c["body"].strip())
               and (c.get("author_association") == "OWNER"
                    or (c.get("user") or {}).get("login") == "Hoshiko86")
               for c in paged(f"{path}/comments", token))


def _add(path, label, token):
    gh([f"{path}/labels", "--input", "-"], token, json.dumps({"labels": [label]}))


def _remove(path, label, token):
    gh(["-X", "DELETE", f"{path}/labels/{label}"], token)


def _start(issue, path, token, owner_token):
    number = issue["number"]
    if not issue.get("recover"):
        if RUNNING in labels(issue):  # Explicit retry of a stale reservation.
            _remove(path, RUNNING, token)
        _add(path, RUNNING, token)
    if QUEUE in labels(issue):
        _remove(path, QUEUE, token)
    try:
        gh([f"{path}/comments", "--input", "-"], owner_token, json.dumps({"body": COMMAND}))
    except RuntimeError as error:
        print(f"::warning::#{number} command post failed: {error}")
        # A lost response can look like a failed write. Leave the reservation
        # intact if GitHub accepted the command or the read itself fails.
        since = _latest_labels(path, token)[RUNNING]["created_at"]
        if not _posted(path, since, token):
            _add(path, QUEUE, token)
            _remove(path, RUNNING, token)


def _reservations(issues, pulls, runs, base, token):
    """Separate interrupted starts from running work and fresh queue entries."""
    queue = queue_order(issues)
    running = [i for i in issues if RUNNING in labels(i) and "pull_request" not in i]
    linked = _linked_issues(pulls, runs)
    retries = []
    for issue in running:
        number = issue["number"]
        if number in linked:
            continue
        path = f"{base}/{number}"
        events = _latest_labels(path, token)
        event = events.get(RUNNING, {})
        queued = events.get(QUEUE, {})
        since = event.get("created_at")
        if not since:
            print(f"#{number} stays busy: missing running label event")
            continue
        issue["running_since"] = datetime.fromisoformat(since.replace("Z", "+00:00"))
        if (TASK in labels(issue) and not labels(issue) & WAITING
                and _trusted(queued) and _trusted(event) and queued["created_at"] <= since
                and not _posted(path, since, token)):
            issue["recover"] = True
            retries.append(issue)

    stale = {i["number"] for i in stale_running(running, pulls, runs) if not i.get("recover")}
    reserved = {i["number"] for i in running} - stale
    ready = []
    for issue in queue:
        number = issue["number"]
        if number in reserved or number in linked:
            continue
        if not _trusted(_latest_labels(f"{base}/{number}", token).get(QUEUE, {})):
            print(f"#{number} waits: missing or untrusted {QUEUE} label event")
            continue
        ready.append(issue)
    active = [i for i in running if i["number"] in reserved and not i.get("recover")]
    for number in sorted(stale):
        print(f"::warning::#{number} has a stale reservation. Relabel it {QUEUE} to retry.")
    # Anonymous issue-comment runs may overlap this count. Err on the safe side.
    return retries, ready, active, len(reserved - linked)


def _busy_files(issues):
    busy = set()
    for issue in issues:
        try:
            busy |= issue_files(issue.get("body")) or {"*"}
        except ValueError:
            print(f"#{issue['number']} blocks dispatch: unparsed files")
            busy.add("*")
    return busy


def requeue_starved(repo, pulls, token, dry_run):
    """Re-run CI on open codex/* PRs whose only failures never got a runner.

    Runs triggered by a merge or a fix push fire no workflow_run, so
    ci-requeue.yml never sees them; this catches them on every dispatch.
    A failure on one PR is logged and the sweep goes on.
    """
    for pr in pulls:
        try:
            _requeue_pr(repo, pr, token, dry_run)
        except RuntimeError as error:
            print(f"::warning::PR #{pr['number']}: could not check for starved CI: {error}")


def _requeue_pr(repo, pr, token, dry_run):
    head = pr["head"]
    if (head.get("repo") or {}).get("full_name") != repo:
        return  # Same-repository PRs only.
    sha, ref = head["sha"], head["ref"]
    runs = [r for r in gh([f"repos/{repo}/actions/workflows/{CI_WORKFLOW}/runs?head_sha={sha}&per_page=20"],
                          token)["workflow_runs"]
            if r.get("head_branch") == ref
            and (r.get("head_repository") or {}).get("full_name") == repo]
    done = [r for r in runs if r["status"] == "completed"]
    if not done or len(done) < len(runs):
        return  # Nothing finished yet, or a run is still going.
    run = max(done, key=lambda r: r["created_at"])
    if run["conclusion"] not in ("failure", "cancelled") or run.get("run_attempt", 1) >= MAX_CI_ATTEMPTS:
        return
    if not _only_starved(repo, run, token):
        return
    # Re-read just before acting: a newer push or retry supersedes this run,
    # and re-running an old run could cancel CI for the new head.
    fresh = gh([f"repos/{repo}/pulls/{pr['number']}"], token)
    latest = gh([f"repos/{repo}/actions/runs/{run['id']}"], token)
    if (fresh["head"]["sha"] != sha or latest["status"] != "completed"
            or latest.get("run_attempt") != run.get("run_attempt")):
        return
    print(f"PR #{pr['number']}: CI run {run['id']} failed only on jobs that never got a runner; re-running.")
    if not dry_run:
        gh(["-X", "POST", f"repos/{repo}/actions/runs/{run['id']}/rerun-failed-jobs"], token)


def _only_starved(repo, run, token):
    """Whether every failed job of a finished run never got a runner."""
    jobs = gh([f"repos/{repo}/actions/runs/{run['id']}/jobs?per_page=100"], token)["jobs"]
    failed = [j for j in jobs if j.get("conclusion") in ("failure", "cancelled", "timed_out")]
    notes = {j["id"]: [a.get("message") or "" for a in
                       gh([f"repos/{repo}/check-runs/{j['id']}/annotations"], token) or []]
             for j in failed}
    return bool(starved_jobs(jobs, notes))


def _newest_main_run(repo, token):
    """Main's newest push or dispatch CI run, or None.

    Each event is queried on its own: `?branch=main` alone also matches
    pull requests from a fork's `main`, which could crowd out main's runs.
    """
    runs = []
    for event in ("push", "workflow_dispatch"):
        runs += [r for r in gh([f"repos/{repo}/actions/workflows/{CI_WORKFLOW}/runs"
                                f"?branch=main&event={event}&per_page=5"], token)["workflow_runs"]
                 if (r.get("head_repository") or {}).get("full_name") == repo]
    return max(runs, key=lambda r: r["created_at"], default=None)


def requeue_starved_main(repo, token, dry_run):
    """Re-run main's newest CI run if its only failures never got a runner.

    Main's CI after a merge is dispatched, so ci-requeue.yml never sees it,
    and a starved macOS job would otherwise leave main unverified until
    someone re-runs it by hand. Only the newest run for main's current head
    is re-run: re-running an older one could cancel a newer run.
    """
    run = _newest_main_run(repo, token)
    if (run is None or run["status"] != "completed" or run["conclusion"] not in ("failure", "cancelled")
            or run.get("run_attempt", 1) >= MAX_CI_ATTEMPTS):
        return
    if not _only_starved(repo, run, token):
        return
    # Re-read just before acting: main may have moved, or a newer run or
    # retry may have started while the annotations were read.
    head = gh([f"repos/{repo}/commits/main"], token)["sha"]
    newest = _newest_main_run(repo, token)
    latest = gh([f"repos/{repo}/actions/runs/{run['id']}"], token)
    if (head != run["head_sha"] or newest is None or newest["id"] != run["id"]
            or latest["status"] != "completed" or latest.get("run_attempt") != run.get("run_attempt")):
        return
    print(f"Main: CI run {run['id']} failed only on jobs that never got a runner; re-running.")
    if not dry_run:
        gh(["-X", "POST", f"repos/{repo}/actions/runs/{run['id']}/rerun-failed-jobs"], token)


def main():
    repo = os.environ["GITHUB_REPOSITORY"]
    token = os.environ["GITHUB_TOKEN"]
    owner_token = os.environ.get("OWNER_TOKEN", "")
    max_runs = int(os.environ.get("CODEX_MAX_RUNS") or 4)
    dry_run = os.environ.get("DRY_RUN") == "true"

    if os.environ.get("CODEX_DISPATCH_PAUSED") == "true":
        print("Paused by CODEX_DISPATCH_PAUSED.")
        return 0
    # Starved CI is re-run even when nothing can start (red main, race hold).
    pulls = [pr for pr in paged(f"repos/{repo}/pulls?state=open", token)
             if pr["head"]["ref"].startswith("codex/")]
    try:
        requeue_starved(repo, pulls, token, dry_run)
    except RuntimeError as error:
        print(f"::warning::Could not re-run starved CI: {error}")
    try:
        requeue_starved_main(repo, token, dry_run)
    except RuntimeError as error:
        print(f"::warning::Could not re-run main's starved CI: {error}")
    recent = gh([f"repos/{repo}/actions/workflows/{CI_WORKFLOW}/runs?branch=main&status=completed&per_page=30"], token)
    finished = main_ci_runs(recent["workflow_runs"], repo)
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
    base = f"repos/{repo}/issues"
    issues = paged(f"{base}?state=open", token)
    blocker = race_hold(issues)
    if blocker is not None:
        print(f"Main unverified after a merge race (#{blocker}): not starting anything.")
        return 0
    retries, queue, active, extra = _reservations(issues, pulls, runs, base, token)
    free = max_runs - len(runs) - extra
    if not retries and (free <= 0 or not queue):
        print(f"Nothing to start: {max(free, 0)} free slots, {len(queue)} queued.")
        return 0
    if not owner_token and not dry_run:
        print("::warning::CODEX_TRIGGER_TOKEN is not set: the issue workflow ignores non-owner commands.")
        return 1
    busy = _busy_files(active)
    for pr in pulls:
        busy |= {f["filename"] for f in paged(f"repos/{repo}/pulls/{pr['number']}/files", token)}
    # Retries already own slots. Even a blocked retry keeps its files reserved.
    recovered, skipped = choose(retries, busy, free + len(retries))
    started, waiting = choose(queue, busy | _busy_files(retries), free)
    skipped.update(waiting)
    for number, reason in skipped.items():
        print(f"#{number} waits: {reason}")
    for issue in recovered + started:
        number = issue["number"]
        if not dry_run:
            blocker = race_hold(paged(f"{base}?state=open", token))
            if blocker is not None:
                print(f"Main unverified after a merge race (#{blocker}): not starting anything.")
                return 0
        print(f"Starting #{number}: {issue['title']}")
        if dry_run:
            continue
        _start(issue, f"{base}/{number}", token, owner_token)
    return 0


if __name__ == "__main__":
    sys.exit(main())
