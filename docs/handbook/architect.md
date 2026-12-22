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
- Include the files a change obviously drags in: `tests/main.rs`, both i18n
  catalogs, `REQUIRED_KEYS`, exhaustive matches in other crates.
- Never quote coverage numbers; write "coverage floors pass
  (`cargo xtask test coverage`)".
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
