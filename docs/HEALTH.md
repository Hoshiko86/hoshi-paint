# Project health dashboard

One page with the numbers that say how the code and the project are doing:
<https://hoshiko86.github.io/hoshi-paint/>.

`scripts/health.py` collects them and `.github/workflows/health.yml` runs it
every hour (at :40 UTC; one refresh takes about 15 minutes and 1,600 API
calls, and the run summary records the API budget left), committing `health.json`, `history.json` (one point per day,
for the trend lines) and the page (`scripts/health_dashboard.html`) to the
`health` branch, which GitHub Pages serves. A metric that can't be collected
shows "No data yet" with the reason; the others still publish.

One-time setup: Settings → Pages → Deploy from a branch → `health`, `/ (root)`.
Run the workflow once by hand (Actions → Project health → Run workflow), and
Actions → Mutation testing → Run workflow for the first test-strength number.

## Agents page (live)

<https://hoshiko86.github.io/hoshi-paint/agents.html> shows the Codex work in
flight: one card per `codex-task` issue that Codex has started (by
`/codex-implement`, a Codex Cloud comment or a `codex/N-…` PR), plus those
finished in the last 24 hours. Each card has its phase, the time since Codex
started (and since the current step started), the number of scope-question
rounds, the fix rounds (every Codex or Gemini fix run on the PR: sent back by
a review or re-check, after an audit, or asked for by hand with `/codex-fix`
or `/gemini-fix`), the independent auditor's findings and how they were
answered, time working (any agent, review or CI run going for the item,
overlaps counted once, from the last 48 hours of runs) versus waiting, and a
link to the running workflow, PR or issue.

Above the cards, **Up next** lists the queued `codex-task` issues in the
dispatcher's own pick order (`codex-queue-first`, then lowest number), with
what each waits on: a file in use by a running issue or an open Codex PR, a
free Codex slot, an unreadable Files list, or a `blocked`/`needs-owner`/`hold`
label. It reuses `scripts/codex_dispatch.py` (`queue_order`, `issue_files`,
`overlaps`, `main_is_red`), so it shows what the dispatcher will really do.
**Waiting to merge** lists open PRs with what each waits on (review, CI,
fixes, a cancelled job that needs a re-run, a conflict, or the owner's merge
for non-Codex or `.github/`/ADR PRs, or a merge GitHub refuses because a
required check from main's rulesets isn't met). When CI ran more than once on
the same commit (a dispatched re-run), only the newest attempt of each check
counts. Merging has no fixed order: PRs merge one
at a time, whichever finishes first, so the list is sorted by how close each
one is (`scripts/health_pipeline.py`).

Stalls show on their own: the header works out the data's age in the
browser (so it keeps growing when nothing refreshes `agents.json`) and turns
amber after 30 minutes and red after 2 hours. Each PR shows how long it has
waited on its current step and on a runner (amber past a limit, 45 minutes
for a runner) and which queued issues it blocks. A banner appears when work
is queued but no Codex run is going and nothing can start, naming what holds
the queue (for example "all blocked by PR 805"). A running issue that
already has a PR is named by the PR, since that is what has to merge.

Phases come from the in-progress workflow runs and their running jobs:
Codex implementing (`Claude and Codex (issues)` → `implement`), Claude
answering a question (`answer`), Claude reviewing, Codex fixing review
findings (`Codex (PR fixes)`, `round*`), CI or code scanning running,
merging. With nothing running: waiting on you (`needs-owner`), Codex asked a
question, PR waiting for review, ready to merge, or started but idle.

