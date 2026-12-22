# Dispatcher

Not an AI: `codex-dispatch.yml` runs `scripts/codex_dispatch.py`. Replacing
the implementer doesn't change it, apart from the command it posts.

## Job

Start the next queued Codex task as soon as a slot is free, never two tasks
whose files overlap.

## Rules (from the script's docstring)

- Queue: open `codex-task` issues labelled `codex-queue`;
  `codex-queue-first` ones first, then by issue number. Issues labelled
  `blocked`, `needs-owner` or `hold` wait.
- Capacity: repo variable `CODEX_MAX_RUNS` (default 4) runs of "Claude and
  Codex (issues)" at once.
- Overlap: the `## Files` of every `codex-running` issue plus the changed
  files of every open `codex/*` PR count as busy.
- Starting one swaps `codex-queue` for `codex-running` and posts
  `/codex-implement` with the owner token (`CODEX_TRIGGER_TOKEN`), so the
  issue workflow treats it as the owner's command.
- Holds everything while main's latest finished CI run failed or
  `CODEX_DISPATCH_PAUSED` is `true`. Pausing without the variable: remove the
  `codex-queue` labels.

## Triggers

After auto-merges, Codex runs and main CI (workflow_run), on queue labels,
by hand, and on a 15-minute schedule. GitHub doesn't reliably fire that
schedule, so the coordinator's hourly watchdog dispatches it when it has
been idle.

## Keep in mind

- Overlap hot spots: `shortcuts.rs`, `main-window.slint`, the i18n catalogs,
  `localization.rs`, desktop `lib.rs`. Catalog-key tasks run one at a time;
  controller `lib.rs` and desktop `workspace.rs` take one task each.
- `scripts/health_pipeline.py` imports the dispatcher's helper functions for
  the Agents page; renaming them breaks that page section.
- A task started by hand must also get `codex-running`.
- Keep at least two non-overlapping issues queued so slots don't idle.
