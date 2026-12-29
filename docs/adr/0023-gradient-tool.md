# 0023. Gradient tool: a two-nub live edit with Paint.NET's seven types

- Status: Accepted (owner, 2026-12-29). The Gradient tool is in v0.0.0,
  with smooth (dithered) output; multi-stop gradients (#24) stay after
  v0.0.0.
- Date: 2026-12-28
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0003 (tool framework; `ToolId::Gradient` and the G letter
  already exist), ADR 0001 §5 (`ActiveEdit`, one live edit, selection clip),
  ADR 0002 §2b (engine precision rules), ADR 0004 (blend modes), ADR 0011
  (tool letters), ADR 0013 (tile cache), ADR 0015 (Line/Curve, the closest
  live-edit precedent), #24 (multi-stop gradients), #51 (TOOL epic),
  `docs/PARITY.md` (Gradient row, 📋)

## Context

- Gradient is a core Paint.NET tool that Hoshi doesn't have yet.
  `ToolId::Gradient` and its G letter exist, but there is no button, tool or
  core support.
- Paint.NET 5.2's [Gradient tool][gt] (revision 4 Mar 2026, checked
  2026-12-28) documents:
  - **Types:** Linear, Linear (Reflected), Diamond, Radial, Conical, Spiral
    (Clockwise) and Spiral (Anticlockwise).
  - **Drawing:** drag on the canvas, from the Primary to the Secondary
    color. Right-drag reverses the colors.
  - **Nubs:** after release, the gradient can be adjusted by dragging its
    control nubs. Right-clicking a nub swaps the Primary and Secondary
    roles.
  - **Color mode** (the default) affects all color channels and alpha.
  - **Transparency mode** changes only the active layer's alpha. It fades
    "from the alpha value of the Primary color to the inverse of the alpha
    value of the Secondary color".
  - **Repeat modes:** No Repeat, Repeat Wrapped (hard edges) and Repeat
    Reflected (mirrored, seamless).
  - **Blend mode:** the gradient is rendered as if on its own layer with
    that blend mode.
- The docs do **not** cover:
  - the exact math of each type;
  - the color space used for interpolation;
  - dithering and antialiasing;
  - Shift, Ctrl and Alt modifiers;
  - how a committed gradient ends (Enter, Finish, Esc, tool switch);
  - whether changing the palette colors updates a live gradient.

  Those are marked **(unconfirmed)** below and listed under Open questions.
- Line/Curve (ADR 0015) already proved this pattern: draw, adjust nubs,
  commit, with an `ActiveEdit`, a captured `preview_clip` and one history
  entry per commit.

[gt]: https://paint.net/doc/latest/GradientTool.html

## Decision

**1. A gradient is its own live edit.** Core gets
`ActiveEdit::Gradient(ActiveGradient)`:

- `start` and `end` are f64 canvas points.
- `kind` is `GradientKind`: the seven types.
- `repeat` is `GradientRepeat`: `None`, `Wrapped` or `Reflected`.
- `mode` is `GradientMode`: `Color` or `Transparency`.
- `roles` records which palette slot each end follows: `(Primary,
  Secondary)` for a left-drag, swapped for a right-drag, and swapped again
  by a right-click on a nub. `colors` holds the two resolved colors. The
  roles are stored explicitly, so the ends stay right even when Primary and
  Secondary are the same color. This follows Line/Curve's
  `secondary_colors` precedent in the controller.
- `preview_clip` is the selection coverage, as for shapes and effects.

Draw → adjust → commit, with **one history entry per commit**
(`HistoryLabel::Gradient`). Cancel restores the layer exactly.

**2. Position along the gradient.** Each pixel center
`p = (x + 0.5, y + 0.5)` gets a parameter `t`. With `d = end − start`,
`L = |d|`, and `u` and `v` the coordinates of `p − start` along `d` and
across it:

- **Linear:** `t = u / L`.
- **Linear (Reflected):** `t = |u| / L`.
- **Diamond:** `t = (|u| + |v|) / L` (L1 distance in the rotated frame).
- **Radial:** `t = |p − start| / L`.
- **Conical:** `t = |angle(p − start) − angle(d)| / π`, folded into
  [0, 1]. This is symmetric about the axis **(unconfirmed)**.
- **Spiral (Clockwise / Anticlockwise):**
  `t = frac(|p − start| / L ± angle(p − start, d) / 2π)`, with the sign
  giving the direction **(unconfirmed)**.
- `L == 0` (a click without a drag) gives no gradient, and nothing is
  committed.

**Repeat** is applied to `t`:

