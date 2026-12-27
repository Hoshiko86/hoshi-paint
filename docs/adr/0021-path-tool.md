# 0021. Path tool: a multi-point line you can bend and close (Hoshi extra)

- Status: Proposed
- Date: 2026-12-27
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0015 (Line/Curve, reused stroker), ADR 0003 (tool IDs),
  ADR 0001 §5 (`ActiveEdit`, one live edit) and §4 (selection combine modes),
  ADR 0004 (blend modes), ADR 0011 (tool letters), ADR 0017 (keyboard-only
  use, hit tolerance), #51 (TOOL epic), #566 (SHAPES tracker)

## Context

- **Line/Curve stops at four nubs.** Paint.NET 5.2's [Line/Curve tool][lc]
  (checked 2026-12-27, revision 4 Mar 2026) shows "four control nubs" and has
  no way to add more; its [Tools window][tw] has no path or pen tool. Hoshi's
  `LineCurve` (ADR 0015) is a `Copy` value with `points: [Point; 4]`.
- **Construction-style drawing needs more points.** A path with any number
  of points, where each section
  can be straight or bent and the whole can be closed and filled, covers
  outlines that need many Line/Curve and Shapes passes today.
- **This is a Hoshi extra, scheduled after v0.0.0.** It adds a tool; it
  changes no Paint.NET behavior.
- **What exists to reuse:**
  - ADR 0015's flattener (`line_curve.rs` `flatten`, 0.1 px flatness) and its
    distance stroker with dashes and caps (`line_curve/prepared.rs`,
    `caps.rs`);
  - `PolygonSet::polygon` with `FillRule::NonZero`, which Lasso uses
    (`polygon.rs`);
  - `ShapeStyle` Outline / Fill / Both, `RenderOptions`, the shared width;
  - `ActiveEdit` with a captured `preview_clip`, and the controller's handle
    and drag plumbing.

## Decision

**1. A `Path` value type in core** (`crates/hoshi-core/src/path.rs`).

```rust
pub enum AnchorKind { Corner, Smooth, Auto }
pub struct Anchor {
    pub point: Point,
    pub handle_in: Option<Point>,  // None: the section on that side is straight
    pub handle_out: Option<Point>,
    pub kind: AnchorKind,
}
pub struct Path {          // fields private; checked constructors
    anchors: Vec<Anchor>,  // 1..=MAX_ANCHORS (4096), all coordinates finite
    closed: bool,
    style: ShapeStyle,     // Fill and Both only when closed
    start_cap: LineCap,    // open paths only
    end_cap: LineCap,
    rendering: RenderOptions,
}
```

- **Every section is a cubic Bézier** from one anchor to the next (and last
  to first when closed). A side with no handle uses its anchor as the control
  point, so a section with no handles is a straight line.
- **Corner:** handles move independently (or are absent). **Smooth:** the two
  handles stay on one line through the anchor; their lengths are free.
  **Auto:** handles are computed, not stored, from the neighbours with ADR
  0015's Catmull-Rom rule: an interior tangent is half the chord from the
  previous to the next anchor; at the ends of an open path it is the chord to
  the neighbour (the mirrored phantom point in `line_curve.rs`); a closed path
  wraps its neighbours. An open path of four Auto anchors therefore draws the
  same pixels as a Line/Curve Spline through the same points (tested in
  slice 2).
- **Edits are operations, not copies.** `PathEdit` names one change
  (`AddAnchor`, `MoveAnchor`, `MoveHandle`, `InsertAt { section, t }`,
  `Remove`, `SetKind`, `Close`, `Open`, `Transform(Affine)`, `SetStyle`).
  `Path::apply(&mut self, PathEdit) -> Result<(), PathError>` validates first,
  so a rejected edit leaves the path unchanged.
- **Inserting keeps the shape** (audit F2). `InsertAt` splits the section with
  de Casteljau and stores the new anchor as Corner with explicit handles. Any
  Auto neighbour whose computed handles would change becomes Smooth with its
  current handles frozen, so no other section moves. The guarantee is
  geometric, not pixel-exact: the flattener may subdivide the two halves
  differently, so tests bound the outline change (≤ 0.2 px, twice the
  flatness) rather than require identical pixels.

