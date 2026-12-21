# 0017. Accessibility and universal design: seams built in from v0.0.0

- Status: Accepted (PR 742, 2026-12-21)
- Date: 2026-12-21
- Deciders: owner (approve), Claude (architect)
- Related: `docs/V0_0_0.md` (release gate: "UI accessibility … must have
  documented outcomes"), #13 (release acceptance), ADR 0005 (platform
  services), ADR 0006 (Slint), ADR 0007 (theme tokens and contrast), ADR 0011
  (one command table and dispatcher), ADR 0012 (panel fade), ADR 0016
  (localization), #571 (SETTINGS epic), `docs/PARITY.md` (Accessibility row)

## Context

The owner wants accessibility and universal design built in early, so a more
universal approach never needs a large refactor later (owner, 2026-12-21).
v0.0.0 also needs a written accessibility outcome.

What exists on main (`158b808`, counted 2026-12-21):

- Slint's `accessibility` feature is on (`apps/desktop/Cargo.toml`). Slint maps
  `accessible-*` properties to the platform accessibility APIs through
  AccessKit on the winit backend.
- The `.slint` files set `accessible-label` 98 times, `accessible-role` 10,
  `accessible-value` 4, `accessible-action` 5 and `accessible-description` 3.
  Desktop tests query the tree by accessible label about 200 times. Nothing
  checks that every interactive element is labelled.
- Accessible text comes from the locale catalogs (ARCHITECTURE.md invariant).
- Contrast: theme tokens with WCAG 2.1 contrast tests for both built-in themes
  (ADR 0007, `theme.rs`).
- Keyboard: one command table with menu access keys and shortcuts (ADR 0011),
  but the canvas itself is pointer-only: no tool can draw, place or adjust a
  shape from the keyboard.
- Font sizes are literals in 12 `.slint` files; there is no UI text size
  independent of the OS scale factor.
- Panels fade over the image (ADR 0012) and there are a few `animate` blocks.
  Nothing reads the OS "reduce motion" or "reduce transparency" preference.
- Shape and selection handle hit areas are a fixed 8 px (`HANDLE_RADIUS`,
  controller `lib.rs`), the same for mouse, pen and (later) touch.
- No high-contrast theme and no detection of the OS high-contrast mode.
- The canvas exposes nothing to assistive technology: no description of the
  image, tool, zoom or selection, and no announcement when an action commits.

A raster editor can't make the picture itself fully non-visual, but almost
everything around it can be: commands, settings, layers, history, colors with
numeric values, dialogs, and status. Paint.NET 5.1 added a high-contrast
canvas border (`docs/PARITY.md`).

## Decision

Accessibility is a cross-cutting quality like localization: each seam below
has one owner in the code, and new UI goes through it from now on. Targets:
WCAG 2.2 AA where it applies to desktop software, and each platform's screen
reader (Narrator/NVDA, VoiceOver, Orca) as the test client.

1. **Semantics are complete and checked.** Every interactive Slint element
   has an `accessible-role` and an `accessible-label` from the catalogs, and a
   value where it has one (sliders, number boxes, toggles, color slots), plus
   its actions and keyboard handling. A lint in `cargo xtask test lint`
   enforces what can be read statically (role, label, value binding and a
   key handler on every focusable control, standard widgets and our wrappers
   included), with a shrinking baseline file, like the cast ratchet; the
   keyboard-walk tests (8) cover behavior the lint can't see.
