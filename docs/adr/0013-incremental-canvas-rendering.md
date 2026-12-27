# 0013. Incremental canvas rendering: a composite tile cache keyed by tile identity

- Status: Accepted (owner, 2026-12-02); slices 1 (#407) and 2 (#434) shipped;
  slice 3 shipped: the controller `CompositeCache` (#479) and the desktop
  switch with its memory cap (#482, PR #488), 2026-12-17; amended (owner,
  2026-12-26): §6 zoomed-out views average pixels
- Date: 2026-12-02
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0004 (FP32 compositing, its §4 tile cache and slices 3–4),
  ADR 0002 §3 (`thread::scope`), #12 (performance budgets), `docs/V0_0_0.md`,
  `docs/LARGE_IMAGES.md`, CLAUDE.md known debt 5

## Context

- **Today every refresh recomposites from scratch** (`apps/desktop/src/lib.rs`
  `render_canvas`):
  - images up to 1 MP: `thumbnail_into` composites **every pixel of every
    layer** through `CompositeSampler::pixel`, on every refresh, including
    each pointer move while painting;
  - larger images: `render_viewport_into` samples the visible viewport through
    the same per-pixel fold.

  Cost grows with pixels × layers, so it's the main risk for ADR 0004's target
  (60 Hz navigation on 2048² × 8 layers) and for multi-layer FP32 blending,
  which costs more per pixel than today's 8-bit `over`.
- **Core already identifies changes.** Layer pixels are sparse 128×128
  copy-on-write tiles, and every tile gets a fresh `id` when it's created or
  written (`pixels.rs`, `Tile::id`). Untouched tiles keep their id across
  edits, undo and redo, because history restores the same `Arc`s. A tile
  position whose layers' tile ids and layer properties haven't changed has an
  unchanged composite, so no separate dirty tracking is needed in core.
- **Live edits are local.** A shape preview covers its raster bounds, and a
  stroke covers the tiles in its coverage mask.
- ADR 0004 §4 already planned a composite tile cache in the controller. This
  ADR makes it the single rendering cache, so there aren't two.

## Decision

**1. Tile signatures in core.** A pure, cheap key for the committed composite
of one tile position:

```rust
// hoshi-core
pub struct TileSignature(/* per visible layer, bottom to top: tile id or background
                            colour, opacity, blend mode; plus canvas size */);
impl Document {
    pub fn tile_signature(&self, tx: u32, ty: u32) -> TileSignature;
    /// Composites the committed layers of one tile (no live edit) into `out`.
    pub fn composite_tile(&self, tx: u32, ty: u32, out: &mut [Color]) -> Result<(), Error>;
}
```

`composite_tile` is where ADR 0004's FP32 span goes (its slices 2–3): one
tile at a time, bottom to top, quantized once.

**2. One composite cache in the controller.** `CompositeCache` maps
`(tx, ty) → (TileSignature, RGBA8 tile)`.
- **Budgeted:** it reserves bytes from the global memory budget and evicts
  least-recently-used tiles. A full cache never fails an edit; it just
  recomposites.
- **Lookup:** compare the stored signature with `tile_signature`. If equal,
  reuse; otherwise call `composite_tile` and store. Undo and redo usually hit,
  because they restore the old tile ids.
- **Sparse short-cuts (ADR 0004 §4):** a position where every layer is its
  background composites once, and an opaque Normal layer at opacity 255 hides
  everything below it.

**3. Live edits are an overlay on the cached composite.** Rendering takes the
cached committed tile and, only for tiles the live edit touches (the shape's
raster bounds, the stroke mask's covered tiles), applies the preview on top
through the existing preview path (including selection clipping). The
committed cache entry isn't modified by previews.

**4. Both render paths read the cache.** Small images assemble the document
buffer from cached tiles. Large images sample the viewport from cached tiles
(zoomed out, one cached tile serves many screen pixels). The public
`render_viewport_into` / `thumbnail_into` signatures stay.

**5. Measure before and after.** A release-mode benchmark example prints
p50/p95 for the V0_0_0 workloads (2048² × 8 layers: full refresh, a pan step,
a 200-sample stroke, undo). It runs on the owner's reference hardware (#12),
and the numbers go in `docs/PERFORMANCE.md`. Parallel tile compositing
(`thread::scope`, ADR 0002 §3) is added only if the measurements need it.

**6. Below 100 % the view averages, never skips** (amended 2026-12-26:
both paths point-sample today, `sample_preview` in the controller and
`image-rendering: pixelated` for small images in the desktop, so thin lines
flicker or vanish when zoomed out). Paint.NET 5.0.4+ draws zoomed-out views
from gamma-correct mipmaps ([roadmap][road], checked 2026-12-26).
- The cache keeps **mip levels 1–3** of each composite tile: level *n* is
  the 2×2 average of level *n − 1*, in premultiplied linear light, stored
  as encoded RGBA8. A level's key is its source tile's signature, so §2's
  identity check invalidates it. Levels reserve the cache budget. When they
  don't fit, the view falls back to point sampling and never fails an edit.
- At device zoom *z* in [1/8, 1) the view samples level
  `floor(log2(1 / z))` bilinearly. Tiles inside live-edit bounds (§3) are
  composited into scratch tiles and run through the same mip filter,
  uncached, so committing a stroke changes no pixel by more than ±1. Below
  1/8, where the cache doesn't build whole tiles today, committed and live
  pixels alike average a 4×4 grid of direct samples per screen pixel. That
  grid can miss a thin feature: it is the bounded-cost fallback, not exact.
- Below 100 % both image sizes take the viewport path. At 100 % and above,
  output is unchanged: pixels stay crisp, as in Paint.NET.

## Alternatives considered

- **Explicit dirty-rect tracking in core** (edits report changed regions):
  more API surface and easy to get wrong (undo, layer moves, opacity). Tile ids
  already give the same answer for free.
- **GPU compositing now** (femtovg/skia/wgpu): bigger change, a toolkit
  renderer decision, and the CPU work is still needed for export and the
  Color Picker. It stays the later step in the performance plan.
- **Cache per layer instead of per composite:** more memory for little gain;
  the composite is what's drawn.

## Consequences

- Painting and moving a shape cost roughly the touched tiles, not the image.
  Undo, redo, panning and zooming mostly hit the cache.
- ADR 0004 slices 3 (sampler on spans) and 4 (tile cache) are carried out
  through this ADR's slices. ADR 0004's other slices are unchanged.
- The cache's memory is bounded by the global budget, so large images degrade
  to recompositing rather than failing.
- Every change to compositing inputs must show up in `TileSignature`: blend
  modes (ADR 0004 slice 5) are added to it when they become a layer property.

## Slices (filed as each prerequisite merges)

1. **Benchmark baseline:** a release-mode example printing p50/p95 for the
   workloads above, using today's renderer. No behavior change.
2. **`tile_signature` + `composite_tile` in core** (8-bit `over` at first,
   identical to `CompositeSampler`), with property tests: `composite_tile` =
   `CompositeSampler` per pixel; equal signatures ⇒ equal tiles; any layer
   edit, visibility, opacity or order change ⇒ a different signature.
3. **`CompositeCache` in the controller** and both render paths on it, with
   the live-edit overlay. The baseline benchmark shows the gain, and output is
   byte-identical to today.
4. **FP32 span inside `composite_tile`** (ADR 0004 slice 2, after the owner's
   three-layer references).
5. **Optional:** parallel tile compositing, if slice 3's numbers need it.
6. **Zoomed-out averaging (§6):** controller mip levels and sampling, and
   the desktop's choice of path below 100 % (added 2026-12-26).

[road]: https://paint.net/roadmap.html