**2. Rasterize with the Line/Curve machinery, extracted once.**
- **Shared stroker:** a behavior-preserving slice moves ADR 0015's
  flattening, segment distance test, dashes and caps into
  `crates/hoshi-core/src/polyline_stroke.rs`. It takes the vertex list **and
  explicit start and end directions** (audit F4): Line/Curve's caps follow the
  control points (`line_curve.rs` `caps`), and two curves can flatten to the
  same vertices with different end tangents. Line/Curve calls it unchanged;
  its tests stay, plus nearly flat Bézier cases with off-axis handles.
- **Joins are round** (as Line/Curve today). Miter and bevel are later.
- **Long paths stay local.** Flattened segments are bucketed into 64 px cells,
  so a pixel tests only the segments near it, not all of them. The vertex
  list and cell index reserve the global memory budget.
- **Fill** (closed paths) uses the `NonZero` rule Lasso uses, so a loop that
  crosses itself fills solid, but **not** `PolygonSet`'s overlay: that
  allocates unreserved scratch and its output can grow with every crossing
  (audit F1). Instead each sample takes the winding number of the flattened
  edges in its cell bucket and row. Memory is the edge list and cell index,
  both reserved before any pixel work, and a failed reservation rejects the
  edit, leaving the live preview and the document as they were. Antialiased
  edges use the existing supersampling grid; fill patterns come from
  `RenderOptions`.
- **Caps** apply to open paths only. **Bounds** are the flattened box widened
  by the width and caps; nothing outside them is read or written.

**3. Its own live edit:** `ActiveEdit::Path(ActivePath { path, preview_clip })`
with `Document::{begin_path, adjust_path(PathEdit), cancel_path, commit_path}`:
one history entry per commit (`HistoryLabel::Path`), clipped to the
selection, the same layer write path as lines. Starting a path finishes any
other live edit first.

**4. Controller: a `Path` tool** (`ToolId::Path`, after `LineCurve`).
- **Build:** click adds a Corner anchor. Click and drag adds a Smooth anchor
  and pulls out its handles. Shift snaps the new section to 15°. Backspace
  removes the last anchor. Left button paints in Primary, right in Secondary
  (outline color; the fill takes the other), as Shapes do.
- **Close:** click the first anchor, or the Closed toggle. Closing enables
  Fill and Outline + Fill.
- **Edit (live):** drag an anchor or handle. Drag the middle of a section to
  bend it (its two handles move so the curve passes under the pointer).
  Ctrl+click a section inserts an anchor. Select an anchor and press Delete to
  remove it. Alt+click an anchor cycles Corner → Smooth → Auto. Drag the move
  handle to move everything; right-drag rotates about the centre (Shift:
  15°); arrows nudge the selected anchor, or the whole path when none is
  selected (Ctrl: 10 px).
- **Keys while a path is live** (audit F3): Delete and Backspace are Erase
  Selection and Fill Selection in both shortcut routes (`shortcuts/table/edit.rs`
  and the Edit menu in `main-window.slint`). While a Path is live, the Path
  tool takes them first in both routes (Delete with an anchor selected,
  Backspace while building), so the selection and history are untouched.
  With no anchor selected, Delete commits the path and then erases, as today.
- **Keyboard-only (ADR 0017):** Tab and Shift+Tab select the next and
  previous anchor; arrows move it. Hit targets use ADR 0017's tolerance.
