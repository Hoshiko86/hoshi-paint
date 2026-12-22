# Owner

The owner (@Hoshiko86) is the only person in the factory. Every AI works for
the owner, and only the owner's own words approve a step that can't be undone.

## Decides

- Product direction: Paint.NET 5.2 parity (`docs/PARITY.md`), then iPad.
  Recorded decisions live in `CLAUDE.md` ("Decisions (owner)") and the ADRs.
- Merges outside auto-merge: anything touching `.github/` or `docs/adr/`,
  any non-`codex/*` branch, any PR labelled `hold`. The owner says
  "merge N"; an AI may then merge N and nothing else.
- Gates: which checks are required, whether the auditor can block, how many
  Codex runs at once. The macOS test job stays a required check.
- The auditor's mandate (`.github/second-opinion/POLICY.md`).
- Accepted risks (kept privately, each with a follow-up date).

## Only the owner can do

- Create, rotate or delete secrets and repository variables
  ([rebuild.md](rebuild.md#secrets)).
- Edit the ruleset, Pages, and repository settings.
- Pay for and set limits on AI accounts.
- Hands-on testing on a real machine.

## Commands the owner uses

| Where | Text | Effect |
|---|---|---|
| Issue | label `codex-queue` (`codex-queue-first`) | Dispatcher starts Codex when a slot frees |
| Issue | `/codex-implement [codex/N-slug]` | Start Codex on this issue now |
| PR | `@claude review` | New review (also retries a stalled merge) |
| PR | `/codex-fix …` / `/gemini-fix …` | Ask the fixer for specific changes |
| PR | label `hold` | Never auto-merge |
| PR | label `second-opinion` | Ask the independent auditor |
| Repo variable | `CODEX_DISPATCH_PAUSED=true` | Stop new Codex starts |

Never write `@codex` on GitHub: ChatGPT's connector answers it.

## Inbox

`is:open label:needs-owner` (issues and PRs). Bots add the label with an
@-mention when they stop for a decision, a failed Codex run or a merge
conflict.

## Privacy

Public text names the owner only as "the owner" or `@Hoshiko86`. Commits use
the GitHub noreply address. PR bodies carry no "Requested by" line.
