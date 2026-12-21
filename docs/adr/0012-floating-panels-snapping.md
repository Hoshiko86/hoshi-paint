# 0012. Panels always float, with edge snapping instead of docking

- Status: Accepted (owner, 2026-12-01); §3 amended 2026-12-17 and shipped
  (#474); slice 4b shipped (#452), 4c shipped (#478, 2026-12-17), 4d shipped
  (#486, 2026-12-17), 4e shipped (#490, 2026-12-17),
  4f shipped (#495, 2026-12-17); late native init no longer resets panels (#497)
- Date: 2026-12-01
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0008 (floating panel windows), ADR 0009 (workspace layout;
  §4 defaults, §5 Tools, §7 remembered layout), #287, `docs/TOOL_PANELS.md`

## Context

- **Owner test on Windows (2026-12-01, screen recordings):** panel fading
  works. But docking ("pinning") gets in the way, the Tools panel starts docked
  and doesn't feel like it floats, and the floating Layers panel has extra
  space above its header. The owner asked for **less pinning and more edge
  snapping: panels always float.**
- **Paint.NET 5.2 (owner recording, 2026-12-01):** its four tool windows
  (Tools, History, Layers, Colors) always float. They start at the corners of
  the canvas area, snap to its edges and to each other as they're dragged, and
  stay in their corners when the main window moves or resizes. There's no
  docking and no layout-reset menu command (`docs/MENUS.md`).
- **Hoshi today:** every panel header has a placement dropdown (Float, Left,
  Right, Top, Bottom) and a dock toggle (pin icon). `panel_layout.rs` and
  `panel_hosts.rs` reserve canvas space for docked panels. Floating panels
  are owned windows on Windows and macOS (ADR 0008, #294, #307) and in-window
  on Linux (#315). Both fade over the canvas (#322, #333).

## Decision

**1. Panels always float.** Docking is retired:
- Headers lose the placement dropdown and the dock toggle. A header holds the
  title, panel-specific controls (Colors' More/Less) and Close.
- `PanelPlacement`'s Left, Right, Top and Bottom, the docked hosts, and the
  dock geometry in `panel_layout.rs` and `panel_hosts.rs` are removed. The
  canvas always uses the whole workspace.
- Tools is always the two-column floating window (ADR 0009 §5's docked forms
  are dropped).
- The panel rail still opens and closes each panel (ADR 0009 §4).

**2. Snapping while moving and resizing.** One pure function decides, shared
by both floating modes:

```rust
// apps/desktop/src/snap.rs: logical pixels, workspace coordinates
pub(crate) struct Snap { pub(crate) rect: FloatRect, pub(crate) anchor: Anchor }
pub(crate) fn snap(moving: FloatRect, workspace: FloatRect, others: &[FloatRect],
                   gesture: Gesture /* Move | Resize(ResizeEdge) */) -> Snap;
```

- **Distance:** an edge within **10 px** of a target jumps onto it. The nearest
  target wins on each axis independently.
- **Targets:**
  - the four workspace edges, with the panel inside and flush;
  - other open panels' edges: flush outside (A's left on B's right) when they
    overlap on the other axis, and aligned (A's top on B's top);
  - for a resize, only the moving edges snap.
- **Anchor:** after a move or resize, each axis records which workspace edge
  the panel touches: `Start`, `End`, or `None` (`Anchor { x, y }`). A
  top-right panel is `{ x: End, y: Start }`.

**3. Snapped panels follow the workspace; free panels stay put** (amended by
the owner, 2026-12-17, after a Windows test). When the workspace moves or
resizes (window move, resize, maximize, DPI change), a panel anchored on
either axis keeps its distance from each anchored edge, and an axis with
`None` keeps its offset from the workspace's start; it's then clamped inside
the workspace, as before. It follows **live**, while the window is being
dragged, not only when the drag ends. A panel anchored on **neither** axis
(`Anchor { x: None, y: None }`) doesn't move with the main window at all and
isn't clamped: it stays where the user put it on screen. Every owned panel
still minimizes and restores with the main window. On Windows and macOS this
applies to the owned windows in screen coordinates (`panel_windows/owned.rs`);
Linux in-window panels live inside the main window, so they keep following it
(`floating_hosts.rs`). Implementation: #470 (PR #474).

**4. Defaults are Paint.NET's corners, flush.** All four panels open, at their
preferred sizes: Tools top-left `{Start, Start}`, Colors bottom-left
`{Start, End}`, History top-right `{End, Start}`, Layers bottom-right
`{End, End}`. This amends ADR 0009 §4: the panels touch the workspace edges
(Paint.NET's look) instead of being inset by the dock gap, and the interim
"Tools docked left" default goes away.

**5. Remembered layout stores rects and anchors.** ADR 0009 §7 stands, but the
saved state per panel is `open`, `rect` and `anchor` (no placement), plus
Colors More/Less. **Reset layout** goes in a new **View** menu (owner,
2026-12-01) and restores §4's defaults.

**6. Fading follows the image and the pointer** (owner, 2026-12-01; amends
ADR 0008 §5):
- **Over the image only:** the overlap test uses the document's on-screen
  rectangle (canvas origin + view offset, image size × zoom, clipped to the
  canvas viewport), not the whole workspace. A panel over the gray area
  around the image stays opaque, and nothing fades with no document open.
- **Opaque only while in use:** a panel is opaque while the pointer is over it
  or while it's being moved or resized. Keyboard focus no longer keeps it
  opaque (amended by ADR 0017 §5: a keyboard-focused panel stays opaque). When the pointer leaves, or the drag ends, it fades at once (the
  150 ms animation stays).

## Alternatives considered

- **Keep docking alongside snapping:** two layout systems to maintain, and the
  owner finds docking intrusive. Paint.NET has none.
- **Native OS snapping only:** Windows Snap and macOS tiling work on top-level
  windows against the screen, not against Hoshi's canvas or sibling panels,
  and don't exist for Linux in-window panels.
- **Magnetic grid:** more complex, not Paint.NET.

## Consequences

- Less code: dock geometry, docked hosts and placement menus go away. A
  panel's body still has one component, now with one host per floating mode.
- The canvas never shrinks for panels. Panels over it fade (ADR 0008 §5).
- Docked-layout tests (`dock_positions.rs`, `docking.rs`, parts of
  `panel_lifecycle.rs`) are replaced by snapping and anchoring tests. These
  are deletions decided here, not lost coverage: the floors still apply.
- The fade rule's change ships on its own, ahead of the slices (#361).
- `#357` (layout model) is reworked for rects and anchors before Codex starts
  it.

## Slices (filed as each prerequisite merges)

1. **`snap.rs`:** the pure snapping and anchoring function (+ unit tests). No
   UI change.
2. **Linux in-window:** snapping during move and resize, and anchoring when the
   workspace changes (`floating_hosts.rs`).
3. **Windows/macOS owned windows:** the same in screen coordinates, following
   the main window (`panel_windows.rs`).
4. **Always float:** remove docking, placement dropdowns, dock toggles and dock
   geometry; Tools always two columns; fix the Layers header spacing; update
   the docs and screenshots. Likely one PR per panel plus a cleanup PR.
5. **Layout:** corner defaults with anchors, `layout.json` (the reworked #357),
   restore at startup, and View → Reset layout.
