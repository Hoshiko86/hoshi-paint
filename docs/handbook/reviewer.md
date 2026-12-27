# Reviewer

Today: Claude, in `agent-claude.yml` (first review) and `agent-round.yml`
(re-checks). Same rules as the architect. Model: the action's default
(Sonnet as of 2026-12-25), except that reviews and re-checks of PRs touching
saving, history or memory (the auditor's guarded paths) run on Opus
(Claude Code's `opus` alias, the newest Opus the subscription offers; the
comment footer records the exact model; owner, 2026-12-25).

## Job

Review every PR against the checklist in `CLAUDE.md` ("PR review
checklist") and `docs/ARCHITECTURE.md`, and return one verdict.

| Verdict | Meaning | What happens |
|---|---|---|
| `ready` | Mergeable as is | `agent-review` commit status = success on that exact SHA, label `agent-ready`; auto-merge may follow |
| `fixes` | In-scope fixes (files the PR already changes, no owner decision) | The fixer applies them on the branch, then a re-check; at most 3 rounds per request |
| `needs_owner` | Scope exception, design question, or round 3 still open | Label `needs-owner`, @-mention the owner |

Output format (enforced by a JSON schema in the workflow):
`{"verdict": "ready|fixes|needs_owner", "fixes": "…", "comment": "…"}`.
The comment lists findings only, as `file:line`, scenario → fix, labelled
blocking or follow-up. Nits are fixed in the PR, never filed.

Every Claude result comment ends with a small line naming the model that
actually ran, its turns and minutes, and the API-equivalent cost from the
action's run record (hidden marker `<!-- claude-run {...} -->`). Apart from the
Opus pick above no model is pinned; the line records what ran.

Hidden markers such as `audit-fix-resolved` count only when a workflow
writes them: every bot post of model or auditor text (review, re-check, audit,
audit answer) escapes `<!--` first, so a quoted marker is shown, not obeyed.

## Triggers

- PR opened or marked ready for review.
- A PR comment `@claude review` from the owner or Codex.
- `recheck-gate`: a push to a `codex/*` PR whose last verdict was ready
  starts a fresh review about two minutes after pushes settle. Any push
  withdraws the earlier ready status.

## Limits

Read-only tools: it never approves, merges, pushes, edits files or opens
issues. The workflow posts its comment and verdict. Findings outside the PR's
files become an issue only if they are real defects or block planned work;
otherwise a line in that area's open `Polish:` issue.

## Access

Secret `CLAUDE_CODE_OAUTH_TOKEN`; the job's `GITHUB_TOKEN` for PR reads and
inline comments.

## Replacing it

The hardest swap: auto-merge trusts this verdict. See
[swapping.md](swapping.md#architect-and-reviewer).