`scripts/health_agents.py` builds `agents.json`; `.github/workflows/agents.yml`
runs it whenever an agent or CI workflow starts or ends, on every new issue or
PR comment, and every 15 minutes, so the page is a minute or two behind
(plus GitHub Pages' publish time). The page re-checks every 30 seconds and
ticks its timers live.

## Schedule page

`schedule.html` lists every recurring job (GitHub workflow crons and Claude's
scheduled tasks) with its time in US Central, who runs it, its last run and
its next run, then the work that runs on events and who does what in the
factory. `scripts/health_schedule.py` holds the list and writes
`schedule.json` with each `agents.yml` refresh. A test fails if a workflow
cron is missing from the list, so a schedule change must update it. Claude's
scheduled tasks run outside GitHub, so the page shows their schedule but not
their last run. Being public, it names the owner only as "Owner" and leaves
out private jobs.

## History page

`history.html` covers the whole project, rebuilt from GitHub on every hourly
refresh (`metrics.throughput` in `health.json`): PRs merged per week split by
who did the work (branch `codex/` = Codex, `claude/` = Claude, anything else =
the owner), merges per day, Codex issues closed per week with their median
cycle time and Q&A rounds, the three best and quietest full weeks, and the
trend lines from `history.json`.

## Independent auditor

The card counts audits posted in the last 90 days, including PR comments and
manual repository audits filed as issues. Only markers posted by GitHub Actions
or the owner count. Two short summary lines give the totals; below them,
**Findings, newest first** and **Audited PRs** show five at a time with
Newer/Older buttons. Each finding shows its severity, the architect's
one-line summary, the PR it was found on (by title, links to the audit) and
what happened to it (fixed in the PR, already fixed, deferred with its issue,
or declined). Each audited PR shows its date, finding count, and tokens when
the provider recorded them.

The architect's first dispositions marker for each audit supplies severity
and novelty. **New to the architect** is self-reported by the architect.
Later answers can update a finding's disposition without changing novelty.
Accepted, resolved, declined and deferred findings are counted separately,
with a count of deferrals still missing an issue.

## What each number means

| KPI | Measured as | Source | Window |
| --- | --- | --- | --- |
| Test coverage | Line coverage of core, controller and desktop, against the floors in `xtask/src/coverage.rs` | `coverage` artifact (lcov) of the latest green `main` CI run | latest |
| Tests by type | `#[test]` count by layer: logic (core/controller `src/`), integration (core/controller `tests/`), UI (desktop, Slint testing backend), native smoke (`xtask/src/smoke.rs` entries), tooling (xtask + `scripts/test_*.py`); plus cases run on Linux CI from JUnit | sources + `junit-ubuntu-latest` | latest |
| Test strength | Mutation score: caught ÷ (caught + survived + timeout), unviable excluded | weekly `cargo mutants` on hoshi-core and hoshi-controller (`mutants.yml`), 20 round-robin shards, 10 at a time (a lost shard leaves a partial score, marked on the tile) | weekly |
| Tool speed | Median release-build time of one step for each of the owner's most used actions (Move Selected Pixels, releasing, finishing and undoing a move, Magic Wand, Line/Curve and Rectangle drags, color and layer opacity changes, pan, brush) on a 2048×2048 image with 8 layers (`crates/hoshi-controller/examples/tool_profile.rs`). A row is marked slower when last night's time is more than 25 % above its median over the previous 7 nights, counting only nights on the same CPU model and only once there are three of them. Advisory: shared runners vary by 20–30 %, so this never blocks a merge (the blocking guard is the work-count budget test, #1157). `.github/workflows/speed.yml` runs it nightly on `main` only (a read-only job measures, a separate job with write access appends) to `speed.json` on the `health` branch (90 days kept); run it by hand with Actions → Speed trend → Run workflow | nightly `tool_profile --json` | 7 nights |
| Paint.NET parity | (done + ½ partial) ÷ rows in `docs/PARITY.md` tables, Hoshi-only extras excluded; only as fresh as that file | `docs/PARITY.md` | latest |
| Issue quality | Share of started `codex-task` issues with no Codex scope question (connector comment with a question, or the "❓ Codex stopped with a scope question" report) | issue comments | 90 days |
| Cycle time | Start = first of `/codex-implement`, a Codex connector comment, or a linked PR; end = closed as completed. Median and 85th percentile | issue comments + timeline | closed in 30 days |
| Flaky tests | CI runs whose first attempt failed in a real test step (tests, smokes, coverage) and a re-run passed, ÷ all CI runs. The first attempt's jobs decide the cause; the `ci-ok` gate job is ignored | Actions runs and attempt-1 jobs | 30 days |
| CI runs with no machine | Green re-runs whose first attempt only lost jobs cancelled before any step ran (no runner), ÷ all CI runs, per OS. Delay = first red result to the green re-run, summed; it includes waiting for the re-run to start. Setup failures (apt, downloads, checkout) and mid-run cancels are a third count, "other infrastructure" | Actions runs and attempt-1 jobs | 30 days |
| Main CI green | Green ÷ (green + red) pushes to `main`. Not counted: cancelled runs, and red runs whose only broken job never got a runner (shown beside it). Plus median minutes per job | Actions runs and jobs | 30 days |
| Main broken by merges landing together | A merge "landed together" when another PR merged after its last green CI run started, so main got a combination no CI had run. Count of main commits whose tests failed right after a green main where one of the merges since that green landed together; also the share of merges that landed together. Runs with no machine or cancelled are skipped | merged PRs, main commits, Actions runs and jobs | 30 days |
| First-pass review | `codex/*` PRs whose first Claude verdict was Ready | PR comments (`**Verdict:**`) | 90 days |
| Stuck PRs | Open PRs labelled `agent-ready` more than 1 h after the Ready verdict; plus median Ready → merged | PRs | now |
| Waiting on you | Open issues and PRs labelled `needs-owner` | labels | now |
| Escaped defects | Issues labelled `bug` per 10 merged PRs. Only as good as the labelling: label bugs found after merge `bug` | issues, PRs | 90 days |
| AI spend | 30-day spend by provider: Anthropic (Claude, flat subscription: the plan price is the `- Monthly: $X` line in `docs/AI_COSTS.md`; the `AI_ANTHROPIC_MONTHLY_USD` variable is a fallback), OpenAI (Codex, metered: the `OPENAI_ADMIN_KEY` secret, an OpenAI admin key, reads the Costs API by line item) and Google (Gemini, free tier: `AI_GOOGLE_MONTHLY_USD` if that changes). Per agent role (Codex implement / fix, Gemini fix, Claude review / re-check / scope answer / architect): runs counted from the agents' result comments and the owner's `@claude` requests, Codex tokens from "Codex tokens used", and the OpenAI bill shared between Codex roles by tokens. One-off Anthropic credit top-ups are listed in `docs/AI_COSTS.md` (`- YYYY-MM-DD $amount`; a month alone marks the date approximate); a `- Credits used: $X as of YYYY-MM-DD` line (copied from Claude's usage page) takes precedence: Anthropic = plan + credits used this month, flagged after a week or a new month; without it, top-ups from the last 30 days are added instead. Cost per closed issue shows only when all three providers are known. The dashboard records the first day it sees each flat price (`prices.json` on the `health` branch) and flags it for a check after six months; changing the price resets the clock | comments, OpenAI Costs API, `docs/AI_COSTS.md` | 30 days |
| Interest and traffic | Stars, forks, watchers, issues/PRs by people other than the owner and bots; page views and unique visitors per day, referrers and top pages. GitHub keeps traffic for 14 days, so every day is archived in `traffic.json` on the `health` branch. Traffic needs the `HEALTH_TRAFFIC_TOKEN` secret (fine-grained, this repo only, Administration: read) | repo, search and traffic APIs | 14 days, archived |
| Dependencies | Outside libraries only: RustSec advisories (`cargo audit`), compatible updates and crates held back (`cargo update --dry-run --verbose`) | tools | now |
| Code scanning | Count of open CodeQL alerts on our own code and workflows, by severity, with a link to GitHub's alert list. Names, files and lines are never published (the page is public) | code scanning API | now |

Thresholds (dashboard chips): coverage below any floor fails; mutation score
≥ 80 % on track, ≥ 60 % watch; issue quality and first-pass ≥ 80 / ≥ 60;
cycle median ≤ 24 h / ≤ 72 h; flaky tests and runs with no machine ≤ 2 % / ≤ 5 %; main green ≥ 95 / ≥ 85;
escaped defects ≤ 0.5 / ≤ 1.5 per 10 PRs.

To fill the trend lines for days before the first run, run the workflow by
hand with "backfill days" set (for example 60). It rebuilds cycle time,
issue quality, flaky rate, main CI health, first-pass reviews, parity and
test counts for each past day from GitHub and git history
(`scripts/health_backfill.py`), and never overwrites a measured value.
Coverage, mutation score, the owner inbox, spend and dependencies have no
history to rebuild and start from the first run.

Run locally: `python3 scripts/health.py collect --out /tmp/site` (needs `gh`
signed in; `cargo audit` optional), then open `/tmp/site/index.html` through
a local web server.
