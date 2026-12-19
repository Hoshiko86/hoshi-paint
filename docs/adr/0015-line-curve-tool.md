# 0015. Line/Curve tool: a four-nub curve as its own live edit

- Status: Accepted (owner, 2026-12-10); slice 1 shipped (#466), slice 2
  shipped (#485, 2026-12-17); slice 3 split: 3a (draw, nubs, move, commit)
  shipped (#498, 2026-12-17), 3b (rotate, nudge) shipped (#501,
  2026-12-18); slice 4 split: 4a (button, O cycling, nubs, Finish)
  shipped (#515, 2026-12-18), 4b (options bar) shipped (#540,
  2026-12-18). All slices shipped; blend mode waits on ADR 0004
- Date: 2026-12-08
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0003 (tool framework, `ToolId::LineCurve`), ADR 0001 §5
  (`ActiveEdit`, one live edit), ADR 0004 (blend modes), ADR 0010 (shared
  brush width), ADR 0011 (tool letters, O cycling), #8 (SHAPE-1 line),
  #51 (TOOL epic), `docs/PARITY.md` (Line/Curve row)

## Context

- **Line/Curve is the largest missing drawing tool** in `docs/PARITY.md`.
  Paint.NET 5.2's [Line/Curve tool][lc] (checked 2026-12-08, revision 4 Mar
  2026):
  - **Draw:** left-drag draws in the Primary color, right-drag in the
    Secondary. On release the line shows **four nubs** (start, two inner,
    end) and a move icon.
  - **Shape:** Straight, Spline (passes through every nub) and Bézier (first
    to last nub; the inner two pull the curve). Switching the type reuses
    the same four nubs.
  - **Options:** start and end caps (flat, two arrowheads, rounded), dash
    style, width, fill type, antialiasing, blend mode.
  - **Modifiers:** Shift snaps the drawing angle to 15°. Alt centres the
    line on the drag start. Right-drag rotates about the centre (Shift:
    15° steps). Arrow keys nudge 1 px (Ctrl: 10 px).
  - **Commit:** Enter, Finish, clicking outside the line's bounds, drawing a
    new line, or switching tools.
- **Hoshi's `Shape` doesn't fit a curve.** It is a rotated, flippable
  rectangle (`rendering.rs` `Shape { kind, x, y, width, height,
  rotation_degrees, flip_*, style, rendering }`), drawn by `RasterShape` with
  rectangle/ellipse distance tests. A curve is four free points.
- **What can be reused:** `LineStyle` dash patterns (lengths in multiples of
  the width), `FillPattern` with `pattern_color`, `RenderOptions.antialias`,
  `ActiveEdit` with a captured `preview_clip` for selection clipping, the
  shared brush width, and the controller's handle/drag plumbing.

## Decision

**1. A `LineCurve` value type in core.** It is `Copy`, with no heap and no
rotation field: rotation and moves transform the four points directly.

```rust
pub enum CurveKind { Straight, Spline, Bezier }
pub enum LineCap { Flat, Rounded, Arrow, FilledArrow }
pub struct LineCurve {
    pub points: [Point; 4],      // document space, start → end
    pub kind: CurveKind,
    pub start_cap: LineCap,
    pub end_cap: LineCap,
    pub width: f64,              // shared brush width (ADR 0010)
    pub color: Color,
    pub rendering: RenderOptions, // antialias, line_style, fill_pattern, pattern_color
}
```

- **New lines** place the inner nubs at 1/3 and 2/3 of the way from start to
  end, so a fresh line is straight in every kind.
- **Straight** joins the nubs in order (a three-segment polyline, joined
  round).
- **Spline** is a Catmull-Rom curve through all four nubs, with the end
  tangents mirrored from the neighbours.
- **Bézier** is the cubic with the four nubs as its control points.
- The exact spline parameterisation and arrowhead size are checked against
  the owner's Paint.NET exports (open question 1).

**2. Rasterize by distance to a flattened polyline.**
- **Flatten:** the curve becomes a polyline with at most 0.1 px error
  (adaptive subdivision, capped segment count).
- **Coverage:** a pixel is covered when its distance to the polyline is at
  most `width / 2`.
- **Antialiasing:** sample on the existing supersampling grid only near the
  edge, as `RasterShape` does.
- **Dashes:** measure along the polyline's arc length with
  `LineStyle::painted`.
- **Caps:** Flat ends exactly at the end point. Rounded adds a half-disc.
  The arrows add a triangle, open (outline only) or filled, whose size
  scales with the width.
- **Fill type** paints the covered pixels with `FillPattern`, in the line
  and pattern colors.
- **Bounds** are the flattened polyline's box, widened by the width and cap
  size. Pixels outside the bounds are never read or written.

**3. Its own live edit.** Add `ActiveEdit::Line(ActiveLine { line, preview_clip })`
with `Document::{begin_line, adjust_line, cancel_line, commit_line}`, mirroring the
shape API:
- one history entry per commit (`HistoryLabel::LineCurve`);
- clipped to the selection;
- committing over pixels uses the same layer write path as shapes.

Only one live edit exists at a time (ADR 0001 §5). Starting a line finishes
any other live edit first, like shapes do today.

**4. Controller: a `LineCurve` tool on `ToolBehavior`.**
- **Draw:** down sets the start; dragging sets the end (Shift: 15°; Alt:
  centred). Up shows the nubs.
- **Edit:**
  - drag a nub to move it;
  - drag the move handle, or press an arrow key (Ctrl: ×10), to move the
    whole line;
  - right-drag to rotate the four points about their centre (Shift: 15°),
    and arrow keys rotate while the right button is held, as for shapes.
- **Commit:** Enter, Esc (Hoshi commits live edits on Esc; owner rule),
  Finish, a click outside the bounds plus the handle tolerance (commits and
  starts a new line), a tool switch, or losing pointer capture (#77).
- **Settings:** `ToolSettings.line { kind, start_cap, end_cap }`. Width,
  dash style, fill and antialiasing come from the existing shared settings.
- **Tool letter:** O cycles Line/Curve → Shapes (ADR 0011 slice 3; Paint.NET
  order).

**5. Desktop:**
- the Line/Curve button;
- in the options bar, the curve type, the start and end caps, and the
  shared width, dash, fill and antialiasing controls;
- nubs and the move handle drawn as handles.

The copy comes from both catalogs.

**6. Not in this ADR:** blend mode (joins every tool when ADR 0004 makes it a
setting), pressure, more than four nubs, and editing a committed line.

## Alternatives considered

- **A `ShapeKind::Line` inside `Shape`:** the rectangle frame, rotation and
  flips don't describe four free points; every shape function would need a
  line branch.
- **Storing the curve as a polygon and reusing `PolygonSet` filling:**
  offsetting curves into polygons (joins, caps, dashes) is more code and
  slower than a distance test on a short polyline.
- **An arbitrary number of nubs:** Paint.NET 5.2 has four; more is a Hoshi
  extra for later.

## Consequences

- **Positive:**
  - the Line/Curve row of `docs/PARITY.md` gets closed;
  - the curve rasterizer is reusable for Gradient handles' guide lines and
    future callouts/arrows in Shapes.
- **Negative:** a second live-edit kind beside shapes, so a few match arms
  grow (`ActiveEdit`, history labels, the desktop history label map).
- **Follow-up:** blend mode on lines with ADR 0004's layer property; the
  Shapes tool's arrow presets can reuse the caps.

## Implementation slices (filed as each prerequisite merges)

1. **LINE-1 core geometry and raster.** `LineCurve`, `CurveKind`, `LineCap`,
   flattening, and the coverage, dash and cap rasterizer, as a pure function
   `LineCurve::color_at(x, y)` plus `bounds()`. Files: new
   `crates/hoshi-core/src/line_curve.rs`, the `lib.rs` exports, and
   `tests/line_curve.rs` + `tests/main.rs`. Tests:
   - a straight 1 px line has exact coverage;
   - Spline passes through all four nubs;
   - Bézier ends at the first and last nubs;
   - dashes alternate;
   - each cap's extent is right;
   - nothing is painted outside `bounds()`.
2. **LINE-2 core live edit.** `ActiveEdit::Line`, begin/adjust/cancel/commit,
   selection clipping, `HistoryLabel::LineCurve` (plus the desktop history
   label map and both catalogs: compile fallout).
3. **LINE-3 controller tool.** `Tool::LineCurve`, its `ToolBehavior`, nubs
   and move handle in `handle_positions`, rotation, modifiers, commit rules,
   `ToolSettings.line`.
4. **LINE-4 desktop.** The button and O cycling, the options bar controls,
   nub drawing, copy, and the `docs/PARITY.md` row. Split in two because
   each half touches the catalogs: 4a = button, O cycling, nubs, Finish
   (issue #507, PR #515); 4b = options bar (curve type, caps, shared width/dash/fill/AA
   bound to `ToolSettings.line`).

## Parity notes

- **Matches Paint.NET 5.2:**
  - four nubs;
  - Straight/Spline/Bézier;
  - flat, rounded and two arrow caps;
  - dashes, fill type and antialiasing;
  - Shift/Alt drawing, right-drag rotate, arrow nudges;
  - commit on Enter, Finish, click-away or a tool switch.
- **Deliberate differences:**
  - Esc commits (Hoshi rule) where Paint.NET cancels;
  - one History entry per commit (Hoshi keeps one entry per commit; Paint.NET
    records live adjustments).
- **Later:** blend mode.

## Open questions

1. **Reference exports (owner):** to match the spline shape and arrowhead
   size, export from Paint.NET 5.2 a 200×100 canvas with:
   - one Spline line and one Bézier line through the same four nubs (note
     the nub coordinates);
   - a 6 px line with each cap style.

   Until then, slice 1's tests pin Hoshi's own geometry and the parity
   check is a follow-up.
2. **Does Paint.NET's Esc cancel a line?** The page doesn't say. Hoshi
   commits either way (owner rule).

[lc]: https://paint.net/doc/latest/LineCurveTool.html