2. **Everything is reachable without a pointer.** Every command in the ADR
   0011 table is reachable from a menu or a key; every panel and dialog has a
   visible focus ring and a complete Tab order. The canvas gets a keyboard
   cursor later (slice 7), feeding the same controller pointer API, so tools
   need no keyboard code of their own. It is an explicit **cursor mode**
   (toggled by a key from the ADR 0011 table): only inside it do arrows move
   the cursor and Space/Enter press and release (Shift+Space for the
   secondary button); Esc or focus loss releases a held press like a lost
   pointer capture (commits, #77) and leaves the mode. Outside cursor mode
   every ADR 0011 key keeps its meaning (arrows nudge active shapes, Space
   pans, Enter commits). The controller's input stays device-independent:
   logical viewport coordinates plus modifiers, as the pointer API takes
   today (it converts to document space itself), which also serves pen and
   touch; slice 7 tests the cursor under zoom, pan and display scaling.
3. **Sizes scale from tokens.** Font sizes, spacing and minimum target sizes
   are theme tokens (ADR 0007), multiplied by a **UI scale** setting
   (100–200 %, #571) on top of the OS scale factor. Interactive targets are at
   least 24×24 px at 100 % (WCAG 2.2, 2.5.8).
4. **Hit tolerance is a controller setting, not a constant.** Handle and nub
   hit radii are given in screen pixels by the adapter (mouse, pen, touch, UI
   scale) instead of a fixed `HANDLE_RADIUS`.
5. **One motion and transparency policy.** A desktop `MotionPolicy` reads
   the OS reduce-motion and reduce-transparency preferences (through the
   platform services of ADR 0005) plus a setting override. Panel fade, any
   `animate` and marching-ants speed consult it; with reduced motion,
   transitions are instant and panels don't fade. A panel holding keyboard
   focus stays opaque (amends ADR 0012, which dropped focus from the
   fade rule): a faded focus ring can fall below ADR 0007's 3:1 floor, and
   contrast tests check the ring as composited, not only the opaque tokens.
6. **Color is never the only signal, and high contrast is a theme.** States
   (selected tool, hidden layer, active slot) also change shape, text or
   icon. A built-in High Contrast theme joins Light and Dark, and the OS
   high-contrast mode selects it by default. Every color field shows numeric
   values.
7. **The canvas has a text side.** The controller offers a typed status
   summary (image size, active layer, tool, zoom, selection bounds, active
   edit) with no text; the desktop turns it into localized text as the
   canvas's accessible description, and announces committed history actions
   ("Rectangle", "Undo: Rectangle") through a status element. Whether Slint
   1.18 can raise a live-region announcement is *(unverified)*; slice 6 checks
   it first and falls back to an accessible description change.
8. **Verified by tests and by people.** Automated: the lint (1), keyboard-walk
   tests per panel and dialog through the Slint testing backend, contrast
   tests (ADR 0007). Manual, recorded per release in `docs/ACCESSIBILITY.md`:
   one screen-reader pass per OS through the v0.0.0 acceptance scenario, a
   keyboard-only pass, and 200 % UI scale.

### v0.0.0 outcome (the release gate)

v0.0.0 ships with seams 1, 3, 4 and 5 in place and the lint baseline
shrinking; seams 2 (canvas keyboard cursor), 6 (High Contrast theme) and 7
(canvas text side) may follow in 0.1.0. The release notes state these limits.
The manual pass is recorded before the tag, not claimed from Linux CI alone,
step by step against the acceptance scenario (`docs/V0_0_0.md`):

- **Must pass** (blocks the tag): every menu command, panel, dialog and
  setting is reachable and operable by keyboard with a visible focus ring;
  the screen reader names every control and reads its value; file steps
  (new, open, save, export) work by keyboard alone.
- **Permitted gaps** (listed in the release notes): painting, drawing and
  transforming on the canvas need a pointer until seam 2; the screen reader
  doesn't describe canvas content until seam 7; no High Contrast theme until
  seam 6.

Anything else that fails blocks the release.

## Alternatives considered

- **Leave accessibility to roadmap 0.8.0** (PARITY.md today). Rejected by the
  owner: retrofitting focus order, token sizes and a canvas text model after
  dozens of panels exist is the large refactor this ADR avoids.
- **Match Paint.NET only.** Parity is the floor here, not the goal (owner,
  2026-12-21).
- **A separate accessible mode or UI.** Duplicates every feature and drifts.
  One UI with complete semantics serves everyone.

## Consequences

- Every new Slint control needs role, label and focus handling, or the lint
  fails. Codex issues touching UI list the catalogs and this lint.
- Sizes stay compiled lengths in `DesktopTheme` (ADR 0007); community theme
  files stay color-only. UI scale multiplies those lengths at runtime; the
  theme file format doesn't change.
- The controller loses a constant (`HANDLE_RADIUS`) and gains settings.
- Manual screen-reader checks need the owner's hardware or a cloud desktop.

## Implementation slices

Each is one concern; files are listed in the issue.

1. **Accessibility lint with a baseline** — `xtask`: every `TouchArea`/
   `FocusScope`-based control in `apps/desktop/ui/` has role and label;
   existing gaps go in a baseline file that may only shrink.
2. **Typography and target-size tokens** — move every `font-size` literal
   into `DesktopTheme` tokens; add a minimum-target token; no visual change at
   100 %.
3. **Hit tolerance as a setting** — replace `HANDLE_RADIUS` with a
   controller setting in screen pixels; the desktop passes it; default 8.
4. **MotionPolicy** — read OS reduce-motion (Windows, macOS, GNOME/KDE);
   panel fade and animations honor it; a keyboard-focused panel stays opaque.
5. **UI scale setting** — multiply the tokens from slice 2 (after #571's
   settings store).
6. **Canvas text side** — controller status summary, localized description,
   commit announcements; first check Slint live-region support.
7. **Canvas keyboard cursor** — cursor mode (§2): arrows and Space/Enter
   drive the controller pointer API in logical viewport coordinates; visible
   cursor; works with every tool; tests under zoom, pan and display scaling.
8. **High Contrast theme** — theme file plus OS high-contrast detection.
9. **Keyboard-walk tests** — per panel and dialog, Tab order and focus ring.
10. **`docs/ACCESSIBILITY.md`** — the manual pass checklist and its results.

## Parity notes

Paint.NET 5.2: high-contrast canvas border (added in 5.1). Hoshi aims beyond
parity here (owner, 2026-12-21).

## Open questions

- Does Slint 1.18 expose AccessKit live regions? (slice 6 checks)
- Default UI scale on small high-DPI laptops: keep 100 % or follow the OS text
  size where one exists (Windows "Text size", macOS has none)?
