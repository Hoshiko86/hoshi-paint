# Operations: known stalls and fixes

Check this before changing the pipeline. Each line: symptom → cause → fix.

## Merging

- **PR green and ready but not merged** → the merge step ran before CI
  finished, or GitHub's merge API returned 500 → comment `@claude review`
  (a fresh ready verdict runs the merge step again).
- **Ruleset refuses the merge over `ci-ok` after a fix push** → the fixer
  pushes with `GITHUB_TOKEN`, so the PR's own CI run waits at
  `action_required` and `ci-ok` never reports on that commit → update the
  branch (merge `main` into it with the owner's token); the new commit gets
  a normal CI run. The owner allows this on any `codex/*` PR stuck this way.
- **Merge conflict on a `codex/*` PR** → merge `main` into the branch (no
  rebase, no force push) and push; `recheck-gate` re-reviews it.
- **Main moved since the PR's CI** → auto-merge tests main merged into a
  scratch copy with `cargo xtask test lint`; a failure adds `needs-owner`.
  The copy is a short-lived `recheck/<pr>-<sha>-<run>-<attempt>` branch and the check runs
  in `agent-recheck.yml`. A "could not finish" comment means that run never
  gave a verdict: comment `@claude review` (a ready verdict clears
  `needs-owner` and re-runs the merge check). A leftover `recheck/*` branch
  can be deleted.
- **A PR that touches `.github/`** never auto-merges. Merge it only when no
  Codex run is in flight: a run that started on the old workflows can fail to
  publish.

## CI

- **macOS job cancelled: "job was not acquired by Runner"** → GitHub had no
  runner. `ci-requeue.yml` retries pull-request runs twice. The dispatcher
  (`scripts/codex_dispatch.py`) re-runs starved jobs on open `codex/*` PRs
  and on main's newest CI run, on every dispatch, up to 8 attempts. After
  that, re-run failed jobs by hand (`POST …/actions/runs/{id}/rerun-failed-jobs`).
  Never make the macOS job optional: it has caught real bugs.
- **Linux `apt` 403** → transient mirror error; re-run.
- **Cancelled-only runs** don't count as red main for the dispatcher.

## Codex

- **Out of quota** (OpenAI "Quota exceeded") → stop queueing, re-queue the
  issue after the owner tops up. The fixer falls back to Gemini on its own.
- **Branch pushed but no PR** → open the PR by hand from `codex/N-…` with
  the report from the issue comment.
- **Second scope question** → the owner is pinged; the architect may answer
  on the issue and re-post `/codex-implement`.
- **Missing crate or toolchain in Codex Cloud** → reset the environment cache.
- `@codex` on issues does nothing; on PRs it wakes ChatGPT's connector, which
  can't see this pipeline. Don't write it.

## Dispatcher

- **Idle although slots are free** → its 15-minute schedule often doesn't
  fire. Dispatch `codex-dispatch.yml` on `main` by hand.
- **"unparsed files"** → the issue's `## Files` section has a stray token or
  is the last section. One path per bullet, then a `## Notes` section.
- **Nothing starts** → main's last CI failed, `CODEX_DISPATCH_PAUSED` is
  `true`, or every queued issue overlaps something busy (the run log says
  "#N waits: overlaps …").

## Audits

- An audit runs once per PR. Pushes after it are not re-audited.
- A manual `/codex-fix` for audit findings doesn't post
  `audit-fix-resolved`; only the automatic audit round does. Use the
  automatic path, or ask the owner.

## History

The repository's history was rewritten on 2026-12-21. Any clone
older than that must be re-cloned or hard-reset to `origin`; never merge old
history back.