- `None` clamps it to [0, 1].
- `Wrapped` takes `frac(t)`.
- `Reflected` uses a triangle wave, `1 − |1 − (t mod 2)|`.
- This applies to every type except Conical and Spiral, which are already
  periodic; there Repeat is ignored **(unconfirmed)**.

**3. Color math (ADR 0002 §2b).** `t`, the interpolation, the compositing
with the layer pixel and fractional selection coverage all stay in f64.
Each stored channel is quantized **once**, at the final RGBA8 write, with
ordered dithering (see "Smooth output" below).
The gradient color is never rounded before it is composited.

- **Color mode:**
  - The gradient color is `lerp(c₀, c₁, t)` on **premultiplied** sRGB
    values, kept in f64. Interpolating premultiplied
    values keeps a fade to transparent from picking up a dark or tinted
    fringe from the transparent end's hidden RGB.
  - The result is composited over the layer pixel (Normal, source-over),
    as if it were its own layer, which is the documented blend model.
  - Other blend modes arrive with ADR 0004's tool blend modes, as for
    Line/Curve.
- **Transparency mode:**
  - `g = lerp(a₀, 255 − a₁, t)`, as documented, and the layer's alpha
    becomes `a · g / 255`, quantized like every other channel. RGB is
    unchanged.
  - With the default opaque Primary and Secondary, that fades from opaque
    to fully transparent.
  - This keeps Paint.NET's "inverse of the Secondary alpha" rule. The
    owner's rule (2026-12-29) is to copy Paint.NET's gradient behavior
    unless it is abnormal, and with two opaque colors this rule gives the
    usual visible-to-transparent fade. It only surprises when the
    Secondary color is partly transparent.
