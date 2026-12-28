# Architecture Decision Records

ADRs record decisions that shape more than one task or crate. They sit under
the binding quality gate in [`../ARCHITECTURE.md`](../ARCHITECTURE.md) and the
implementer rules in [`../../AGENTS.md`](../../AGENTS.md). Where an ADR and
those documents disagree, the quality gate wins and the ADR must be amended.

| # | Title | Status | Unblocks (roadmap) |
| --- | --- | --- | --- |
| [0001](0001-selection-model.md) | Selection model | Accepted | 0.1.0 selections, pixel movement, crop |
| [0002](0002-effect-framework.md) | Effect and adjustment framework | Accepted | 0.3.0 adjustments, 0.4.0 effects, 0.7.0 Wasm |
| [0003](0003-tool-framework.md) | Tool framework and stable tool IDs | Accepted | 0.0.0 brush/eraser, 0.2.0 tools |
| [0004](0004-pixel-precision-blend-modes.md) | Pixel precision and blend modes | Accepted | 0.5.0 blend modes, layer properties |
| [0005](0005-platform-services.md) | Platform services | Accepted | 0.1.0 clipboard, 0.2.0 pressure, 0.6.0 text |
| [0006](0006-desktop-ui-toolkit.md) | Desktop UI toolkit: Slint | Accepted | Production desktop adapter (all versions) |
| [0007](0007-ui-theme.md) | Desktop UI theme: tokens, Light/Dark, theme files | Accepted | Contrast fix (#236), Light theme, community themes |
| [0008](0008-floating-panel-windows.md) | Floating panels: owned windows (Win/macOS), in-window (Linux/iPad) | Accepted | Panels stay with Hoshi, no taskbar entries, themed chrome |
| [0009](0009-workspace-layout.md) | Workspace layout: context bar, panel rail, four panels | Accepted | Tool options bar, Tools and Layers panels |
| [0010](0010-brush-engine.md) | Brush engine: hardness, spacing, fill styles, path smoothing | Accepted | Paintbrush/Eraser parity in the tool options bar |
| [0011](0011-keyboard-shortcuts.md) | Keyboard shortcuts: one table, one dispatcher, app-wide routing | Accepted | Paint.NET shortcuts from every window (#11) |
| [0012](0012-floating-panels-snapping.md) | Panels always float, with edge snapping instead of docking | Accepted | Paint.NET-style panels; amends 0008/0009 |
| [0013](0013-incremental-canvas-rendering.md) | Incremental canvas rendering: composite tile cache keyed by tile identity | Accepted | Painting and navigation cost the touched tiles, not the image |
| [0014](0014-release-distribution.md) | Release and distribution: free source and nightlies, paid signed builds | Accepted | Official signed builds for sale; GPL compliance; trademark policy |
| [0015](0015-line-curve-tool.md) | Line/Curve tool: a four-nub curve as its own live edit | Accepted | Straight/Spline/Bézier lines with caps and dashes, Paint.NET parity |
| [0016](0016-localization.md) | Localization: a language setting, more languages, live switching | Accepted | Language picker, plurals and number formats, Paint.NET's 37 languages (#32) |
| [0017](0017-accessibility.md) | Accessibility and universal design: seams built in from v0.0.0 | Accepted | Screen readers, keyboard-only use, UI scale, reduced motion, high contrast |
| [0018](0018-independent-auditor.md) | Independent auditor: an advisory second provider on high-risk changes | Accepted | Outside review of ADRs and persistence changes without copy and paste |
| [0019](0019-parallel-desktop-files.md) | Parallel-friendly desktop files: catalogs, translations and UI state split by area | Accepted | 3–4 desktop Codex tasks at once instead of 1–2 |
| [0020](0020-hoshi-v3-container.md) | `.hoshi` version 3: compressed tiles and room to grow | Accepted | Smaller files; blend mode, color profile, linear light and 16-bit without another format bump |
| [0021](0021-path-tool.md) | Path tool: a multi-point line you can bend and close (Hoshi extra) | Accepted | Outlines and closed fills with any number of points, after v0.0.0 |
| [0022](0022-shape-presets-and-shape-selections.md) | Shape presets made of straight lines, and selections from shapes | Accepted | 17 more Shapes presets in v0.0.0; any shape can become a selection (Hoshi extra) |
| [0023](0023-gradient-tool.md) | Gradient tool: a two-nub live edit with Paint.NET's seven types | Proposed | Gradient drawing with Color/Transparency modes and repeat modes; multi-stop gradients after v0.0.0 |

Suggested order of work: 0003 (unblocks DRAW-1 cleanly) → 0001 → 0004 → 0002 →
0005. 0001 and 0004 both touch `Layer`/`State`/history serialization; land
their core slices one at a time.

## Rules

- **Numbering:** four digits, never reused. File name `NNNN-short-slug.md`.
- **Status:** `Proposed` → `Accepted` (owner approves) → optionally
  `Superseded by NNNN` or `Deprecated`.
- **Amendments (owner, 2026-12-01):** an accepted ADR may be edited in place
  when the owner approves the change and it is **dated**. Add
  "amended (owner, YYYY-MM-DD): what" to the Status line, and mark each
  changed part "(amended YYYY-MM-DD)" with a one-line reason (example: ADR 0008
  §2). A decision that replaces most of an ADR is still a new ADR that
  supersedes it. Typo fixes need no date.
- **Scope:** one decision family per ADR, ≤ ~150 lines. Type sketches are
  illustrative; names may change in implementation, contracts may not.
- **Evidence:** claims about Paint.NET behaviour or third-party crates cite a
  source and the date checked. Unverified claims are marked *(unverified)* and
  listed under Open questions.
- **Slices:** every ADR ends with Codex-sized tasks (one concern, every needed
  file listed, explicit dependencies) that can be copied into `codex-task` issues.

## Shared constraints (apply to every ADR)

- Dependency direction: `hoshi-core` ← `hoshi-controller` ← desktop adapter.
  Core has no UI, OS, clock or thread dependency.
- No `Arc<Mutex>`/`RwLock` for shared state. UI is single-threaded with `&mut`.
  Background work uses `std::sync::mpsc` or `std::thread::scope` over disjoint
  tiles; workers read immutable `Arc` snapshots. A cancel flag may be an
  `Arc<AtomicBool>` (precedent: `screen_pick.rs`).
- Typed `thiserror` errors; no `unwrap`/`expect`/`panic!` in non-test code.
- Atomic edits: failure leaves the prior state; one user action = one history
  entry; previews never write committed pixels.
- Every pixel/scratch allocation reserves the global memory budget.
- CPU reference results are deterministic and independent of thread count.

## Template

```markdown
# NNNN. Title

- Status: Proposed
- Date: YYYY-MM-DD
- Deciders: owner (approve), Claude (architect)
- Related: issues, ADRs, docs

## Context
What forces the decision: current code, Paint.NET behaviour (cited), limits.

## Decision
The chosen design, stated decisively. Type sketches allowed.

## Alternatives considered
Each option with the reason it lost.

## Consequences
Positive, negative, and follow-up work.

## Implementation slices
1. **Slug** — files (1–2) · depends on · done when.

## Parity notes
Paint.NET features this unblocks, and known deliberate differences.

## Open questions
Decisions the owner must make; unverified facts to check.
```
