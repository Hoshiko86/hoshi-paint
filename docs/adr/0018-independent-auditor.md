# 0018. Independent auditor: an advisory second provider on high-risk changes

- Status: Accepted (PR 737, 2026-12-21)
- Date: 2026-12-21
- Deciders: owner (approve), Claude (architect)
- Related: `.github/workflows/agent-second-opinion.yml`,
  `.github/second-opinion/POLICY.md`, `agent-claude.yml` (review loop),
  `agent-merge.yml` (auto-merge), CLAUDE.md ("Independent auditor")

## Context

Claude designs the architecture, writes the Codex tasks, answers Codex's
scope questions and reviews the implementation against its own design. Codex
can implement a flawed design correctly, Claude can confirm the match, and
every gate can pass. Two outside reviews on 2026-12-21 (Gemini from
notification emails, ChatGPT from the repository) found real defects that the
loop had missed, including a fail-open merge gate (PR 712). The owner had to
copy their reports between systems by hand.

The owner wants independent review built into the flow, proportionate to its
benefit, without becoming a second product to maintain, and without taking
focus from the v0.0.0 milestone (owner, 2026-12-21).

## Decision

1. **Where it runs.** A GitHub Actions workflow audits same-repository PRs
   that change `docs/adr/`, the agent pipeline (`.github/workflows/` and
   `.github/second-opinion/`, `scripts/codex_dispatch.py`; owner, 2026-12-21; renames count by their old path), or the code that keeps the
   user's work safe (the
   native format, history, memory, saving and the save orchestration in
   `documents.rs`), plus any PR given the `second-opinion` label. A PR that
   gains a guarded path in a later push is audited then, once; later pushes
   aren't re-audited unless the label is added again. A manual run audits
   the whole repository and opens an issue, also when it is not evaluated;
   Claude answers those issues by hand. Routine PRs are not audited.
2. **Independence.** The auditor is another provider: OpenAI or Google
   Gemini, chosen by the repo variable `SECOND_OPINION_PROVIDER` (`openai`,
   `gemini`, or `rotate` weekly). It never falls back to Claude, and never to
   the other provider mid-run. A run that fails is posted and recorded as
   **not evaluated**, never as a pass.
3. **Mandate.** The auditor's instructions live in
   `.github/second-opinion/POLICY.md`, versioned on its first line, and are
   read from `main`. The policy is **owner-controlled**: changes need the
   owner's explicit approval, and a PR touching `.github/` is never
   auto-merged. Limit: the audit runs on `pull_request`, so a PR that edits
   `agent-second-opinion.yml` itself changes how its own audit is run (the
   prompt, the provider). Treat the audit of such a PR as untrusted; only the
   owner merges it. Running the orchestration from `main` instead
   (`pull_request_target`) would hand repository secrets to a job reading
   untrusted PR content, a larger risk than the one it removes.
4. **Audit record.** Every audit comment carries the provider, model, audited
   commit SHA, policy version and run link, as visible text and as a
   machine-readable HTML comment.
5. **Dispositions.** Claude answers every finding with exactly one of:
   - *accepted*: right; will be fixed; the risk is open until then;
   - *resolved*: the risk is already addressed (cite the code);
   - *declined*: the advice is not taken; the risk stays open and recorded;
   - *deferred*: right, but later, with an issue (a deferral without an
     issue yet is counted separately as "issue not filed"). A deferral
     whose fix is the owner's call is marked `owner`: no issue is filed,
     the PR (or audit issue) gets the `owner-decision` label, and the owner's own sessions
     take it from there (owner, 2026-12-27).
   Declined and resolved are counted separately: declining advice never
   counts as removing the risk. A declined high or medium finding mentions
   the owner, who decides. In the same first answer Claude records whether
   each finding was new to it: *new and valid*, *new but invalid*, *already
   known* (must cite the issue, ADR or code line; uncited counts as unclear)
   or *unclear*. This is self-reported, never edited afterwards, and shown as
   such. Novelty alone doesn't show value; the owner spot-checks the
   "new and valid" findings, each linked to its audit comment.
6. **Authority.** Advisory, with one owner-approved gate (2026-12-22). The
   auditor itself sets no commit status and adds no label: its
   `independent-audit` check is ignored by the auto-merge and by Claude's
   review, so even a crashed audit only shows up as "not evaluated". But a
   finding **the architect accepts** on a `codex/*` PR is fixed before merge:
   the answer step posts an `audit-fix-request` marker, sets `agent-review`
   to failure on the audited commit and removes `agent-ready`. If Claude's
   own review of that commit was Ready, the findings go to Codex as one final
   fix round (`agent-round.yml`); otherwise the PR goes to the owner.
   `agent-merge` refuses to mark ready or merge from that marker until a
   Ready audit re-check posts `audit-fix-resolved`, across later commits.
   Deferred findings without an issue are filed automatically (label
   `second-opinion`), once per PR, commit and finding. Any wider gate still needs
   the owner's explicit approval after an evaluation (§7).
7. **Evaluation.** After a few weeks of audits, Claude summarizes for the
   owner: audits run and not evaluated, findings by severity, dispositions,
   self-reported novelty, cost per audit where the provider reports it,
   and how many accepted or deferred findings were real defects. The owner
   then decides whether to keep, change, widen or stop it.
8. **Configuration.** Models and OpenAI reasoning effort come from repo
   variables (`SECOND_OPINION_MODEL`, `SECOND_OPINION_GEMINI_MODEL`,
   `SECOND_OPINION_EFFORT`), so switching needs no code change.

## Alternatives considered

- **Pasting reports into the conversation by hand.** Works, but costs the
  owner time and leaves no record tied to the commit.
- **A second reviewer on every PR.** Cost and noise without evidence it helps;
  routine changes already have CI, coverage floors, mutation testing and
  Claude's review.
- **Blocking on the auditor from day one.** Rejected until there is evidence
  of its accuracy (§6–7).
- **Automated disagreement resolution (rounds between auditor and
  architect).** Deferred: start with structured findings and one architect
  answer.

## Consequences

- API cost per audited PR on the owner's OpenAI key, or the Gemini free tier,
  whose daily quota can leave some PRs not evaluated.
- One workflow, one policy file and this ADR to maintain; nothing else until
  the evaluation.
- The architect's answers become a visible record the owner can check.

## Implementation slices

1. The workflow and policy file (PR before this ADR, so this ADR is the
   auditor's first substantive audit).
2. After the evaluation, if the owner wants it: dashboard counts from the
   machine-readable comments.

## Open questions

- Which OpenAI model the owner's account should use (set
  `SECOND_OPINION_MODEL`; the default is the pinned Codex model).
