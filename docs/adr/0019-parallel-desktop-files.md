# 0019. Parallel-friendly desktop files: catalogs, translations and UI state split by area

- Status: Proposed
- Date: 2026-12-24
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0016 §1 (amends "one file per locale"), ADR 0011 (shortcut
  table), ADR 0006 (Slint), CLAUDE.md decision 4 (task file lists),
  `scripts/codex_dispatch.py` (file-overlap rule), `xtask/src/catalogs.rs`

## Context

- **The dispatcher starts a Codex task only if its `## Files` list shares no
  file with a running task** (`codex_dispatch.py`). That rule is right: it
  keeps PRs from conflicting. But almost every desktop feature lists the
  same files:
  - `apps/desktop/i18n/en-US.json`, `es-ES.json` and `context.json` (one
    flat catalog per locale, 521 lines each on 2026-12-24)
  - `apps/desktop/src/localization.rs` (1,613 lines; one `catalog_keys!`
    table and `REQUIRED_KEYS`)
  - `apps/desktop/ui/localization.slint` (one `Translations` global, 391 lines)
  - `apps/desktop/ui/main-window.slint` (1,047 lines; 297 properties and
    callbacks, most of which only forward state to a child component)
  - `apps/desktop/src/shortcuts.rs` (`TABLE`) and `docs/MENUS.md`
- **Effect, 2026-12-23/24:** on most hours overnight, one or two of the four
  approved Codex slots ran; desktop slices (PASTE-7, SELJSON-3, IMPORT-2,
  BUCKET-4, SEL-14, MOVE-2) queued behind each other on these files, while
  the code-split backlog ran dry. Most remaining Paint.NET parity work
  (menus, dialogs, tool options, effects UI) is desktop work.
- Slint facts (1.18.1 source, checked 2026-12-24): a component can read and
  write any `global`, and Rust reaches each with `ui.global::<Name>()`; a
  global cannot span files. `MenuBar` must be a direct child of the `Window`
  (`passes/lower_menus.rs`). Whether a `Menu` can be wrapped in a user
  component is *(unverified)*.

## Decision

1. **Catalogs: one directory per locale, one file per area** (amends ADR
   0016 §1). `i18n/<tag>/<area>.json` and `i18n/context/<area>.json`,
   flat i18next v4 JSON as before. The loader merges a locale's files at
   compile time (`include_str!` per file). Areas, by key prefix:

   | Area | Keys |
   | --- | --- |
   | `menus` | `menu_*` |
   | `history` | `history_*` |
   | `errors` | `error_*`, `clipboard_*` |
   | `tools` | tool names, `hint_*`, `picker_*`, `flood_*`, `brush_*`, `pattern_*`, `line_*`, `cap_*`, `select_*`, `shape_*` |
   | `dialogs` | `image_*`, `anchor_*`, `resample_*`, `save_*`, `file_*`, prompts |
   | `layers` | `layer_*` |
   | `colors` | `color_*`, `palette_*`, `swatch_*`, `screen_*` |
   | `common` | everything else (OK, Cancel, units, key names) |

   A new area is a new file plus one loader line.
2. **Checks** (`xtask/src/catalogs.rs`, extends ADR 0016 §7): every locale
   has the same files and the same keys per file as en-US; **a key may
   appear in only one file**; placeholders, plurals and access-key rules as
   today.
3. **Rust key tables per area:** `localization/keys/<area>.rs`, each with
   its own `catalog_keys!` list; `REQUIRED_KEYS` is their concatenation and
   `apply` calls each area in turn. `localization.rs` keeps `Localizer`.
4. **Slint text per area:** one global per area (`MenuText`, `HistoryText`,
   `ErrorText`, `ToolText`, `DialogText`, `LayerText`, `ColorText`) in
   `ui/text/<area>.slint`. `Translations` keeps the shared helpers
   (`styled`, `hinted`) and `common` keys.
5. **UI state per area instead of pass-through properties:** child
   components read and write area globals (`ToolOptionsState`,
   `DialogState`, `LayerPanelState`, …) in `ui/state/<area>.slint`; Rust
   sets them with `ui.global::<…>()`. `main-window.slint` keeps the window,
   layout, `MenuBar` and the prompt overlays. A new tool option then touches
   the options bar, its state global and its binder, not the main window.
6. **Menus:** if slice 1 shows a `Menu` can live in a component, each
   top-level menu moves to `ui/menus/<menu>.slint`. If not, menus stay in
   `main-window.slint` and every item calls a `MenuCommands` global
   callback, so an item is one line.
7. **Shortcut table per menu:** `shortcuts/table/<menu>.rs`, concatenated
   into `TABLE` in the same order (ADR 0011 keeps one dispatcher).
8. **Task rule:** issues list the area files they touch, not the whole set.
   CLAUDE.md decision 4's "files a change drags in" list is updated when the
   split lands.

## Alternatives considered

- **Let the dispatcher overlap on "append-only" files.** No code churn, but
  conflicts move to merge time: two PRs adding catalog keys next to each
  other touch the same lines, so they'd stop at `needs-owner` or need a
  merge round. It would also change a merge-path gate. Rejected.
- **Accept serial desktop work.** No cost now, but 1–2 runs for the rest of
  desktop parity (most of the remaining work).
- **Slint `@tr` / gettext.** Rejected in ADR 0016 for migration cost; it
  would not remove the `main-window.slint` bottleneck either.

## Consequences

- **Cost:** about 12–15 mechanical, behavior-preserving PRs. They serialize
  on the same files, so roughly two to three days of mostly Codex time with
  little feature progress, while core and controller work keeps running.
- **Translators** see eight files per language instead of one. Weblate
  handles this as one component per area file (ADR 0016 §11 setup gets
  eight components) *(unverified until the Weblate setup)*.
- **Risk:** a key moved to the wrong global shows empty text. The §2 checks
  and the existing catalog tests catch missing keys; smoke
  screenshots catch the rest.
- **Afterwards:** two desktop features conflict only when they touch the
  same area, for example two tool-option features.

## Implementation slices

1. **P1 Slint check** — a compile test under `apps/desktop/tests/` · none ·
   can a `Menu` live in a component; result recorded here in §6.
2. **P2 Catalog directories** — `locales.rs`, `xtask/src/catalogs.rs`,
   `git mv` of the three catalogs to `i18n/<tag>/common.json` · none ·
   loader merges files; duplicate-key check; behavior same.
3. **P3 Catalog areas** — the catalog files only · P2 · keys moved by the
   §1 table; no text changes.
4. **P4 Rust key tables** — `localization.rs`, new `localization/keys/*.rs`
   · P3 · per-area `catalog_keys!`.
5. **P5–P11 Slint text globals** — one area per slice:
   `localization.slint`, the new `ui/text/<area>.slint`, the `.slint`
   files that use the area, its key table · P4.
6. **P12–P14 State globals** — tool options, dialogs, layers first:
   `main-window.slint`, the area's `.slint` and binder `.rs` · P5–P11.
7. **P15 Menus** — per §6 · P1, P12–P14.
8. **P16 Shortcut table** — `shortcuts.rs`, new `shortcuts/table/*.rs` ·
   none · can run any time.
9. **P17 Docs** — CLAUDE.md decision 4, AGENTS.md file hints, ADR 0016 §1
   status · P2–P16.

## Open questions

- Can a `Menu` element live inside a user component in Slint 1.18.1? (P1)
- Does Hosted Weblate's Libre plan count one component per file against
  the same project limits? (before the Weblate setup)
