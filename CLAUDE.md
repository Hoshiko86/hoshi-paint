# CLAUDE.md — architect notes

Role split: **Claude** = architecture, type design, task breakdown, PR review.
**Codex** = implementation in a cloud sandbox, governed by `AGENTS.md`.
The owner works from a phone: keep replies short and scannable.

Deeper references: `docs/ARCHITECTURE.md` (quality gate — binding),
`.github/copilot-instructions.md`, `.github/pull_request_template.md`.

## System shape

```
apps/desktop (Slint 1.18.1 desktop app, production — ADR 0006)
   └─> hoshi-controller (tools, gestures, viewport, colors; no UI deps)
          └─> hoshi-core (document, sparse COW tiles, history-on-disk, .hoshi I/O)
```

- Toolchain pinned 1.100.0, edition 2024. `--locked` everywhere. CI runs on
  Linux/Windows/macOS via `cargo xtask test <suite>` (`docs/TESTING.md`;
  smoke table in `xtask/src/smoke.rs`; coverage floors in
  `xtask/src/coverage.rs`: core 96%, controller 97%, desktop 82%). Test epic #63.
- One integration-test binary per crate (`tests/main.rs`, `autotests = false`):
  a task adding `tests/<area>.rs` must also list `tests/main.rs` in scope.
- Core: sparse 128×128 `Arc` copy-on-write tiles, ≤262,144 px/axis, global
  memory budget (`memory.rs`, static atomics), disk-backed compressed undo.
- Shapes: draw → adjust → commit; one history entry per commit.
- Desktop state: `SharedController = Rc<RefCell<Workspace>>`; `Workspace` holds
  tabs, each with its own `Controller`.

## Decisions (keep consistent)

1. Errors: `thiserror` enums in libraries; text produced at the adapter/locale
   boundary. Migrating away from `Result<_, String>` file by file.
2. No `unwrap/expect` in non-test code; encode invariants in types instead.
3. No `Arc<Mutex>`; single-threaded UI with `&mut`; channels for background work.
4. Tasks for Codex: **1–2 files each**, one concern, behavior-preserving unless
   stated, with explicit "do not touch" lists and a stop condition.

## Known debt (refreshed 2026-12-02)

