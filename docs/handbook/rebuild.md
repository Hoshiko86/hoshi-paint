# Rebuilding the factory

Everything the code doesn't hold, and the order to restore it. Values of
secrets are never written down anywhere; the owner re-creates them from the
providers' consoles.

## 1. Repository

- `Hoshiko86/hoshi-paint`, public, default branch `main`.
- Merge buttons: squash on (auto-merge uses squash); "Allow auto-merge" and
  "Automatically delete head branches" on. (`GITHUB_TOKEN` merges don't
  trigger branch deletion, so `branch-cleanup.yml` exists for leftovers.)
- Actions enabled, with "Allow GitHub Actions to create and approve pull
  requests" on (`paintnet-references.yml` and fallbacks open PRs with
  `GITHUB_TOKEN`).
- Keep branches named `*-screenshots` and `codex-assets/*`: they host images
  used in issue and PR bodies.

## 2. Ruleset on `main`

One active branch ruleset, "main branch protections", target the default
branch:

- Restrict deletions.
- Block force pushes.
- Require status check `ci-ok` from GitHub Actions (not strict).
- Bypass: repository admin role, always.

`ci-ok` is the summary job in `ci.yml`; it fails if any CI job failed or was
cancelled, so it covers the macOS job.

## 3. Labels

| Label | Used by |
|---|---|
| `codex-task` | Issues written for the implementer |
| `codex-queue`, `codex-queue-first` | Dispatcher queue |
| `codex-running` | Dispatcher: Codex started, files busy |
| `blocked` | Waits on another PR; dispatcher skips |
| `hold` | Never auto-merge; dispatcher skips |
| `needs-owner` | Owner inbox; blocks auto-merge |
| `agent-ready` | Mirrors the reviewer's ready status |
| `second-opinion` | Ask the independent auditor |
| `area:core`, `area:controller`, `area:desktop` | Issue area |
| `accessibility`, `tech-debt`, plus GitHub's defaults | Triage |

The workflows add labels but don't create them: create these first.

## 4. Secrets (Settings → Secrets and variables → Actions)

| Secret | What it is | Used by | Needs |
|---|---|---|---|
| `CLAUDE_CODE_OAUTH_TOKEN` | Claude Code OAuth token from the owner's Claude subscription (`claude setup-token`) | reviewer, architect, auditor's answer step | Active subscription |
| `OPENAI_API_KEY` | OpenAI API key (billed per token) | implementer, fixer, auditor (openai) | Prepaid credit / spend limit on the OpenAI account |
| `GEMINI_API_KEY` | Google AI Studio key (free tier) | fixer fallback, auditor (gemini) | Free-tier quota |
| `CODEX_TRIGGER_TOKEN` | Owner's fine-grained PAT, this repository only | opens Codex PRs and pushes Codex fixes so review/CI start; dispatcher posts `/codex-implement` as the owner | Pull requests and Issues read/write; Contents read/write so Codex fix pushes start the PR's own CI (without write, fix pushes fall back to `GITHUB_TOKEN` and the ruleset can refuse the merge); check against the token's current settings |
| `OPENAI_ADMIN_KEY` | OpenAI admin key | dashboard AI spend (Costs API) | Read-only admin scope |
| `HEALTH_TRAFFIC_TOKEN` | Fine-grained PAT | dashboard traffic | Administration: read |
| `HOSHI_PROJECTS_TOKEN` | Classic PAT, `project` scope | `project-sync.yml` (manual) | See `docs/PROJECT_SETUP.md` |

Without `CODEX_TRIGGER_TOKEN` the pipeline still runs, but each Codex PR
needs the owner to comment `@claude review`, and the dispatcher can't start
tasks.

## 5. Variables

| Variable | Default | Purpose |
|---|---|---|
| `CODEX_MAX_RUNS` | 4 | Concurrent Codex runs |
| `CODEX_DISPATCH_PAUSED` | unset | `true` stops new starts |
| `SECOND_OPINION_PROVIDER` | `openai` | `openai`, `gemini`, `rotate` |
| `SECOND_OPINION_MODEL`, `SECOND_OPINION_GEMINI_MODEL`, `SECOND_OPINION_EFFORT` | workflow defaults | Auditor model and effort |
| `AI_ANTHROPIC_MONTHLY_USD`, `AI_GOOGLE_MONTHLY_USD` | unset | Dashboard fallbacks for flat plan prices (`docs/AI_COSTS.md` wins) |

## 6. Pages and the `health` branch

Settings → Pages → Deploy from a branch → `health`, `/ (root)`. Run
"Project health" once by hand (with `backfill_days` to rebuild history).
See [dashboard.md](dashboard.md).

## 7. Outside GitHub

- **Codex Cloud** (optional): environment on this repo, setup script
  `bash scripts/setup-codex.sh`; ChatGPT's GitHub connector installed.
- **GitHub Project** board: `docs/PROJECT_SETUP.md`.
- **Coordinator**: a chat agent with GitHub access, a private file store and
  a scheduler, loaded with this handbook and the private companion
  ([coordinator.md](coordinator.md)).

## Order

1. Repository settings, labels, variables.
2. Secrets (owner).
3. Ruleset.
4. Pages; run "Project health" and "Agents view" once.
5. Coordinator and its three recurring jobs.
6. Smoke test: queue one small `codex-task` issue and watch it go from
   `codex-queue` to an auto-merged PR. Check the Agents page shows it.
