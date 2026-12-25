# 0019. Parallel-friendly desktop files: catalogs, translations and UI state split by area

- Status: Accepted (2026-12-25)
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
  (`passes/lower_menus.rs`). A `Menu` can't be wrapped in a user
  component, and neither can its items (P1, #1006, 2026-12-25: "Menu can
  only be within … ContextMenuArea, Menu, MenuBar, SystemTrayIcon";
  "EditItems is not allowed within Menu").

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
2. **Checks** (`xtask/src/catalogs.rs`, extends ADR 0016 §7):
   - every locale has the same area files as en-US;
   - each file holds the same **base keys** as en-US's (plural suffixes
     stripped); each locale's plural forms are then checked against its own
     CLDR categories, as `localization.rs` does today (Russian needs
     `_few`/`_many`, Japanese has no `_one`);
   - **a base key may appear in only one area file**;
   - placeholders and access-key rules as today.

   These checks, plus the shortcut table's chord-uniqueness and round-trip
   tests (§7), run in **`cargo xtask test lint`**, so every PR runs them
   whatever crate it touches, and so does the merge step's re-check of the
   PR merged with current main (`agent-merge.yml` runs lint). Today desktop
   PRs run only `hoshi-desktop` tests and lint skips catalogs (audit F1,
   F2). Accepting this ADR approves adding these checks to lint; no
   workflow file changes. *(amended 2026-12-24: audit F1–F3)*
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
6. **Menus:** menus stay in `main-window.slint`, because P1 showed Slint
   1.18.1 rejects a `Menu` or its items inside a component. Their
   callbacks stay as they are: 63 of 64 items are already one line, and the
   dispatcher serializes by file, not line, so a `MenuCommands` global
   would not let two menu tasks run at once. A task that adds a menu item
   still serializes on `main-window.slint`; keep that edit small and pair
   it with the feature's other desktop work. *(amended 2026-12-25: P1
   result, audit F1)*
7. **Shortcut table per menu:** `shortcuts/table/<menu>.rs`, concatenated
   into `TABLE` in the same order (ADR 0011 keeps one dispatcher). Two PRs
   that each add a chord to a different table could pick the same chord,
   and dispatch would silently take the first; the uniqueness and
   round-trip tests therefore move into lint (§2) before the table splits.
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

- **Cost:** about 15–18 mechanical, behavior-preserving PRs. They serialize
  on the same files, so roughly two to three days of mostly Codex time with
  little feature progress, while core and controller work keeps running.
- **Translators** see eight files per language instead of one. Weblate
  handles this as one component per area file (ADR 0016 §11 setup gets
  eight components) *(unverified until the Weblate setup)*.
- **Risk:** a key moved to the wrong global shows empty text. The §2 checks
  and the existing catalog tests catch missing keys; smoke
  screenshots catch the rest.
- **Lint gets slower** by the catalog checks and two desktop unit tests
  (one extra `hoshi-desktop` test build in lint).
- **Afterwards:** two desktop features conflict only when they touch the
  same area, for example two tool-option features.

## Implementation slices

Every slice must build and pass on its own: it moves a consumer together
with what it consumes (loader registration, tests that `include_str!` a
catalog or parse a `.slint` file, Rust getters on moved globals). Each
issue lists those files after re-checking main. *(amended 2026-12-24:
audit F5)*

1. **P0 Recursive scanners** — `xtask/src/english.rs`,
   `xtask/src/accessibility.rs` · none · both walk `ui/` recursively, with
   a nested fixture test, before any `.slint` file moves (audit F4).
2. **P1 Slint check** — a compile test under `apps/desktop/tests/` · none ·
   can a `Menu` live in a component; result recorded here in §6.
3. **P2 Catalog directories + lint checks** — `locales.rs`,
   `xtask/src/catalogs.rs`, `xtask/src/main.rs` (lint),
   `tests/image_settings.rs`, `tests/layers_panel.rs` (both embed the
   catalogs today), `git mv` of the three catalogs to
   `i18n/<tag>/common.json` · P0 · loader merges files; §2 checks in lint;
   behavior same.
4. **P3 Catalog areas** — the catalog files, the loader list in
   `locales.rs`, the two tests above · P2 · keys moved by the §1 table; no
   text changes.
5. **P4 Rust key tables** — `localization.rs`, new
   `localization/keys/*.rs` · P3 · per-area `catalog_keys!`.
6. **P5–P11 Slint text globals** — one area per slice:
   `localization.slint`, the new `ui/text/<area>.slint`, the `.slint`
   files that use the area, its key table, and the Rust code and tests that
   read those getters or parse that Slint source (for example
   `localization.rs` tests, `shortcuts.rs` tests) · P4.
7. **P12–P14 State globals** — tool options, dialogs, layers first:
   `main-window.slint`, the area's `.slint`, its binder `.rs` and the tests
   that drive those properties · P5–P11.
8. **P15 Menus** — dropped (§6): no change needed.
9. **P16 Shortcut tables** — `shortcuts.rs`, new `shortcuts/table/*.rs`,
   `xtask/src/main.rs` (uniqueness and round-trip tests in lint) · P2.
10. **P17 Docs** — CLAUDE.md decision 4, AGENTS.md file hints, ADR 0016 §1
    status · P2–P16.

## Open questions

- Does Hosted Weblate's Libre plan count one component per file against
  the same project limits? (before the Weblate setup)
