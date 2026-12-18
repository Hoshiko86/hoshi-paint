# 0008. Floating panels: owned tool windows (Windows/macOS), in-window panels (Linux/iPad)

- Status: Accepted (owner, 2026-11-19); §2 amended (owner, 2026-11-30): attach
  ownership after creation instead of an attributes hook; amended by ADR 0012
  (2026-12-01): panels always float, so the docking parts here no longer
  apply; `panel_windows.rs` is now the `panel_windows/` module
- Date: 2026-11-19
- Deciders: owner (approve), Claude (architect)
- Related: ADR 0006 (Slint), ADR 0007 (theme), ADR 0005 (platform services)

## Context

A floating panel (Colors, History, Shape Properties, and soon Brush) is a
separate Slint `Window`, which is a plain top-level OS window today. Owner
report (2026-11-19):

- Panels hide behind other apps' windows when Hoshi Paint has focus.
- They look like separate applications: their own OS title bar and taskbar
  entry.

**Owner decisions (2026-11-19):**
- On Windows and macOS, panels stay real OS windows (they can move to a second
  monitor), but they are owned by the main window.
- On Linux, and later iPad, floating panels live inside the main window.

What the pinned stack offers. The sources checked 2026-11-19 are Slint 1.18.1
and winit 0.30.13 from `Cargo.lock`:

- **Slint feature `unstable-winit-030`.**
  - `BackendSelector::with_winit_window_attributes_hook` runs on every window's
    `WindowAttributes` before the window is created.
  - `WinitWindowAccessor` (`with_winit_window`, `on_winit_window_event`) gives
    access to an existing window and its events.
  - The API is unstable across Slint minors, but the version is pinned
    (`=1.18.1`).
- **Windows:** `WindowAttributesExtWindows::with_owner_window(HWND)` makes an
  owned window: it stays above its owner, minimizes and restores with it, and is
  hidden with it. `with_skip_taskbar(true)` removes the taskbar button.
- **macOS:** `with_parent_window(handle)` calls
  `addChildWindow_ordered(…, NSWindowAbove)`. The panel stays above the main
  window and moves with it.
- **X11:** `with_parent_window` embeds the panel, which confines it to the
  parent's client area, and winit has no `WM_TRANSIENT_FOR`.
- **Wayland:** no parent or owner support in winit 0.30. Compositors also
  ignore client window positioning.
- So Linux has no reliable owned-window path.
- **All platforms:** `Window::drag_window()` and `drag_resize_window()` start
  an OS move or resize from our own UI.

## Decision

1. **Two floating modes, chosen per platform at compile time.** Docked panels
   are unchanged on every platform.
   - **Owned window (Windows, macOS):** the panel is its own OS window owned
     by the main window (items 2–3).
   - **In-window (Linux X11/Wayland, iPad later):** the panel is drawn inside
     the main window, above the canvas, and can be dragged within the main
     window (item 4). There is no OS window, so it can't hide behind other
     apps or appear in a taskbar, and it behaves the same on X11 and Wayland.
     iPad has a single window per scene, so it uses this mode too.
   - `apps/desktop/src/panel_windows.rs` exposes the mode as one
     `const FLOATING: FloatingMode` chosen with `cfg`. The rest of the app
     asks it, never `cfg` directly.

