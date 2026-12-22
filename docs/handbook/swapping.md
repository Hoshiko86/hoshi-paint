# Swapping an AI

What has to change to hand a role to another AI. Nothing here has been done
yet; each swap is a PR the owner reviews (it touches `.github/`, so it never
auto-merges), merged while no Codex run is in flight.

## Names wired into the system

The following depend on today's names and would need to change or be
renamed together, whatever the swap:

- **Workflow names** are matched by string: "Claude and Codex (issues)"
  (`codex_dispatch.py` counts its runs), "Claude (architect and reviewer)",
  "Desktop canvas and core" (CI), in `scripts/health_agents.py`,
  `scripts/health_pipeline.py`, `scripts/health.py`, `agents.yml`,
  `agent-merge.yml`, `ci-requeue.yml`.
- **Commands and markers**: `@claude review`, `/codex-implement`,
  `/codex-fix`, `/gemini-fix`, branch prefix `codex/`, the `agent-review`
  status, HTML markers (`second-opinion-dispositions`, `audit-fix-request`,
  `audit-fix-resolved`). Renaming any of them means updating every workflow,
  the dashboard scripts and their tests (`scripts/test_*.py`), `AGENTS.md`,
  `CLAUDE.md` and this handbook in one PR. Keeping the old names with a new
  AI behind them is the cheaper option.
- **Rule files**: `CLAUDE.md` (architect and reviewer), `AGENTS.md` (all
  coding agents), `GEMINI.md` (points to `AGENTS.md`),
  `.github/copilot-instructions.md`. A new AI that reads a different file
  name gets a one-line pointer file, like `GEMINI.md`.

## Architect and reviewer

Today: `anthropics/claude-code-action` with `CLAUDE_CODE_OAUTH_TOKEN` in
`agent-claude.yml` (review + owner `@claude` requests), `agent-round.yml`
(re-check), `agent-scope.yml` (scope answers) and the answer step of
`agent-second-opinion.yml`.

To swap:

1. Replace each action step with the new AI's CLI or action. Keep each
   step's contract:
   - review/re-check returns `{"verdict","fixes","comment"}` (schema in the
     step's `--json-schema`);
   - scope answer returns the decision the caller reads (see
     `agent-scope.yml` outputs);
   - audit answer returns `{"findings":[{id, severity, disposition,
     novelty, …}], "comment"}`.
2. Keep the tool limits: reviewer read-only; architect may edit only
   `docs/`, `CLAUDE.md`, `AGENTS.md` on its own branch.
3. Move the prompts, which are inline in those workflows, with the rules
   they point to.
4. Add the new provider's secret; remove `CLAUDE_CODE_OAUTH_TOKEN` when
   nothing uses it.
5. The auditor must stay a different provider from the reviewer (ADR 0018).
   If the reviewer becomes OpenAI or Gemini, change the auditor's provider
   list and the ADR.

## Implementer and fixer

Today: `openai/codex-action` (model, effort, CLI version pinned) in
`agent-implement.yml` and `agent-codex.yml`; Gemini via
`google-github-actions/run-gemini-cli` as the fixer fallback.

To swap: replace the run step in the read-only `implement` job of each
workflow. Keep the split (read-only run, then a write job that checks
nothing out), the uploaded artifact layout (changed files + report), the
`.github/` refusal and the finish report. The fixer already shows how a
second provider plugs in. Codex Cloud hand-off blocks in `CLAUDE.md` would go.

## Independent auditor

Set `SECOND_OPINION_PROVIDER`. A third provider needs a branch in the
workflow's `pick` step and a run step.

## Coordinator

No code change. Move the private companion (notes, scheduled-job prompts,
risk register) to the new agent, give it GitHub access and a scheduler, and
re-create the three recurring jobs ([coordinator.md](coordinator.md)).

## Dispatcher and dashboard

No AI. Only the names above.
