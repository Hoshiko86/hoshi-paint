# Factory handbook

> **Status: untested.** Written 2026-12-22 from the repository, its workflows
> and the operators' notes. No AI has yet run the factory from this handbook
> alone. Treat gaps as bugs: fix the page you were missing, in the same PR as
> whatever you were doing.

Hoshi Paint is built by a small "factory": the owner decides, AI agents
design, implement, review, audit and merge, and GitHub Actions wires them
together. This handbook says what each role does, so that:

1. **any role can be handed to a different AI** (or a person), and
2. **the whole factory can be rebuilt** if an account, a service or a
   configuration is lost.

The coding rules themselves are not repeated here. They live in
[`AGENTS.md`](../../AGENTS.md) (implementers), [`CLAUDE.md`](../../CLAUDE.md)
(architect and reviewer), [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)
(binding quality gate), [`docs/TESTING.md`](../TESTING.md) and the ADRs in
[`docs/adr/`](../adr/).

## The factory in one picture

```
 owner ──decides──> coordinator (chat with the owner, plans, threads, notes)
                        │ files issues (codex-task, ## Files)
                        v
             architect ──> issue ──label codex-queue──> dispatcher
                                                          │ /codex-implement
                                                          v
                                    implementer (Codex in Actions) ──> codex/N PR
                                                          │
   reviewer (Claude) <──────── PR opened ─────────────────┘
     │ verdict: ready / fixes / needs_owner
     ├─ fixes ──> fixer (Codex, Gemini fallback) ──> re-check (≤3 rounds)
     ├─ ready ──> auto-merge (green CI incl. macOS + code scanning)
     └─ needs_owner ──> label needs-owner, @Hoshiko86
   independent auditor (OpenAI or Gemini) ── advisory audit on guarded PRs
   dashboard (health branch, GitHub Pages) ── KPIs, Agents page, History
```

## Roles

| Role | Today | Page | Swap effort |
|---|---|---|---|
| Owner | @Hoshiko86 | [owner.md](owner.md) | n/a |
| Coordinator | Claude (claude.ai project) | [coordinator.md](coordinator.md) | Medium: needs its notes and scheduled jobs moved |
| Architect | Claude (sessions + `agent-scope.yml`) | [architect.md](architect.md) | Medium: rules are in `CLAUDE.md`; prompts are inline in workflows |
| Reviewer | Claude (`agent-claude.yml`, `agent-round.yml`) | [reviewer.md](reviewer.md) | High: verdict schema and action are Claude-specific |
| Implementer | Codex (`agent-implement.yml`) | [implementer.md](implementer.md) | Medium: rules in `AGENTS.md` are AI-neutral |
| Fixer | Codex, then Gemini (`agent-codex.yml`) | [implementer.md](implementer.md#fixer) | Low: already has two providers |
| Independent auditor | OpenAI or Gemini (`agent-second-opinion.yml`) | [auditor.md](auditor.md) | Low: provider is a repo variable |
| Dispatcher | Script (`codex-dispatch.yml`) | [dispatcher.md](dispatcher.md) | None: no AI |
| Dashboard | Script (`health.yml`, `agents.yml`) | [dashboard.md](dashboard.md) | None: no AI |

Cross-cutting pages:

- [operations.md](operations.md): known stalls and how to clear them.
- [rebuild.md](rebuild.md): everything outside the code (settings, ruleset,
  labels, Pages, secrets, variables, branches) and the rebuild order.
- [swapping.md](swapping.md): exactly what has to change to replace each AI.

## Public and private parts

This directory is public. It holds nothing personal, no secret values, no
accepted risks and no open security gaps. The owner keeps a private
companion (operator notes, scheduled-job prompts, the accepted-risk register,
account and billing details) outside the repository; its own README says how
to keep a copy. A rebuild needs both.

## Reading order for a new AI

1. This page, then the page for your role.
2. The rule files your page names (`AGENTS.md` or `CLAUDE.md`, and
   `docs/ARCHITECTURE.md`).
3. [operations.md](operations.md) before you touch the pipeline.
4. Open issues with `codex-task`, `needs-owner` or `blocked` labels for the
   current state. GitHub issues are the source of truth for status; the
   task queue in `CLAUDE.md` is the plan and can lag.