2. **Ownership attached after creation (owned-window mode).** *(Amended
   2026-11-30.)* The first time a floating panel window is shown, and the main
   window's native window exists, `panel_windows.rs` links the two through the
   platform's own API, using both windows' raw handles
   (`slint::Window::window_handle()`, feature `raw-window-handle-06`).
   - **Windows:** set the panel's owner to the main window
     (`SetWindowLongPtrW(GWLP_HWNDPARENT, main HWND)`). An owned window stays
     above its owner and minimizes and restores with it. Removing its taskbar
     button needs a spike: either attach while the panel is hidden, before
     it is first displayed, or set `WS_EX_TOOLWINDOW` (the panel is
     undecorated from item 3 on, so the tool-window frame doesn't show).
   - **macOS:** `[mainNSWindow addChildWindow:panelNSWindow
     ordered:NSWindowAbove]`.
   - Attaching is idempotent, so showing a panel again is a no-op. A missing
     or unsupported handle leaves the panel unowned; it never panics.
   - **Why not the attributes hook (the 2026-11-19 plan):** Slint 1.18.1 runs
     `with_winit_window_attributes_hook` when it creates a window adapter
     (`i-slint-backend-winit` `lib.rs:894-897`), that is, in
     `PanelWindow::new()` at startup, before the main window has a native
     handle. The hook therefore cannot name the owner (found while
     implementing #289).

3. **Panel chrome is ours (owned-window mode).** Floating panel windows have
   no OS frame (Slint's `no-frame` window property; amended 2026-11-30, since
   the attributes hook isn't used).
   - `ToolPanelFrame`'s header (title, placement menu, dock and close buttons)
     becomes the drag handle and calls `drag_window()` on press.
   - Its edges call `drag_resize_window()` on press.
   - Panels look like Hoshi panels and follow the theme (ADR 0007).

4. **In-window panels (Linux, iPad).** `main-window.slint` gets one floating
   host per panel, above the canvas and docked hosts. Each reuses the same
   panel body the docked and window hosts use, so there is one body component
   per panel and no duplicated UI.
   - Position and size are `AppWindow` properties, kept inside the main
     window's bounds when the window resizes.
   - `ToolPanelFrame`'s header drags the host and its edges resize it, both in
     Slint.
   - The panel layout (`panel_layout.rs`) treats floating panels as overlays:
     they don't change the canvas area.
   - In this mode the floating OS windows (`ColorPickerWindow`, …) are never
     shown.

5. **Translucent over the canvas** (owner, 2026-11-19). A floating panel that
   overlaps any part of the canvas viewport becomes translucent so the image
   shows through. It is fully opaque again while the pointer is over it or one
   of its controls has keyboard focus, so it stays usable, as with Paint.NET's
   translucent tool windows. A panel that doesn't overlap the canvas is always
   opaque. Docked panels never overlap the canvas.
   - **Opacity:** one compiled theme token, `floating-panel-opacity`
     (default 0.6), not themeable for now (ADR 0007 §1). The change animates
     over about 150 ms.
   - **Overlap:** the panel's rectangle against the canvas viewport's rectangle,
     both in screen coordinates. It is recomputed when the panel or the main
     window moves or resizes, and when the canvas layout changes.
   - **In-window mode (Linux, iPad):** Slint `opacity` on the floating host. It
     needs no platform code.
   - **Owned-window mode:** whole-window alpha through the OS, confined to
     `panel_windows.rs`. Windows: `WS_EX_LAYERED` +
     `SetLayeredWindowAttributes(LWA_ALPHA)` (`windows-sys` is already a
     dependency). macOS: `NSWindow::setAlphaValue` (`objc2-app-kit` is already
     a dependency; it adds the `NSWindow` feature). Rendering is unchanged.
     *(Unverified until slice 4's spike: layered-window alpha with Slint's
     software renderer on Windows.)*

6. **Tests.**
   - Attaching (amended 2026-11-30) is unit-tested where it is pure: which
     windows get attached (panels yes, main window no), idempotence, and a
     missing handle leaving the panel unowned.
   - The in-window hosts are tested headless: drag, clamping to the window on
     resize, z-order above the canvas, and docking and undocking.
   - OS ownership (staying above, minimizing together, no taskbar entry) is
     checked by native smoke on Windows and macOS CI where it can be observed;
     otherwise it is a manual checklist item in `docs/TESTING.md`.
   - The headless testing backend has no native handles, so attaching is a
     no-op there.
   - The overlap rule (rectangles, hover and focus → opaque) is a pure
     function with unit tests. In-window opacity is tested headless.

## Consequences

- Windows and macOS panels behave like Paint.NET's tool windows. Linux panels
  behave the same on X11 and Wayland, and iPad inherits the in-window mode.
- Linux users can't drag a floating panel onto a second monitor. This is
  accepted (owner), and docking still works.
- Ownership uses only stable Slint API (raw window handles) plus platform
  calls. Panel chrome (item 3) still needs Slint's `unstable-winit-030`
  `WinitWindowAccessor` for `drag_window()`; a Slint upgrade must re-check it
  (ADR 0006's upgrade notes).
- Platform `cfg` code lives only in `panel_windows.rs`, in line with ADR 0005's
  platform boundary.
- On macOS, child windows move with the main window. That matches macOS
  palette conventions.

## Slices

1. **Owned windows (Windows/macOS):** `panel_windows.rs`, `FloatingMode`,
   attach-after-creation on first show (starting with the Windows taskbar
   spike), unit tests and a manual check (#289).
2. **Panel chrome:** undecorated floating windows, `ToolPanelFrame` drag and
   resize handles.
3. **In-window panels (Linux):** floating hosts in `main-window.slint`, drag,
   resize and clamping, `panel_layout` overlay handling, and the Linux
   `FloatingMode`.
4. **Translucent over the canvas:** the overlap rule, in-window opacity, and
   OS alpha on Windows/macOS (starting with a short spike on Windows
   layered-window alpha with the software renderer).
