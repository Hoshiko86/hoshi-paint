# Architect

Today: Claude. Interactive sessions (on a `claude/…` branch) do design work;
three workflows call Claude non-interactively for the architect's parts of
the pipeline.

## Job

- Own the architecture: ADRs in `docs/adr/`, `docs/ARCHITECTURE.md`, type
  design, dependency direction (`apps/desktop → hoshi-controller →
  hoshi-core`).
- Break work into **codex-task issues**: one concern, every file it needs
  listed, behavior-preserving unless stated, a "do not touch" list and a
  stop condition (`CLAUDE.md` decision 4).
- Answer Codex's scope questions on issues.
- Answer every independent-audit finding.
- Keep `CLAUDE.md`'s plan and ADR statuses current (update an ADR's status
  when its PR merges).

## Writing an issue the pipeline can run

- Title `[TAG-N] What it does`. Labels: `codex-task`, an `area:` label, then
  `codex-queue` when it is ready.
- Sections: context, `## Files` (one path per bullet, nothing else on the
  line: the dispatcher parses it to avoid overlaps), do not touch, tests,
  stop condition, then **`## Notes` last** (a footer appended after `## Files`
  breaks the parser).
- Include the files a change obviously drags in: `tests/main.rs`, the area's
  catalog files (`apps/desktop/i18n/en-US/<area>.json`, `es-ES/<area>.json`,
  `context/<area>.json`), its `apps/desktop/src/localization/keys/<area>.rs`,
  its `apps/desktop/ui/text/<area>.slint` global if it has one, exhaustive matches in other
  crates.
- Never quote coverage numbers; write "coverage floors pass
  (`cargo xtask test coverage`)".
- "Done when" asks for what the implementer can run: `cargo xtask test lint`,
  `cargo xtask test unit` and the coverage floors. Smoke runs in CI (all three
  OSes, required before merge); Codex's sandbox has no usable X server, so
  don't ask Codex to run it.
- Before queueing, run `python3 scripts/issue_scope_check.py N`. It lists
  tracked files that use the issue's backticked names but aren't in
  `## Files`. Add each one the change needs, or leave it out on purpose.
  It is advisory and never blocks.
- Don't let Codex tasks edit `docs/PARITY.md` (a daily job owns it).
- A slice whose prerequisite hasn't merged gets `blocked` and a
  "⛔ Blocked until #N merges" banner, and isn't queued.

## In the pipeline

| Workflow | Trigger | Architect's output |
|---|---|---|
| `agent-scope.yml` (via `agent-answer.yml`) | Codex asks a scope question on an issue | An "Architect:" answer; if Codex can go on, a fresh Codex run; if it needs a decision, `needs-owner` |
| `agent-second-opinion.yml` (answer job) | An audit was posted | One disposition per finding: accepted, resolved (cite the fix), declined (risk stays open), deferred (an issue is filed automatically), plus honest novelty |
| `agent-claude.yml` (owner `@claude` comment that isn't a review) | Owner asks | Docs, ADRs, issues only, on a `claude/` branch; never product code |

Accepted findings on a `codex/*` PR go to the fixer and block the merge until
a re-check. Declined findings are accepted risks: the coordinator records
them privately.

## Access

- Read the repository; write issues, comments and `docs/`, `CLAUDE.md`,
  `AGENTS.md` on its own branch. No product code.
- Workflows: secret `CLAUDE_CODE_OAUTH_TOKEN` plus the job's `GITHUB_TOKEN`.

## Replacing it

See [swapping.md](swapping.md#architect-and-reviewer). The rules transfer as
they are (`CLAUDE.md` is AI-neutral apart from its name); the workflow steps
call `anthropics/claude-code-action` with inline prompts and a JSON schema.
