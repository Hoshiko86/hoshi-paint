# Release roadmap

## Principles

Fast everyday editing, native shape tools, predictable interactions, and portable
document operations. Recreate the valued workflow with original implementation
and assets. Existing Paint.NET plugins are not binary compatible; useful effects
may become built-in features or be recreated through a future Wasm API.

Goal: **as much behavioral parity with Paint.NET 5.2 as possible** on Windows,
macOS and Linux, with original implementation and assets. The feature-by-feature
inventory is [PARITY.md](PARITY.md); cross-cutting designs are in [adr/](adr/README.md).
Desktop parity comes first; iPad/iOS follows it (the core stays platform-neutral).

Versions describe scope, not dates. Only v0.0.0 is a committed implementation
target; later scopes can change after usability and technical validation.

| Version | Outcome (Paint.NET parity areas) | Key ADRs | Release gate |
| --- | --- | --- | --- |
| 0.0.0 | Foundation: canvas, Paintbrush/Eraser, canvas Color Picker + Screen Picker, colors, layer panel, Shapes (Basic, Polygons & Stars and Arrows presets; owner, 2026-12-27), Gradient tool (two colors, smooth dithered output; owner, 2026-12-29), undo, PNG and `.hoshi` save | 0003, 0022, 0023 | Full acceptance scenario on Windows, macOS, Ubuntu |
| 0.0.1 | Stabilization: tech-debt issues, packaging, no data-loss defects | — | Reliable foundation scenario |
| 0.1.0 | Selections (Rectangle, Ellipse, Lasso, Magic Wand; Replace/Add/Subtract/Intersect/Invert), Move Pixels / Move Selection, Crop to Selection, Edit menu and clipboard (paste into new layer / new image, Copy Flattened) | 0001, 0005 | A basic select–move–crop–copy workflow passes |
| 0.2.0 | Painting tools: Pencil, Paint Bucket, Clone Stamp, Recolor, Line/Curve, Callout and Symbol Shapes presets and a grouped shape picker; tool blend/Overwrite; pen pressure (Windows, macOS; Linux best effort) | 0003, 0005 | Drawing and tool interaction specifications pass |
| 0.3.0 | Effect framework + all Adjustments (live preview, cancel, progress, selection clipping, Repeat Ctrl+F) | 0002 | Preview matches apply; cancellation preserves document |
| 0.4.0 | All built-in Effects categories (Artistic, Blurs, Distort, Noise, Object, Photo, Render, Stylize, Color) | 0002 | Every effect has a deterministic reference test |
| 0.5.0 | Layers parity: 14 blend modes, FP32 compositing, Layer Properties, merge down, import from file, Rotate / Zoom, `.hoshi` v3 | 0004 | Blend-mode references within tolerance |
| 0.6.0 | Text tool (fonts, shaping, IME); View parity (rulers, units, grid); remaining file formats and color profiles; open Photoshop `.psd` with Hoshi's own read-only reader (a Hoshi extra) | 0005 | Representative artwork workflows pass |
| 0.7.0 | Wasm effect plugins (versioned API, limits, sample plugin); performance budgets, autosave/recovery | 0002 | External effect works on all desktop platforms |
| 0.8.0 | Accessibility, scaling, platform conventions, settings and shortcut parity | — | Platform accessibility and usability review |
| 0.9.0 | Beta: compatibility, signing, installers, documentation | — | Feature freeze and release checklist pass |
| 1.0.0 | Stable desktop editor and file format | — | Upgrade, support and compatibility policies published |
| 1.x | iPad/iOS: touch and Pencil interface, files, lifecycle recovery | 0005 | Real-device edit, background/resume, save/reopen pass |

## Delivery order

1. Write interaction specifications and record architecture decisions.
2. Build the document/history core and shape lifecycle, without a GUI dependency.
3. Evaluate UI candidates and validate an iOS build path before choosing a shell.
4. Implement canvas, colors, brush/eraser, layers, shapes, then file operations.
5. Validate the integrated workflow, package each desktop target, release.

## Already delivered ahead of plan

Implemented in the core or desktop app before their planned version:

