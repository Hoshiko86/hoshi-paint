# Implementer and fixer

Today: Codex (OpenAI) implements; Codex fixes, with Gemini as fallback.

## Implementer

**Job:** implement one `codex-task` issue, in exactly the issue's files, and
open a `codex/N-short-description` PR, ready for review (not draft), whose
body says `Closes #N` and carries the finish report. Rules: `AGENTS.md`
(scope, guardrails, verification, report). If the work needs another file, it
stops and asks on the issue.

**How it runs:** `/codex-implement` on an issue (posted by the dispatcher or
the owner) → `agent-answer.yml` → `agent-implement.yml`:

1. `implement` job: read-only token, no git credentials. Checks out `main`,
   runs Codex (`openai/codex-action`, model, effort and CLI version pinned in
   the workflow), uploads the changed files and report.
2. `publish` job: write token, checks nothing out. Refuses `.github/`
   changes, commits on top of current `main`, pushes `codex/N-…` and opens
   the PR with `CODEX_TRIGGER_TOKEN` so that review and CI start (pushes by
   `GITHUB_TOKEN` start no workflows).

A scope question gets one automatic architect answer and a fresh run; a
second question goes to the owner.

**Alternative:** Codex Cloud (ChatGPT plan) with the setup script
`bash scripts/setup-codex.sh` and the copyable hand-off blocks in
`CLAUDE.md`. Codex Cloud can't be resumed from issues.

**Access:** `OPENAI_API_KEY` (implement), `CODEX_TRIGGER_TOKEN` (publish).

## Fixer

**Job:** apply the reviewer's in-scope fixes (or the owner's `/codex-fix`,
`/gemini-fix` request, or accepted audit findings) on the PR branch, rerun
`AGENTS.md` §3 checks, report.

**How it runs:** `agent-codex.yml`, called by `agent-round.yml` or by a PR
comment. Same two-job split (read-only run, then a write job that pushes).
If Codex fails (for example out of quota), Gemini runs the same prompt: first
`gemini-4-hydrogen`, then `gemini-3.8-flash`, skipping a model whose daily
free quota is used up. The reply names which agent pushed and the tokens used.

**Access:** `OPENAI_API_KEY`, `GEMINI_API_KEY`.

## Replacing them

`AGENTS.md` and `GEMINI.md` already address "any coding agent". See
[swapping.md](swapping.md#implementer-and-fixer).
