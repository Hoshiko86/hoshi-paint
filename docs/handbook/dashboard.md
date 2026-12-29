# Dashboard

Not an AI. Public page at <https://hoshiko86.github.io/hoshi-paint/>, served by
GitHub Pages from the `health` branch. Full description: `docs/HEALTH.md`.

| Piece | Source | Refresh |
|---|---|---|
| KPIs (`health.json`, index) | `scripts/health.py`, `scripts/health_dashboard.html` | `health.yml` hourly; mutation score from `mutants.yml` (weekly, sharded) |
| Agents page (`agents.json`) | `scripts/health_agents.py`, `scripts/health_pipeline.py`, `scripts/health_agents.html` | `agents.yml` on agent/CI runs, comments, every 15 min |
| History page | `scripts/health_history.html` | with `health.yml` |
| Schedule page (`schedule.json`) | `scripts/health_schedule.py` (jobs and roles listed by hand), `scripts/health_schedule.html` | with `agents.yml` |
| AI costs | `docs/AI_COSTS.md` (owner-maintained), `OPENAI_ADMIN_KEY`, variables `AI_ANTHROPIC_MONTHLY_USD`, `AI_GOOGLE_MONTHLY_USD` | with `health.yml` |
| Traffic | `HEALTH_TRAFFIC_TOKEN` archives GitHub's 14-day traffic into `traffic.json` | with `health.yml` |
| Parity % | `docs/PARITY.md` | daily parity PR (coordinator job) |

The `health` branch is generated data with history (archived traffic,
first-seen price dates). It is not rebuilt from `main`; keep it, or accept
losing that history and run `health.yml` with `backfill_days` to rebuild
what GitHub still has.

Public page: no names, no accepted risks.
