# Independent auditor

Today: OpenAI (default) or Gemini, chosen by a repository variable. ADR 0018.

## Job

Find what the architect-reviewer chain is likely to miss, including flaws in
the design itself. Mandate: `.github/second-opinion/POLICY.md`
(owner-controlled; changes need the owner's explicit approval; bump its
version line).

## When it runs

`agent-second-opinion.yml`, on PRs from this repository that change
`docs/adr/`, `.github/workflows/`, `.github/second-opinion/`,
`scripts/codex_dispatch.py`, or the saving, history or memory code (the
exact path pattern is in the workflow's gate step), or that get the
`second-opinion` label; also by manual dispatch. Once per PR, not on
later pushes.

## Rules

- Advisory: sets no status and adds no label. Exception (owner): on a
  `codex/*` PR, findings the architect **accepts** go to the fixer and block
  the merge until a ready re-check (`audit-fix-request` /
  `audit-fix-resolved` markers).
- Never falls back to Claude. A failed run is "not evaluated".
- Each audit records provider, model, commit and policy version. The
  `audit-cost` job adds the Codex CLI's token count (`tokens`) once the audit
  job finishes; the dashboard shares OpenAI dollars to audits by that count.
  Gemini audits record no count. The job (`independent-audit-cost`) is
  bookkeeping: it never fails the PR, and agent-merge ignores it.
- The architect answers every finding (see [architect.md](architect.md));
  deferred findings are filed as issues automatically, except ones marked
  `owner` (the fix is the owner's call): those add the `owner-decision`
  label to the PR (or, for a whole-repository audit, its issue) instead;
  the owner's sessions find them with `label:owner-decision`.

## Configuration

| Variable | Values |
|---|---|
| `SECOND_OPINION_PROVIDER` | `openai` (default), `gemini`, `rotate` (weekly) |
| `SECOND_OPINION_MODEL` | OpenAI model |
| `SECOND_OPINION_GEMINI_MODEL` | Gemini model |
| `SECOND_OPINION_EFFORT` | default `high` |

Secrets: `OPENAI_API_KEY`, `GEMINI_API_KEY`; the answer step uses
`CLAUDE_CODE_OAUTH_TOKEN`.

## Replacing it

Already swappable between two providers by a variable. Adding a third means
a new branch in the workflow's `pick` step plus a run step for that CLI.