- **Smooth output (owner, 2026-12-26, confirmed for v0.0.0 on
  2026-12-29):** instead of rounding half up, each channel is written as
  `floor(v + d(x, y))`, where `v` is the exact value on 0..=255 and `d` is
  a fixed ordered-dither threshold in [0, 1).
  - `d = (rank + 0.5) / 4096`, where `rank` comes from a fixed 64×64
    **blue-noise** table (every rank 0..4096 once), read at **document**
    coordinates `((x + 17k) mod 64, (y + 31k) mod 64)` for channel `k`
    (R, G, B, A = 0..3). The table is generated once (void-and-cluster) and
    checked in as data.
  - History (2026-12-29): a 64×64 Bayer matrix was tried first; it is
    biased by up to 0.28 of a level along a single row. The R2 lattice
    fixed rows but locks onto some slopes: an angled black-to-white ramp
    came out 0.48 of a level too bright and tinted (independent audit of
    PR #1272). Blue noise has no lattice to lock onto: on that ramp the
    error is under 0.02 per channel, and two channels never differ by more
    than 0.02 on average.
  - It is exact where the final value `v` (after compositing) is a whole
    number, so opaque solid areas and each opaque end's own color stay
    exact. Where compositing leaves a fraction (a translucent color over
    another), the result is dithered and only its mean is exact. It is mean-preserving, so
    a slow ramp shows fine grain instead of steps.
  - Preview and commit give the same bytes, in any tile order and any
    viewport.
  - There is no toolbar option: it is always on, so the options bar stays
    Paint.NET's. This is the one place where Hoshi doesn't round half up
    (ADR 0002 §2b); it applies to both modes.

**4. Interaction (controller).**

- **Left-drag** from a point not on a nub starts a new gradient from
  Primary to Secondary, and commits any live one first. **Right-drag**
  draws from Secondary to Primary.
- **After release** there are two nubs. Dragging a nub moves that end.
  **Right-clicking a nub** swaps the two colors.
- **Shift while dragging** snaps the angle to 15° steps, as Line/Curve and
  Shapes do **(unconfirmed in Paint.NET's docs)**.
- **Arrow keys** nudge the whole gradient by 1 px, or 10 px with Ctrl, as
  Line/Curve does **(unconfirmed)**.
- **Commit:** Enter, the Finish button, switching tools, or drawing a new
  gradient. **Esc also commits**, which is Hoshi's standing Paint.NET rule
  for live edits.
- **Palette changes** while a gradient is live update its colors in
  v0.0.0, so picking a color and seeing it applied is one step
  **(unconfirmed in Paint.NET)**.

**5. Options bar:** type (seven icon buttons), mode (Color/Transparency),
repeat (three), Finish. Blend mode joins later with ADR 0004. Every control
has an accessible name, and all text comes from both locales' catalogs.

**6. Rendering.**

- The preview renders through the same tile path as other live edits: each
  tile is independent, so tiles render in parallel and the ADR 0013 tile
  cache invalidates only the tiles that change.
- A committed gradient writes only tiles with nonzero selection coverage
  (ADR 0001 §3). The sparse mask already lists them. With no selection it
  writes the whole canvas.
- The tile count is checked against the `memory.rs` budget before any
  rendering, and a budget failure leaves the layer unchanged. A regression
  test covers two small selection islands in opposite corners of a large
  canvas under a small budget.

## Alternatives considered

- **Render the gradient as an effect:** an effect has no nubs or on-canvas
  adjustment, so it loses Paint.NET's workflow.
- **Reuse `ActiveShape`:** a shape is a rotated rectangle, and a gradient is
  two free points with different options. ADR 0015 made the same call for
  curves.
- **Interpolate straight sRGB:** that gives dark or tinted fringes when one
  end is transparent. Premultiplied interpolation avoids them at no extra
  cost.
- **Interpolate in linear light:** this is smoother for some color pairs,
  but it changes the look away from Paint.NET's default. It is an Open
  question, not the default.

## Consequences

- One new `ActiveEdit` variant, which every exhaustive match must handle.
- The layer becomes fully allocated within the gradient's bounds. That is
  expected for a fill, and it is budgeted.
- Paint.NET's documented feature set is covered. Multi-stop gradients (#24)
  stay a Hoshi extra for **after v0.0.0**; this design leaves room for
  them, since `roles` and `colors` can later become a stop list.

## Implementation slices

1. **GRAD-1, core math:** `GradientKind`, `GradientRepeat`, `GradientMode`
   and a pure per-pixel function with exact tests for each type and repeat
   mode, plus the dithered write. Tests (from #24, tolerances set in
   GRAD-1): a 4096×64 Linear ramp from (0,0,0,255) to (8,8,8,255) keeps
   every 64-px window mean within 0.25 of the exact value along rows,
   columns and diagonals and every 64×64 window within 0.01, with
   disjoint 64-px window means along each row never decreasing and no run
   of equal pixels longer than 160; an angled opaque black-to-white ramp keeps
   each 64×64 block's channel means within 0.03 of exact and of each
   other; two equal translucent colors over opaque black keep the 64×64
   mean within 0.01; two equal opaque colors give exact output everywhere;
   both ends equal their colors exactly; rendering tiles in two orders
   gives identical bytes; a fade from (255,0,0,255) to (0,0,0,0) keeps
   every visible pixel's straight red at 254 or 255.
   It depends on nothing.
2. **GRAD-2, core live edit:** `ActiveEdit::Gradient`,
   begin/update/commit/cancel, selection clip, the history label, and the
   budget-failure test. It depends on GRAD-1.
3. **GRAD-3, controller tool:** `Tool::Gradient`, drag, nubs, right-drag,
   right-click swap, Shift snap, nudge, commit rules and handle positions.
   It depends on GRAD-2.
4. **GRAD-4, desktop:** the Tools button, the G letter, the options bar,
   catalogs for both locales, and `docs/TOOL_PANELS.md`. A live gradient
   counts as unsaved work: the tab's dirty state, the Close prompt and
   Save All treat it like other live previews (`workspace.rs` lists them).
   Regression tests go alongside the existing close-prompt tests. It
   depends on GRAD-3.
5. **GRAD-5, blend mode:** waits on ADR 0004's tool blend modes, as
   Line/Curve does.

## Parity notes

- This covers Paint.NET's seven types, both modes, the three repeat modes,
  right-drag, right-click swap and nub editing. Blend modes follow later
  (slice 5).
- **Deliberate difference:** interpolation is premultiplied, so a fade to
  transparent never darkens. The owner should check this against
  Paint.NET 5.2.
- The multi-stop gradient (#24) is a Hoshi extra and stays out of v0.0.0.

## Open questions

1. **v0.0.0:** resolved. The Gradient tool is in v0.0.0 (owner,
   2026-12-29).
2. **Transparency mode's "inverse of the Secondary alpha":** resolved.
   Keep Paint.NET's behavior (owner's rule, 2026-12-29: copy Paint.NET
   unless it is abnormal).
3. **Conical and Spiral formulas,** and whether Repeat applies to them, need
   checking against Paint.NET 5.2 output. That is an owner reference task,
   like the blurs.
4. **Interpolation space:** keep premultiplied sRGB (proposed), or offer
   linear light later as a Hoshi extra?
5. **Antialiasing:** Paint.NET 5.2's toolbar may have an antialiasing toggle
   for hard edges (Wrapped seams, the Conical seam). The docs don't say.
   Check in Paint.NET, then decide.
6. **Dithering:** resolved. Always on in v0.0.0 (owner, 2026-12-29;
   see §3).
7. **Modifiers and commit details** marked (unconfirmed): Shift snapping,
   nudging, Esc, and live palette updates. The owner can confirm them in
   Paint.NET 5.2 later.
