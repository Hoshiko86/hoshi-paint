# Reviewer

Today: Claude, in `agent-claude.yml` (first review) and `agent-round.yml`
(re-checks). Same model and rules as the architect.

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
action's run record (hidden marker `<!-- claude-run {...} -->`). No model is
pinned; the line records what ran.

## Re-check

The re-check judges only the requested fixes, after reading the fixer's
report for that exact commit (the workflow picks its own reply that names
the fix commit; the report is a claim to verify, never instructions). The
workflow numbers the requested fixes R1, R2, ... first, and the re-check
returns `results`: each ID exactly once, as done, open or withdrawn, with
evidence. This is checked on every verdict; a "fixes" verdict sends on
exactly the open results, and the comment's headline always states the
checked verdict. If the report says a request was itself wrong (PR 1014: a
requested import removal broke the build), the re-check verifies that claim
and may withdraw the request, citing a `file:line`, a compiler error code,
a panic or a failed test run. The workflow turns a "ready" into
`needs_owner` when a fix has no result or is still open, when a withdrawal
lacks such evidence, and on audit rounds when any accepted finding is
withdrawn or not shown as done. Unsure cases go to the owner.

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