- **Commit:** Enter, Esc (owner rule), Finish, a tool switch, or lost pointer
  capture (#77). **Clicking away does not commit**, unlike Line/Curve, because
  a click adds a point; a new path starts only after a commit.
- **Settings:** `ToolSettings.path { anchor_kind, closed, draw_mode,
  start_cap, end_cap }`. Width, dash, fill pattern and antialiasing are the
  shared settings.
- **Tool letter:** O cycles Line/Curve → Path → Shapes.

**5. Desktop:** the Path button next to Line/Curve; anchors drawn as handles
(the selected one highlighted), Bézier handles as a thin line with a dot; in
the options bar: new point kind, Closed, draw mode, caps, and the shared
width, dash, fill and antialiasing controls; Finish. Copy from both catalogs.

**6. Not in this ADR:** blend mode (ADR 0004, as for every tool), pressure,
miter/bevel joins, editing a path after commit, saving paths in `.hoshi`, and
SVG import/export.

## Alternatives considered

- **More nubs on Line/Curve:** changes a parity tool and its `Copy` type; the
  four-nub behavior is what Paint.NET users expect from it.
- **Spline-only points (no handles):** simpler, but corners and exact bends
  need handles. Auto anchors keep the simple case one click per point.
- **Offsetting into polygons for strokes:** more code than the distance test
  ADR 0015 already ships.

## Consequences

- **Positive:** outlines, logos and closed fills in one tool; the extracted
  stroker serves Line/Curve, Path, and later Shapes presets and Gradient
  guides; a path is a natural future source for selections.
- **Negative:** a third drawing live-edit kind (more match arms), and the
  first live edit with a heap value, so memory reservation matters.

## Implementation slices (filed as each prerequisite merges)

1. **PATH-1 shared stroker.** Move flatten, segments, dashes and caps from
   `line_curve.rs` / `line_curve/{prepared,caps}.rs` into `polyline_stroke.rs`;
   behavior-preserving, Line/Curve tests unchanged.
2. **PATH-2 core geometry and raster.** `Path`, `Anchor`, `AnchorKind`,
   `PathEdit`, `PathError`, Auto handles, de Casteljau insert, cell index,
   stroke and winding-number fill with reserved memory, `color_at` and
   `bounds`. New `path.rs` (+ `path/`),
   `lib.rs`, `tests/path.rs` + `tests/main.rs`. Tests: four Auto anchors equal
   Line/Curve Spline pixels; a straight corner path has exact coverage; a
   figure-eight fills solid; insert moves the outline ≤ 0.2 px and leaves
   other sections alone; rejected edits and a failed reservation change
   nothing; nothing outside `bounds()`.
3. **PATH-3 core live edit.** `ActiveEdit::Path`, begin/adjust/cancel/commit,
   clipping, `HistoryLabel::Path` (+ desktop history label map and both
   catalogs).
4. **PATH-4 controller.** 4a: `ToolId::Path` and its exhaustive matches,
   build, close, Backspace, commit rules, `ToolSettings.path`, and a query
   saying whether the live path takes Delete or Backspace. 4b: anchor and
   handle drags, section bend, insert, delete, kind cycling, move, rotate,
   nudge, Tab cycling.
5. **PATH-5 desktop.** 5a: button, O cycling, anchor and handle drawing,
   Finish, copy, and the Delete/Backspace precedence in both shortcut routes,
   tested so selected pixels and history stay unchanged. 5b: options bar; `docs/PARITY.md` lists Path as a Hoshi
   extra.
6. **PATH-6 selection from a closed path** (open question 2). It goes through
   `PolygonSet`, so it first bounds the crossing count and reserves the
   overlay's scratch and output (audit F1).

## Parity notes

- **Hoshi extra:** Paint.NET 5.2 has no path tool. Line/Curve is unchanged.
- **Consistent with Hoshi rules:** Esc commits, one History entry per commit,
  NonZero fill like Lasso.

## Open questions

1. **Tool letter (owner):** O cycling Line/Curve → Path → Shapes is the
   proposal. The alternative is a free letter, which Paint.NET may take later.
2. **Selection from path (owner):** a Make Selection button on the options bar
   that turns a closed path into a selection with the current combine mode,
   instead of painting it. Proposed as slice 6.
3. **Click-away (owner):** Line/Curve commits on a click outside it; Path
   cannot, since a click adds a point. Enter, Esc, Finish or a tool switch
   commit instead. Confirm this difference.

[lc]: https://www.getpaint.net/doc/latest/LineCurveTool.html
[tw]: https://www.getpaint.net/doc/latest/ToolsWindow.html
