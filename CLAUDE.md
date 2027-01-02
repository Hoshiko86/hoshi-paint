# CLAUDE.md — architect notes

Role split: **Claude** = architecture, type design, task breakdown, PR review.
**Codex** = implementation in a cloud sandbox, governed by `AGENTS.md`.
The owner works from a phone: keep replies short and scannable.

Deeper references: `docs/ARCHITECTURE.md` (quality gate — binding),
`.github/copilot-instructions.md`, `.github/pull_request_template.md`.
How the whole factory runs, role by role, and how to rebuild it or swap an
AI: `docs/handbook/` (untested as of 2026-12-22).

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
  tabs, each with its own `Controller`. Use `Workspace::active()` or
  `Workspace::active_mut()` to access the active tab’s controller.

## Decisions (keep consistent)

1. Errors: `thiserror` enums in libraries; text produced at the adapter/locale
   boundary. Migrating away from `Result<_, String>` file by file.
2. No `unwrap/expect` in non-test code; encode invariants in types instead.
3. No `Arc<Mutex>`; single-threaded UI with `&mut`; channels for background work.
4. Tasks for Codex: **one concern**, with **every file it needs listed** (no
   fixed file cap; owner, 2026-12-21), behavior-preserving unless stated, with
   explicit "do not touch" lists and a stop condition. Include the files a
   change obviously drags in (tests/main.rs, the area's catalog files for
   both locales and `i18n/context/`, its `localization/keys/<area>.rs`, its
   `ui/text/<area>.slint` global if it has one, exhaustive matches in other
   crates) so Codex doesn't stop to ask. Split by concern, not by file count.
5. Owner privacy: public text (files, commits, PR/issue bodies, comments, bot
   texts, dashboards) names the owner only as "the owner" or `@Hoshiko86`,
   never by name. PRs carry no "Requested by" line. Commits use the GitHub
   noreply address, never a personal email.

## Known debt (refreshed 2026-12-18)

