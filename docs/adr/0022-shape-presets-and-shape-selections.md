# 0022. Shape presets made of straight lines, and selections from shapes

- Status: Accepted (owner, 2026-12-27): the presets go into v0.0.0; shape
  selections wait until after v0.0.0, because v0.0.0 adds nothing beyond
  Paint.NET; §3 stays a proposal whose details need approval then
- Date: 2026-12-27
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0001 (selection model, combine modes), ADR 0003 (tool
  framework, A cycles shapes), ADR 0011 (keys), ADR 0021 (Path tool, its
  Make Selection button), `docs/SHAPE_EDITING.md`, `docs/SHAPE_RENDERING.md`,
  #566 (SHAPES tracker), #51 (TOOL epic)

## Context

- **Paint.NET 5.2 has 29 preset shapes.** Its [Shapes tool][st] (checked
  2026-12-27, revision 4 Mar 2026) lists eight Basic shapes (Rectangle,
  Rounded Rectangle, Ellipse, Diamond, Trapezoid, Parallelogram, Triangle,
  Right Angle Triangle), eight Polygons & Stars (Pentagon, Hexagon, Heptagon,
  Octagon; Three-, Four-, Five- and Six-point Star), four Arrows (Arrow,
  Notched Arrow, Pentagon Arrow, Chevron Arrow), four Callouts and five
  Symbols. A and Shift+A cycle them.
- **Hoshi has three:** `ShapeKind` in `hoshi-core/src/rendering.rs` is
  Rectangle, RoundedRectangle, Ellipse. The roadmap put the rest in 0.2.0.
- **The owner moved shapes up** (2026-12-27): the remaining Basic shapes,
  the polygons and stars, and the arrows go into v0.0.0. Callouts and Symbols
  stay in 0.2.0. All 17 moved shapes are closed polygons with straight edges,
  so they share one rendering path.
- **The owner also wants selections shaped like these** (2026-12-27): more
  than Rectangle, Ellipse, Lasso and Magic Wand, for masking. Paint.NET has
  no shape selection, so this is a Hoshi extra, and the owner scheduled it
  after v0.0.0 (2026-12-27).
- **What exists to reuse:** shape editing (nubs, Shift/Alt, move, rotate,
  pivot, flips, numeric bounds) is kind-agnostic (`SHAPE_EDITING.md`); the
  raster has a 4×4 supersampling path for any boundary; `SelectionArea` in
  `selection_api.rs` already accepts `Lasso(&[Point])` and
  `Polygons(&[Vec<Point>])` with every combine mode; `Frame` carries
  rotation and flips.

[st]: https://www.getpaint.net/doc/latest/ShapeTools.html

## Decision

### 1. One table of unit outlines

A new core module `shape_outline.rs` holds a `const` outline per polygon
kind: vertices in a unit box (0,0)–(1,1), y down, clockwise from the first
vertex. The shape's local frame scales the box to its width and height, then
applies flips and rotation exactly as for today's kinds. Every outline
touches all four sides of the box, so the nubs frame the visible shape.

| Kind | Vertices (unit box) |
| --- | --- |
| Diamond | (0.5,0) (1,0.5) (0.5,1) (0,0.5) |
| Trapezoid | (0.25,0) (0.75,0) (1,1) (0,1) |
| Parallelogram | (0.25,0) (1,0) (0.75,1) (0,1) |
| Triangle | (0.5,0) (1,1) (0,1) |
| RightTriangle | (0,0) (1,1) (0,1) (right angle bottom-left) |
| Pentagon … Octagon | regular n-gon on a circle, odd n with a vertex at the top, even n with a flat top edge, then stretched to fill the box |
| Star3 … Star6 | 2n points alternating outer and inner radius, a point at the top; inner/outer ratio 0.35, 0.40, 0.382 (classic pentagram), 0.577 (hexagram); stretched to fill the box |
| Arrow | (0,0.25) (0.6,0.25) (0.6,0) (1,0.5) (0.6,1) (0.6,0.75) (0,0.75) |
| NotchedArrow | Arrow plus a tail notch at (0.15,0.5) |
| PentagonArrow | (0,0) (0.75,0) (1,0.5) (0.75,1) (0,1) |
| Chevron | (0,0) (0.75,0) (1,0.5) (0.75,1) (0,1) (0.25,0.5) |

These proportions are Hoshi's own. Paint.NET's exact proportions are not
published; they are not traced, and no Paint.NET quirk is copied.

Arrows point right; flips and rotation give the other directions, as they
already do for every shape.

### 2. One rendering path for polygon kinds

- **Fill:** non-zero winding point-in-polygon in local pixel coordinates.
- **Outline:** a sample is in the outline band when it is inside the polygon
  and its distance to the nearest edge is at most the outline width. This
  keeps today's rule that outlines stay inside the bounds, gives sharp outer
  corners, and needs no polygon offsetting. A wide outline consumes the fill
  as it does for rectangles.
- **Dashes:** the dash phase is the perimeter arc length of the nearest
  boundary point, measured clockwise from the first vertex; cumulative edge
  lengths are prepared once per operation (like the ellipse arc table).
- **Antialiasing and patterns:** the existing 4×4 supersampled path and fill
  patterns apply unchanged. The conservative interior test skips
  supersampling for samples farther than one pixel plus the outline width
  from every edge.
- **Bounds and dirty tiles:** the rotated box's bounds, as today.

