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

## Known debt (refreshed 2026-12-01, evening)

Fixed since the 2026-11 audit: typed adapter errors, `ProjectError::Io` keeps
its source, `HandleKind` (#153), `FileAction` (#148), rail `ToolId` keys
(#147), canvas renders straight into Slint's buffer (#137), panel placement as
`PanelPlacement` (#163), `Tool::MoveShape` removed (#181), single-pass brush
coverage (#59).

1. **`Rc<RefCell<Workspace>>` + `Deref<Target = Controller>`**
   (`apps/desktop/src/workspace.rs`): with no tab open, mutations hit a hidden
   `empty` controller (which carries drawing settings, so a plain no-op would
   regress). RefCell re-entrancy risk. Plan: #146, then drop `Deref` caller by
   caller.
2. **Big hubs:** core `lib.rs` ~1,000 lines (inline test modules included),
   controller `lib.rs` ~650, desktop `lib.rs` ~440.
3. **One winit event filter per window:** `panel_windows.rs` owns it for the
   main and panel windows (#333). Anything else needing winit events must go
   through it, or it silently replaces the fade hooks.

## Task queue

Status lives in GitHub issues (`codex-task` label); this list is the plan.

- **Panels and layout (ADR 0008, ADR 0009; Paint.NET 5.2 parity, #287):**
  - Done: tool options bar (#249), panel rail (#271, order #291), Tools panel
    (#283), Colors wheel and More/Less (#250, #265, #267), Layers panel (#275),
    Layer Properties (#277), thumbnails and bottom toolbar (#290), owned
    windows on Windows/macOS (#294), frameless chrome (#307), Linux in-window
    panels (#315), in-window fading (#322), bounds in the bar and Shape
    Properties retired (#306, #330).
  - In progress: owned-window fading on Windows/macOS (#321, PR #333).
  - Next: Paint.NET corner defaults + remembered layout + Reset layout
    (ADR 0009 §4, §7), then Ctrl+Shift+F5–F8 panel reset (ADR 0011 slice 2).
- **Keyboard (ADR 0011, #11):** done: table (#339), main-window routing (#347).
  Next: panel windows + retire `FileShortcuts` (#350) → hints in tooltips and
  menus (slice 1d) → F5–F8 → tool letters → layer keys → view/image keys →
  selection keys → menu access keys (spike first).
- **Layers (#7):** done: Duplicate and Add above the current layer (#324,
  #334), no layer cap beyond memory (#342). Next: drag reordering, layer keys
  (ADR 0011 slice 4), blend modes.
- **Blend modes (ADR 0004):** the owner's Paint.NET 5.2 references are in
  `crates/hoshi-core/tests/fixtures/blend/paintnet/`; FP32 straight colour,
  round half-up (#348). Slice 1 (`BlendMode` + formulas, exact against the
  references) #349 → composite span → sampler → tile cache → layer property →
  `.hoshi` V3 → Layer Properties dropdown.
- **Brush engine (ADR 0010):** done: hardness (#316), spacing and single-pass
  coverage (#323), fill styles (#335). Next: controller settings + smoothing
  (#328) → tool options bar controls (slice 5). Later: brush types and a brush
  palette (Hoshi extra).
- **SEL epic #52 (ADR 0001):** done: polygon ops, `MaskStore`, `Selection`
  combine/mask, `Affine`, scanline masks, selection in committed state and
  history (#325), public selection commands (#336). Next: clip drawing to the
  selection (slice 5) → ActiveEdit → floating selection → Move Pixels, crop,
  clipboard → selection tools and marching ants.
- **TOOL epic #51 (ADR 0003):** remaining: #146 retire `empty`/`Deref`, then
  new tools (Line/Curve, Rounded Rectangle, Text, Gradient #24).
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
  commit.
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
  status, so it needs a new review. After merging it closes the issues the PR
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