Fixed since the 2026-11 audit: typed adapter errors, `ProjectError::Io` keeps
its source, `HandleKind` (#153), `FileAction` (#148), rail `ToolId` keys
(#147), canvas renders straight into Slint's buffer (#137), panel placement as
`PanelPlacement` (#163), `Tool::MoveShape` removed (#181), single-pass brush
coverage (#59), the hidden `empty` controller and product `Deref` (#146, #428),
and every 2026-12-02 review item: lint-enforced no-panic paths (#383), one
translation key table (#385), core `lib.rs` split to ~200 lines (#386), CI
planner ignores Markdown (#387).

1. **Panel hosts:** four near-identical floating hosts
   (ADR 0012 slice 4 done, dock code gone, #495); next, one generic
   host.
2. **Big hubs** (non-test lines, 2026-12-18): controller `lib.rs` ~780,
   `history_store.rs` ~770, `colors.rs` ~710, `resampling.rs` ~650,
   `panel_windows/owned.rs` ~640, `documents.rs` ~635, `shortcuts.rs` and
   `files.rs` ~610, `main-window.slint` ~950. Longest functions: desktop
   binders (`colors.rs` `bind_picker` ~400 lines, `image_settings.rs` `bind`
   ~270, `color_library.rs` `bind` ~180) and core `resampling::resize` ~260:
   refactor issues CLEAN-1–4 (#519–#522).
3. **One winit event filter per window:** `panel_windows/owned.rs` owns it for
   the main window and `panel_windows/fade.rs` owns it for panel windows
   (#333). Anything else needing winit events must go through those filters,
   or it silently replaces the fade hooks.
4. **Per-pixel CPU compositing** on every refresh: the main performance risk
   for big multi-layer images. Fix: ADR 0004 spans + tile cache, then
   dirty-tile redraw (ADR 0013: baseline #407; slice 2 #434; controller
   cache #479; desktop switch #488).

## Task queue

Status lives in GitHub issues (`codex-task` label); this list is the plan.

- **Panels (ADR 0012, #287): always float, snap, corner defaults.** Done:
  owned windows, frameless chrome, Linux in-window panels, fade rule (#365),
  `snap.rs` (#363), snapping on every OS (#376, #390), layout model (#380),
  always float (#381 = 4a), corner defaults + Reset Layout + Ctrl+Shift+F5–F8
  (#419), remember the layout (#432), 4b Tools (#452), snapped panels follow
  live and free panels stay put (#474), 4c History (#478), 4d Layers (#486),
  4e Colors (#490), 4f dock geometry removed (#495). Next: one generic
  panel host.
- **Keyboard and menus (ADR 0011, #11; `docs/MENUS.md`):** done: table,
  routing from every window, hints, F5–F8, Edit/View/Layers menus with their
  keys (#395, #400), tool letters (#404), menu access keys on Windows
  (slice 7, #467; Linux waits for Slint), selection keys Ctrl+A/D/I (#484),
  View → Pixel Grid in the canvas overlay (#503), layout-independent keys
  (slice 8, #505; owner's macOS native-menu check pending).
- **Layers (#7):** done: panel, properties, thumbnails, Duplicate, Add above,
  no cap, Layers menu (#400), Merge Down and Top/Bottom (#450, #477), drag
  reordering (#512). Next: blend modes.
- **Blend modes (ADR 0004):** done: `BlendMode` + formulas, exact against the
  owner's Paint.NET references (#351); FP32 half-up rounding (#348); the
  owner's 3-layer references (#378, PR 734); FP32 compositing rounded once
  (#1369). Next: layer blend property (#1378) → compositing and Merge Down
  use it (#1384) → `.hoshi` `BLND` chunk → Layer Properties dropdown.
- **Brush engine (ADR 0010):** done: hardness, spacing, fill styles,
  controller settings + smoothing (#366), tool options bar controls (#377).
  Later: pressure (ADR 0005), brush types and a brush palette (Hoshi extra).
- **SEL epic #52 (ADR 0001; roadmap comment on #52, 2026-12-08):** done:
  geometry, masks, selection in state and history, commands (#336), clipped
  commits and previews (#364, #379), `ActiveEdit` (#418), floating pixels 7a
  (#429), scale/rotate 7b (#441), marching ants (#453), Move Pixels tool in
  the controller and desktop (#454, #469), Rectangle Select in the controller
  (#468), Edit menu selection commands + keys (#484), Rectangle Select in
  the desktop, Erase/Fill/Crop to Selection (#751), Magic Wand in core
  (#774, #786), Ellipse Select in the desktop (#812). Next: see the open
  `codex-task` issues (Magic Wand desktop, Move Selection, clipboard, other
  selection tools).
- **TOOL epic #51 (ADR 0003):** New tools (Line/Curve,
  Rounded Rectangle, Text, Gradient #24). Line/Curve (ADR 0015): core
  geometry (#466), core live edit (#485), controller 3a (#498) and 3b
  (#501), desktop 4a (button, O, nubs, Finish; #515) and 4b (options bar;
  #540) done; only blend mode is left (waits on ADR 0004).
- **Editable text and shape layers (owner, 2026-12-27; Hoshi extra, after
  v0.0.0):** optional Photoshop-style layers, text first, then shapes, lines
  and paths; other layers stay pixels and pixel-only actions rasterize the
  layer as one undoable entry. Needs an ADR first; text needs the Text tool
  (#567). `.hoshi` v3 holds it later as a critical layer chunk, no bump. Open
  with the owner: "Undo reopens the last shape" and which objects matter most.
  See `docs/ROADMAP.md`.
- **Effects and adjustments (ADR 0002):** done: param schema, `PixelOp`,
  Invert Colors, Black and White, Brightness/Contrast in core (ADJ-1,
  #514). Next: slice 2 (Effect trait + SourceView + layer apply) → preview
  and commit → job runner → controller API → dialog → Adjustments menu.
- **Canvas performance (ADR 0013):** done: baseline (#407), tile signatures +
  `composite_tile` (#434), controller `CompositeCache` (#479), desktop on
  the cache + memory cap (#488), FP32 span (#1369). Next: GPU Slint renderer ADR
  (femtovg/skia) → wgpu evaluation. #12 needs the owner's reference hardware.
- **Release (ADR 0014):** done: license gate (#430), TRADEMARKS + DCO (#427),
  tag-driven unsigned release workflow (slice 2, #440). Next: macOS signing →
  Windows signing/Store → Flathub → update check.
- **Backlog:** web version via Slint WebAssembly (#326), after desktop parity.
- **Open PSD (owner, 2026-12-27; Hoshi extra, after v0.0.0):** Hoshi's own
  read-only reader, no PSD library (typed errors, no panics, `memory.rs`
  budget, fuzzed). Layers, names, opacity, visibility and mappable blend modes
  stay editable; masks, clipping, groups and text are baked; files with
  effects or adjustment layers offer the stored flattened image. CMYK/Lab wait
  on ICC-2/ICC-3 (#1149, #1150). Saving PSD is a separate, later decision. File
  slices PSD-1..6 only after v0.0.0 ships.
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
  recorded there before Codex continues. Issue-side automation
  (`agent-answer.yml`): the owner comments `/codex-implement` on an issue and
  Codex implements it in Actions (`agent-implement.yml`, `OPENAI_API_KEY`)
  and opens the `codex/N-…` PR; a Codex scope question (from Codex Cloud or
  that run) gets an architect answer (`agent-scope.yml`) and, if Codex can go
  on, a fresh Actions run with the answer. ChatGPT's connector ignores
  `@codex` on issues, so Codex Cloud can't be resumed automatically. PRs are
  opened with the owner's `CODEX_TRIGGER_TOKEN` when set, so review and CI
  start; otherwise the owner comments `@claude review`.
- Dispatcher (owner, 2026-12-21; `codex-dispatch.yml`,
  `scripts/codex_dispatch.py`): label a ready issue `codex-queue`
  (`codex-queue-first` jumps the line) and it gets `/codex-implement` as soon
  as fewer than `CODEX_MAX_RUNS` (default 4) Codex runs are going and its
  Files list shares no file with an open codex/* PR or a `codex-running`
  issue. It runs after every auto-merge, Codex run and queue label, and every
  15 min; it starts nothing while main's CI is red or
  `CODEX_DISPATCH_PAUSED` is `true`. Issues need a `## Files` section.
- **Codex hand-off text (owner, 2026-12-10):** whenever Claude gives the
  owner work for Codex, it gives `/codex-implement` to comment on the
  issue first; for Codex Cloud it repeats the full copyable block for each item,
  with N and the branch filled in (never a bare "Implement issue #N"). The
  three blocks:
  - New task: "Implement issue #N. Start from the latest main. Push to a
    branch named codex/N-short-description and open the pull request ready
    for review, not as a draft. The PR body must include "Closes #N" and the
    AGENTS.md section 4 finish report. If the work needs a file outside the
    issue's list, stop and ask on the issue instead of editing it."
  - After a scope approval: "Approved; see the architect comment on #N.
    Continue issue #N with those files added, and list them in the PR body.
    Push to codex/N-short-description and open the pull request ready for
    review, not as a draft."
  - Unpushed work: "Push your work for issue #N now to a branch named
    codex/N-short-description, rebased on the latest main, and open the pull
    request ready for review, not as a draft, with "Closes #N" and the
    AGENTS.md section 4 finish report."
- Issues never quote coverage numbers: write "coverage floors pass
  (`cargo xtask test coverage`)"; floors live in `xtask/src/coverage.rs`.

## PR review checklist

Blocking:
- [ ] Only the task's files changed (plus manifest if a dep was requested).
- [ ] Dependency direction intact; no Slint/OS types in core/controller.
- [ ] No new `unwrap/expect/panic/unreachable` outside tests.
- [ ] No new `Result<_, String>` or `.to_string()` error flattening.
- [ ] No new user-facing text in Rust (any crate): copy comes from the i18n catalogs of both locales.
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
  body names (`Closes #N`; GitHub didn't). If main moved since the PR's CI,
  it first merges current main into a scratch copy and runs `cargo xtask test
  lint`; a failure blocks the merge and adds `needs-owner`. Never auto-merged: other branches, PRs touching
  `.github/` or `docs/adr/`, PRs labelled `hold`, or conflicts. Everything
  else still merges only on the owner's ask.
- Independent auditor (owner, 2026-12-21; `agent-second-opinion.yml`, ADR
  0018): PRs that change `docs/adr/`, `.github/workflows/`, or the saving,
  history or memory paths, or get the `second-opinion` label, get an advisory
  audit from a guest provider (repo variable `SECOND_OPINION_PROVIDER`:
  `openai` default,
  `gemini`, or `rotate` weekly; models in `SECOND_OPINION_MODEL` /
  `SECOND_OPINION_GEMINI_MODEL`, effort in `SECOND_OPINION_EFFORT`). It never
  falls back to Claude; a failed run is "not evaluated". Each audit records
  provider, model, commit and policy version. Claude answers every finding:
  accepted, resolved (cite the fix), declined (risk stays open) or deferred
  (issue). Take the auditor seriously: don't defend a design by reflex.
  Advisory, except that findings Claude accepts on a `codex/*` PR go to Codex
  as a fix round and block the merge until re-checked; deferred ones are filed
  as issues automatically (owner, 2026-12-22). Any other gate needs the
  owner's explicit approval after an evaluation. A task that splits or adds
  a module on those paths also updates the workflow's path list, or the
  module drops out of the audit. The mandate in
  `.github/second-opinion/POLICY.md` is owner-controlled: never change it
  without the owner's approval.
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
