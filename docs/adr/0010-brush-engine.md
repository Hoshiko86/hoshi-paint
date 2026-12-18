# 0010. Brush engine: hardness, spacing, fill styles, path smoothing

- Status: Accepted (owner, 2026-12-01); all five slices shipped: hardness
  (#316), spacing (#323), fill styles (#335), controller settings and
  smoothing (#366), tool options bar (#377), 2026-12-02
- Date: 2026-12-01
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0003 (tools), ADR 0005 (pen pressure), ADR 0009 (tool options
  bar, "Brush engine" feature epic), #59 (stamping computes coverage twice)

## Context

- **Hoshi today** (`crates/hoshi-core/src/stroke.rs`):
  - `BrushTip { width, antialias }` is a round tip, 1–2000 px.
  - Each pointer segment stamps a **capsule** into a sparse `CoverageMask`. Revisited pixels combine by **maximum**, so overlaps never darken a stroke.
  - `StrokeBlend::{Paint(Color), Erase}` applies the mask once, on commit.
  - The tool options bar shows brush size and antialiasing (#249).
- **Paint.NET 5.x Eraser options** ([Eraser tool][er], checked 2026-12-01; page revision 14 Oct 2026):
  - Brush size (decimals allowed; `[` and `]` change it);
  - **Pressure Sensitivity** (only with a pen: pressure → tip size);
  - **Hardness** ("how hard or soft the edges … will be", a percentage; "ignored if Antialiasing is disabled");
  - **Spacing** ("the rate at which the tool path is sampled"; high values give separate dots);
  - **Fill Styles** (a fixed pattern mask anchored at the canvas top-left; black is affected, white protected);
  - **Path Smoothing** (on/off);
  - **Antialiasing**;
  - **Selection Quality**.

  The tip "is not able to be altered", so it is round only. The color slot's alpha also softens the stroke.
- **Paint.NET Paintbrush:** the owner's 5.2 screenshot (2026-11-30) shows **Brush size, Hardness (75%), Spacing (15%) and Fill** in the bar. Its doc page wasn't reachable on 2026-12-01 *(the remaining options are unverified)*.
- **Pressure:** Slint 1.18.1's `PointerEvent` has no pressure (ADR 0005). Pen input is ADR 0005's `PenSource` work, not this ADR.

## Decision

1. **One brush model for Brush and Eraser.** Both use the same settings and the same stamping. Only `StrokeBlend` differs (Paint and Erase), as in Paint.NET.
2. **Hardness** (`Hardness(u8)`, 0–100 %, default **75 %** (the owner's Paint.NET 5.2 screenshot; the owner confirms it as Paint.NET's default, 2026-12-01)):
   - coverage at distance `d` from the stroke centerline, with radius `r`, is 1 inside `r·h` and falls off with a smoothstep to 0 at `r`;
   - it stays max-combined, so overlaps don't darken;
   - with antialiasing off, hardness is ignored and the edge is binary, as in Paint.NET;
   - core keeps the falloff in one pure function, unit-tested against an oracle.
3. **Spacing** (`Spacing(u16)`, % of the tip diameter, 1–1000, default **15 %** (same source); as a percentage of the tip diameter. Paint.NET's own unit is undocumented, so this definition is Hoshi's and is tuned by eye against Paint.NET):
   - the stroke path is resampled into round stamps every `spacing · diameter` along its length, carrying the leftover distance across segments and pointer events;
   - while the step is small enough that the stamps overlap (stamp distance ≤ radius), the result is drawn as today's continuous capsules, which give the same max-combined coverage, so the fast path stays;
   - above that, separate stamps leave gaps, like Paint.NET's "dots";
   - this also does #59's single coverage pass.
4. **Fill styles:** the shape tool's existing `FillPattern` (`core/src/rendering/paint.rs`) masks the stroke's coverage. The pattern is anchored at the canvas origin; pattern-on pixels are painted or erased, and pattern-off pixels are **left untouched** for both Brush and Eraser (owner, 2026-12-01). The Secondary color isn't used. Solid is the default.
5. **Path smoothing** (on/off, default off): the controller smooths pointer samples (a short centripetal Catmull-Rom over the last points) before they reach core. Core stays input-agnostic.
6. **Settings:** the controller's `BrushSettings` gains `hardness`, `spacing`, `fill` and `smoothing`, shared by Brush and Eraser. Brush size stays one value shared by every tool (CLAUDE.md). Changing a setting adds no history entry and doesn't affect an active stroke.
7. **Tool options bar**, Brush and Eraser section, in Paint.NET's order: size, Hardness (slider + %), Spacing (slider + %), Fill, Path smoothing, Antialiasing. Pressure Sensitivity appears only once ADR 0005's pen input exists, with no placeholder (ADR 0009 §2).
8. **Room for brush types and presets (owner, 2026-12-01).** Paint.NET's tip is round only, so this ADR ships round only. Brush types (square, textured, …) and a **brush palette** that saves and recalls brush settings, as in GIMP, are a later **Hoshi extra** with their own ADR. To keep that open:
   - core's tip is an enum with one variant today (`TipShape::Round`), not a bool;
   - the controller's `BrushSettings` is a plain `Copy` value type holding everything a preset needs (shape, hardness, spacing, fill, smoothing, antialiasing; size stays the shared toolbar value). A preset store can serialize it later without reshaping it.
9. **Not in this ADR:** blend modes (ADR 0004) and pressure (ADR 0005).

## Alternatives considered

- **Stamping always, with no capsule fast path:** simpler, but slower for the common case (low spacing) and a bigger behavior change.
- **Additive (accumulating) stamps:** overlaps would darken, which is not what Paint.NET or today's Hoshi strokes do.
- **Smoothing in core:** it couples core to input timing. The controller already owns gestures.

## Consequences

- Strokes look like Paint.NET's, with soft edges and dotted spacing, and the eraser gets the same controls for free.
- `BrushTip` grows; `.hoshi` files store pixels, not brush settings, so nothing changes in the file format.
- Spacing above 50 % costs one stamp per step. Coverage stays bounded by the stroke's area.

## Implementation slices

1. **Core hardness:** `stroke.rs` (+ its tests) · done when the falloff is pinned by an oracle and antialiasing off ignores hardness.
2. **Core spacing:** `stroke.rs` resampling with the carried remainder, plus the capsule fast path · after 1 · also closes #59.
3. **Core fill styles:** `stroke.rs` takes an optional `FillPattern` mask · after 1.
4. **Controller settings + smoothing:** `tools/settings.rs`, `tools/brush.rs` · after 1–3.
5. **Bar controls:** `ui/tool-options-bar.slint`, `src/tool_options.rs`, catalogs · after 4.

## Parity notes

This unblocks Paint.NET's Paintbrush and Eraser options except pressure (ADR 0005) and Selection Quality, which needs selections (ADR 0001). Deliberate difference: none planned.

## Open questions

Answered by the owner on 2026-12-01: the defaults are 75 % / 15 %; brush types and a brush palette are a later Hoshi extra (§8); fill gaps are untouched (§4). Still open: Paint.NET's exact spacing unit (undocumented). Hoshi defines spacing as a % of the diameter and tunes it by eye.

[er]: https://paint.net/doc/latest/EraserTool.html