- JPEG load and save, with quality setting and density metadata (0.1.0).
- Image Resize, Canvas Size, rotate 90°/180°, flip, and Flatten (0.1.0); see
  [IMAGE_MENU.md](IMAGE_MENU.md).
- Shape line styles (dash/dot variants) and fill patterns (0.2.0).
- Sparse 128×128 copy-on-write tiles, canvases up to 262,144 px per axis, and
  disk-backed compressed undo (0.6.0); see [LARGE_IMAGES.md](LARGE_IMAGES.md)
  and [DISK_HISTORY.md](DISK_HISTORY.md).
- Multi-document tabs ([DOCUMENT_MANAGEMENT.md](DOCUMENT_MANAGEMENT.md)),
  palettes ([PALETTES.md](PALETTES.md)), and a localization foundation
  (en-US and es-ES catalogs).

## Hoshi extras after v0.0.0

Beyond Paint.NET, so scheduled after v0.0.0 (owner, 2026-12-27):

- Path tool: a multi-point line you can bend and close (ADR 0021).
- Selections shaped like any Shapes preset, resizable and rotatable before
  they are made (ADR 0022 §3, proposal).

## Planned after v0.0.0: editable text and shape layers

Owner decision, 2026-12-27; a Hoshi extra in the direction of Paint.NET's own
[roadmap](https://paint.net/roadmap.html), which plans text layers after 6.0.

- Optional **text layers** first, then **shape layers** (shapes, Line/Curve,
  and the Path tool of ADR 0021), in the style of Photoshop: the objects stay
  editable after commit, and every other layer stays pixels.
- Until then, and in v0.0.0, committed shapes are pixels (`V0_0_0.md`).
- Pixel-only actions on such a layer (brushes, effects and adjustments, a Move
  Pixels selection that cuts an object, Merge Down, Flatten) turn it into
  pixels first, as one undoable History entry.
- `.hoshi` v3 needs no change now: objects travel later as a critical layer
  chunk (ADR 0020 §3), with the drawn pixels kept in the normal tiles.
- Text layers need the Text tool (#567) first. An ADR comes before any task is
  filed; nothing is filed until v0.0.0 ships.

## Current focus

As of 2026-12-18. Paintbrush and Eraser, the Layers panel and Line/Curve have
shipped. v0.0.0 still needs Rounded Rectangle
([#8](https://github.com/Hoshiko86/hoshi-paint/issues/8)) and the full
acceptance run on all three desktops
([#13](https://github.com/Hoshiko86/hoshi-paint/issues/13)). Work has already
moved ahead into later scopes: selections and Move Pixels (0.1.0), the
adjustment framework (0.3.0) and composite caching for blend modes (0.5.0).
The live plan is the task queue in [CLAUDE.md](../CLAUDE.md).

## GitHub management

Status lives in GitHub issues and
[Project #2](https://github.com/users/Hoshiko86/projects/2); these docs do not
track it. Milestones per release; issues for reviewable deliverables. Fields:
Status, Priority, Area, Platform, Target version. Statuses: Backlog, Ready, In
progress, In review, Done. Link PRs to issues and include validation evidence.

Each area with unfiled work has a tracker epic listing its slices and rough size
(2026-12-19): #561 Adjustments, #562 Effects, #563 layer blend modes, #564
clipboard, #565 painting tools, #566 shape presets, #567 Text, #568 pen pressure,
#569 View and Image polish, #570 file formats, #571 Settings, #572 iPadOS.
Selections stay in #52 and the tool framework in #51.

Labels in use: `codex-task`, `tech-debt`, `area:core`, `area:controller`,
`area:desktop`. Open tech-debt work lives in the
`Polish:` issues per area (#226 controller, #227 desktop), labelled `tech-debt`.

Each issue needs user behavior, exclusions, acceptance criteria, dependencies,
and validation. [BACKLOG.md](BACKLOG.md) maps planning IDs to issues.

Workflow: Claude designs, splits tasks, and reviews PRs; Codex implements them
(see [CLAUDE.md](../CLAUDE.md) and [AGENTS.md](../AGENTS.md)).