At most 12 edges per kind, so a per-sample distance test is cheap; no
spatial index.

- **Convexity guard (audit F1):** two existing shortcuts assume a convex
  shape: the full-canvas fill in `shapes.rs` and `has_transparency_fast` in
  `sampler.rs` both treat four opaque canvas corners as full coverage. A
  Chevron or star can cover all four corners and still leave its notch
  empty. `ShapeKind::is_convex` gates both shortcuts; Arrow, NotchedArrow,
  Chevron and the stars return false, and a test checks the flag against
  every unit outline.

### 3. Selections from shapes (after v0.0.0; proposal, details not approved)

- **Core:** `Shape::outline(self) -> Vec<Point>` returns the closed outline
  in document coordinates: the polygon table for polygon kinds, four corners
  for Rectangle, and arcs flattened to 0.1 px for RoundedRectangle and
  Ellipse (the flatness ADR 0001 uses). Style and outline width are ignored:
  a selection takes the whole shape. A new `SelectionArea::Shape(Shape)`
  variant builds it, so flattening and memory reservation stay in core, and
  every combine mode works. Flattening is fallible and budgeted
  (`Result`, memory reservation), and combining with an existing selection
  reserves its overlay scratch like traced inputs do (audit F3).
- **Atomic conversion (audit F2):** core turns the live shape into a
  selection in one step: on any failure the live shape and the selection
  stay as they were, nothing is ever painted, and history records an entry
  only when the selection changed.
- **Proposed tool: Shape Select with handles.** A selection tool in the S
  cycle after Ellipse Select, with the same shape list as Shapes (shared
  setting, A / Shift+A cycle it) and a combine-mode choice. Dragging creates
  the same live shape that Shapes uses, marked with a "selection" target, so
  the nubs, Shift/Alt, move, rotate, pivot and numeric bounds all work.
  While live it shows only its outline, never pixels. Enter, a click
  outside, or a tool switch turns it into a selection with the combine mode
  and one history entry (new `HistoryLabel` position, "Shape Select"); the
  live shape is never painted. The owner's workflow then goes on as usual:
  Move Selected Pixels, cut, copy.
- **Alternative or addition:** a Make Selection button on the Shapes options
  bar (like ADR 0021) takes the same path at almost no extra cost.

### 4. Picker and keys

- The Shapes options bar dropdown lists the shapes in Paint.NET's group
  order. A grouped picker with icons is a later slice (0.2.0, with Callouts
  and Symbols).
- A / Shift+A cycle shapes while the Shapes tool is active (ADR 0003
  table), forward and backward, wrapping. Ctrl+A stays Select All. Changing
  the kind during a move, resize or rotate drag also updates the shape the
  gesture captured, as corner size already does, so the next pointer move
  does not revert it (audit F4).
- Each new kind has its own `HistoryLabel` position and catalog name, like
  Rectangle, Rounded Rectangle and Ellipse.

## Alternatives considered

- **Centered strokes for polygon kinds:** matches some editors, but breaks
  today's inset rule and needs polygon offsetting with joins.
- **Exact analytic coverage like solid rectangles:** more code for 17 kinds;
  supersampling already serves ellipses and patterns.
- **Regular polygons kept regular in any box:** the shape would not touch
  the bottom nubs. Shift-drag already gives a square box.
- **Waiting for ADR 0021's shared stroker:** it strokes open polylines with
  caps; closed inset outlines are simpler as a distance test, and these
  tasks need not wait for the Path tool (after v0.0.0).

## Consequences

- **Positive:** 17 shapes through one code path; any shape, rotated or
  flipped, can become a selection; the outline function also serves ADR
  0021's Make Selection.
- **Negative:** `ShapeKind` grows from 3 to 20 variants (more match arms in
  core, controller and desktop), and the dropdown gets long until the
  grouped picker lands.

## Implementation slices (filed as each prerequisite merges)

1. **SHAPES-1 basic shapes.** `shape_outline.rs`, the polygon raster path,
   Diamond, Trapezoid, Parallelogram, Triangle, RightTriangle, their history
   labels and dropdown entries in both locales.
2. **SHAPES-2 polygons and stars** (eight table entries, labels, entries).
3. **SHAPES-3 arrows** (four).
4. **SHAPES-4 A / Shift+A** cycling (controller, shortcut table, hints).
After v0.0.0, once the owner approves §3's details:

5. **SHAPESEL-1 core and controller live edit:** `Shape::outline`,
   `SelectionArea::Shape`, the live shape's selection target, history label.
6. **SHAPESEL-2 controller tool:** S cycle, shared shape choice, combine
   mode.
7. **SHAPESEL-3 desktop:** button, options bar, both catalogs.
8. **SHAPESEL-4 desktop:** live outline drawing with the handles.

## Parity notes

- Unblocks 17 of Paint.NET's 29 presets and A / Shift+A.
- **Deliberate differences:** proportions are Hoshi's own; outlines stay
  inside the bounds (as for all Hoshi shapes); shape selections are a Hoshi
  extra.

## Open questions

1. **Shape selections (owner, after v0.0.0):** approve the Shape Select
   tool with handles in §3, the Make Selection button, or both. Timing is
   decided: after v0.0.0 (owner, 2026-12-27).
2. **Proportions:** to compare against Paint.NET's look when the owner has
   a desktop again; changing a table entry is a one-line fix.