Fixed since the 2026-11 audit: typed adapter errors, `ProjectError::Io` keeps
its source, `HandleKind` (#153), `FileAction` (#148), rail `ToolId` keys
(#147), canvas renders straight into Slint's buffer (#137), panel placement as
`PanelPlacement` (#163), `Tool::MoveShape` removed (#181), single-pass brush
coverage (#59).

1. **`Rc<RefCell<Workspace>>` + `Deref<Target = Controller>`**
   (`apps/desktop/src/workspace.rs`): the hidden `empty` controller. Plan #146:
   #382 (tabs share all settings; fixes brush settings resetting) → #388
   (Workspace owns the settings) → callers move to `Workspace` accessors →
   remove `Deref`/`empty`.
2. **Architecture review (2026-12-02):** layering, safety and errors are clean.
   Open items: 11 `unwrap`/`expect` outside tests plus lints (#383);
   hand-kept translation key lists (#385); core `lib.rs` ~1,000 lines (#386);
   four near-identical panel hosts (after ADR 0012 slice 4); CI planner runs
   everything for nested `.md` changes (#387).
3. **Big hubs:** `localization.rs` ~1,170, `main-window.slint` ~1,000,
   `selection.rs` and `history_store.rs` ~1,050, `panel_windows.rs` ~880.
4. **One winit event filter per window:** `panel_windows.rs` owns it for the
   main and panel windows (#333). Anything else needing winit events must go
   through it, or it silently replaces the fade hooks.
5. **Per-pixel CPU compositing** on every refresh: the main performance risk
   for big multi-layer images. Fix: ADR 0004 spans + tile cache, then
   dirty-tile redraw.

## Task queue

Status lives in GitHub issues (`codex-task` label); this list is the plan.

- **Panels (ADR 0012, #287): always float, snap, corner defaults.** Done:
  owned windows, frameless chrome, Linux in-window panels, fading only over
  the image while not hovered or dragged (#365), `snap.rs` (#363), Linux
  snapping (#376), layout model + `layout.json` (#380). Next: Windows/macOS
  snapping (#374) → remove docking (#381 = 4a, then one PR per panel, then
  cleanup) → wire the layout (startup restore, View → Reset layout) → one
  generic panel host.
- **Keyboard and menus (ADR 0011, #11; `docs/MENUS.md`):** done: table,
  routing from every window, hints in tooltips and menus, F5–F8 (#375). Next:
  Edit + View menus with zoom keys (#372) → Layers menu with layer keys
  (#373) → tool letters → selection keys → menu access keys (spike first).
- **Layers (#7):** done: panel, properties, thumbnails, Duplicate, Add above,
  no cap. Next: Layers menu (#373), drag reordering, Merge Down, blend modes.
- **Blend modes (ADR 0004):** done: `BlendMode` + formulas, exact against the
  owner's Paint.NET references (#351); FP32 half-up rounding (#348). Waiting
  on the owner's 3-layer exports (`middle.png`, #378) → composite span →
  sampler → tile cache → layer property → `.hoshi` V3 → Layer Properties
  dropdown.
- **Brush engine (ADR 0010):** done: hardness, spacing, fill styles,
  controller settings + smoothing (#366), tool options bar controls (#377).
  Later: pressure (ADR 0005), brush types and a brush palette (Hoshi extra).
- **SEL epic #52 (ADR 0001):** done: geometry, masks, selection in state and
  history, commands (#336), clipped commits (#364) and previews (#379). Next:
  ActiveEdit → floating selection → Move Pixels, crop, clipboard → selection
  tools and marching ants (then the Edit menu's selection items).
- **TOOL epic #51 (ADR 0003):** #146 (above), then new tools (Line/Curve,
  Rounded Rectangle, Text, Gradient #24).
- **Cleanup (architecture review):** #383 → #386; #385; #387.
- **Canvas performance:** dirty-tile redraw (needs core change tracking) → GPU
  Slint renderer ADR (femtovg/skia) → wgpu evaluation. #12 needs the owner's
  reference hardware.
- **Backlog:** web version via Slint WebAssembly (#326), after desktop parity.
- Decisions (owner): **Paint.NET 5.2 parity** is the goal (`docs/PARITY.md`,
  ADRs in `docs/adr/`); iPad/iOS after desktop parity. Color Picker tool samples
  the canvas like Paint.NET: left click → Primary, right → Secondary; default
  samples the current layer, Ctrl = Image (#166). Screen sampling is the Color
  Picker's **Screen** source (ADR 0009). Lost pointer capture / focus loss
  **commits** an active stroke; a failed stroke commit **discards** it (#77).
  Brush size is one shared toolbar value. Ctrl+Shift+Z = Layer Rotate/Zoom (not
  Redo). Esc commits live edits (Paint.NET). Invert Selection with nothing
  selected selects all (Paint.NET does nothing; owner, 2026-12-01). Fonts: all system fonts + a
  bundled curated open-font pack (OFL/Apache/UFL). **Slint is the production
  desktop toolkit, GPL-3.0 (ADR 0006)**; iPad toolkit open until the Apple-host
  checklist runs. Swatches live only in the Colors panel (2026-11-28). Floating
  Tools is two columns like Paint.NET (2026-11-30). No layer cap beyond memory
  (2026-12-01). Image-wide geometry commands clear the selection (ADR 0001 §4).
  Brush defaults: 75 % hardness, 15 % spacing (ADR 0010). Every shortcut hint
  ships in ADR 0011 slice 1; menu access keys wanted (slice 7). Paint.NET
  records every live shape adjustment in History; Hoshi keeps one entry per
  commit. Panels always float and snap to the workspace edges and other
  panels, not the image (ADR 0012); Reset layout lives in a new View menu.
  Panels fade only over the image, and only while not hovered or dragged.
  The Colors wheel keeps showing the current brightness (owner likes the
  dynamic look; Paint.NET shows full brightness).
- File later slices only when their prerequisites merge (keeps file refs true).
  If one must be filed early, add the `blocked` label plus a "⛔ Blocked until
  #N merges" banner, and don't assign it to Codex. On every PR refresh: when
  #N has merged, re-check the issue's file refs, then drop the label and banner.
- Workflow: Codex gets "Implement issue #N"; review and fixes run
  automatically on the PR (below; `.github/workflows/agent-*.yml`). Scope
  questions go to Claude as a comment on the issue; an approved extension is
  recorded there before Codex continues.
- Issues never quote coverage numbers: write "coverage floors pass
  (`cargo xtask test coverage`)"; floors live in `xtask/src/coverage.rs`.

## PR review checklist

Blocking:
- [ ] Only the task's files changed (plus manifest if a dep was requested).
- [ ] Dependency direction intact; no Slint/OS types in core/controller.
- [ ] No new `unwrap/expect/panic/unreachable` outside tests.
- [ ] No new `Result<_, String>` or `.to_string()` error flattening.
- [ ] No new user-facing text in Rust (any crate): copy comes from both i18n catalogs.
- [ ] No lazy `.clone()` of non-`Copy` data; no `Arc<Mutex>`; no new `Rc<RefCell>`.
- [ ] No `RefCell` borrow held across a call that can re-enter a callback.
- [ ] Document atomicity: failure leaves prior state; one history entry per edit.
- [ ] Behavior preserved (tests unchanged or strengthened, none ignored/deleted).
- [ ] fmt / clippy `-D warnings` / tests green on CI (all 3 OSes).

Follow-up (non-blocking): naming, fn length, missing doc comments, test gaps.

Nits are fixed in the PR, not filed (owner, 2026-11-18):
- Review loop (`agent-claude.yml`, no copy and paste): when a PR opens or
  leaves draft, or the owner or Codex comments `@claude review`, Claude posts
  one review and returns a verdict. In-scope fixes (files the PR already
  changes, no owner decision) go straight to Codex (`agent-codex.yml`), which
  pushes to the PR branch and starts CI; Claude then posts a re-check, and
  anything still open goes back to Codex (`agent-round.yml`). At most three
  rounds per request; after that, and for scope exceptions or design
  questions, it stops at "Needs the owner". Manual fix requests: a PR comment
  starting `/codex-fix`. If Codex fails (e.g. out of OpenAI quota), Gemini
  (`GEMINI_API_KEY`) runs the same prompt in the same read-only job; the
  reply names which agent pushed. `/gemini-fix` runs Gemini directly. Gemini
  tries gemini-4-hydrogen, then gemini-3.8-flash (free tier), skipping a model
  whose daily quota is used up.
- Auto-merge (owner, 2026-11-24; `agent-merge.yml`): a `codex/*` PR merges
  (squash) once Claude's review or re-check says ready (an `agent-review`
  commit status on that exact commit; the `agent-ready` label mirrors it) and
  CI succeeded on the same commit with no failed checks; it also waits (up to
  40 min) for code scanning (`codeql.yml`; the slow Rust analysis runs on a PR
  only when Rust sources or manifests change). A new push has no
  status, so it needs a new review: on a `codex/*` PR whose last verdict was
  Ready, `recheck-gate` starts it automatically two minutes after the last
  push; otherwise comment `@claude review`. After merging it closes the issues the PR
  body names (`Closes #N`; GitHub didn't). Never auto-merged: other branches, PRs touching
  `.github/` or `docs/adr/`, PRs labelled `hold`, or conflicts. Everything
  else still merges only on the owner's ask.
- Owner inbox: the `needs-owner` label (issues and PRs). Bots add it, with an
  @-mention, on "Needs the owner", a failed Codex run or merge conflicts;
  "ready" removes it. Claude adds it to any issue waiting on an owner
  decision. Saved search: `is:open label:needs-owner`.
- Never write `@codex…` in PR text or comments: ChatGPT's connector answers
  any such mention except `@codex review` from legacy Codex Cloud, which
  can't see our environment.
- Other owner `@claude` comments are architecture work (docs, ADRs, issues
  only; no product code).
- Findings outside the PR's files → an issue only if it is a real defect or
  blocks planned work; otherwise add a line to that area's open `Polish:` issue.

Review output: findings only, `file:line`, scenario → fix, label blocking/follow-up.
