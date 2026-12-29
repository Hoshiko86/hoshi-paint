# Window layout and tool panels

The desktop window follows ADR 0009. From top to bottom:

1. **Command bar:** Undo, Redo, Commit, Cancel and the zoom
   buttons (zoom out, fit, reset view, zoom in). The **panel rail** sits on the
   right of this bar.
2. **Document tabs.**
3. **Tool options bar:** the options for the selected tool (below).
4. **Workspace:** the canvas and any open floating panels.
5. **Status bar:** the selected layer's name (editable), the image size and the
   zoom.

Every row has a fixed height, so switching tools never moves the canvas.

![Main window: Tools docked left, Shapes options in the tool options bar, an active ellipse, and the Layers and History panels docked right](images/workspace.png)

## Tools panel

The **Tools** panel holds **Move Pixels**, **Move Selection**, **Rectangle Select**,
**Lasso Select**, **Ellipse Select**, **Magic Wand**, **Line / Curve**, **Shapes**, **Paint Bucket**,
**Gradient**, **Brush**, **Eraser**, **Pencil**, **Color Picker** and **Clone Stamp**. It opens at startup
with two columns, like Paint.NET's Tools window.

Press M repeatedly in quick succession to cycle between Move Pixels and Move Selection.
Press P for Pencil. Press S repeatedly in quick succession
to cycle through Rectangle Select, Lasso Select, Ellipse Select and Magic Wand.
With Lasso Select, drag a freehand outline. Ctrl-drag adds to the selection and
Alt-drag subtracts from it.

- **Move Selection** moves only the outline. Pixels never change. Drag inside
  the selection to move it, or drag a corner or edge handle to resize it.
  Shift keeps the shape and Alt scales about the center. Right-drag to rotate
  or hold Shift while rotating to snap to 15° increments. Drag the center dot
  to move the pivot. Arrow keys nudge the selection 1 px, or 10 px with Ctrl.

Press F for Paint Bucket. With a solid fill, left-click for the primary color
or right-click for the secondary color. Patterns use both colors. Right-click
to reverse them.

Press G for Gradient. Drag on the canvas to preview a gradient from
the primary color to the secondary color. Click **Finish shape** to apply it.

Press L for Clone Stamp. Ctrl-click to set the source, then drag elsewhere
to copy pixels from that area.

The Primary and Secondary swatches are in the Colors panel. X (swap) and D
(reset) work while the canvas has focus.

## Tool options bar

The bar under the tabs shows only the options that work for the selected tool.
Missing features aren't shown as disabled placeholders.

- **Move Pixels:** drag to move pixels in the selection or, with no selection,
  the whole layer. Drag a handle to resize, right-drag to rotate around the
  pivot, or hold Ctrl (Command on macOS) on the first drag to copy.
  **Resampling** offers the same eight methods as Resize Image, from Bicubic
  (the default) to Nearest Neighbor. Changing the method updates floating
  pixels immediately without adding an undo step. The choice carries across
  tools and tabs.
  Press Enter, click **Finish**, or switch tools to place the floating pixels.
- **Brush and Eraser:** size, Hardness, Spacing, Fill, Path smoothing and
  antialiasing, in Paint.NET's order (extra controls go into the **»** menu when
  the bar is narrow). Brush size is one value shared by every tool.
- **Clone Stamp** shares the Brush controls except Fill.
- **Shapes:** shape type (Rectangle, Ellipse), draw mode, outline width, line
  style, fill pattern, antialiasing and **Finish**. Changing the shape type
  also changes the active shape.
- **Rectangle Select and Ellipse Select** share **Selection mode**. In **Normal**,
  drag to set the bounds or hold Shift for a square or circle. **Fixed Ratio**
  keeps the width and height in proportion as you drag. The ratio starts at
  1:1 and accepts decimals. **Fixed Size** uses whole pixels and starts at
  100 × 100. Each fixed mode remembers its last valid width and height when
  you switch modes or tools.
- **Gradient** starts with the Linear type. The seven type buttons are Linear,
  Linear (Reflected), Diamond, Radial, Conical, Spiral (Clockwise) and Spiral
  (Anticlockwise). **Mode** applies either Color or Transparency. **Repeat**
  can hold the endpoint values (None), restart the transition (Wrapped) or
  reverse it on each pass (Reflected). Conical and both spirals disable Repeat.
  Changing an option updates the preview in place. **Finish shape** applies
  the gradient in one undo step.
- **Magic Wand and Paint Bucket** share three settings. **Flood mode** matches
  connected pixels by default (**Contiguous**). Choose **Global** to include
  disconnected matches. **Sampling** reads the active **Layer** by default or
  the composite of visible layers with **Image**. **Tolerance** runs from 0%
  (exact matches) to 100% (all colors) and defaults to 50%. Hold Shift for
  Global or, with Paint Bucket, Ctrl for Image on a single click.
  Paint Bucket also has a **Fill** menu with the same patterns as Brush.
  It remembers its own choice when you switch tools.
- **Color Picker:** sampling (layer, image or screen), sample size and
  **After click** (stay with the picker, return to the previous tool or switch
  to Pencil). With **Screen** selected, **Pick from screen** starts
  the operating system's screen picker. Clicking the canvas still samples the
  canvas.

Line style and fill pattern use graphical selectors: the closed control
previews the current choice, and every dropdown row draws its pattern.

## Panel rail and panels

The panel rail toggles each panel. A checked button means that panel is open,
wherever it is placed. Clicking the button again closes it, exactly like the
panel's own close button.

| Panel | Contents | Default |
|---|---|---|
| **Tools** | The five tools (above). | Top-left |
| **Colors** | Opens compact: Primary/Secondary swatches with swap and reset, plus the hue/saturation wheel. **More >>** adds the RGB, HSV and Alpha sliders, Hex, original/current with Restore, and the palette ([palette guide](PALETTES.md)). | Bottom-left |
| **Layers** | Layers listed top first: a thumbnail of the layer's committed pixels, the name, and a visibility box on the right. Click a row to select it; rename it inline. The bottom toolbar has Add, Delete, Move Up, Move Down and Properties. **Layer Properties** (sliders button, or double-click a row) sets visibility and opacity together. Each action is one undo step. | Bottom-right |
| **History** | The undo history; click an entry to jump to it ([disk history](DISK_HISTORY.md)). | Top-right |

![Colors, compact view](images/colors-compact.png)

The toggles run in Paint.NET's order: Tools, History, Layers, Colors. All four
panels float and move independently. Closing a panel hides it while keeping
the editable shape preview and the undo history. Reopening it restores its
current values.
Pending numeric edits apply before a panel is hidden.

The app remembers the panel layout between sessions.
By default, all four panels open flush with their workspace corners at their
preferred sizes. They follow those corners when the workspace changes size.
**View → Reset Layout** reopens every panel, restores its default size and
corner, and returns Colors to its compact view.

F5, F6, F7 and F8 toggle Tools, History, Layers and Colors respectively.
Add Ctrl+Shift to any of those keys to reopen and reset just that panel.
Resetting Colors also returns it to its compact view.

### Floating panels

A floating panel draws its own header instead of an operating-system title
bar: drag the header to move it, and drag any edge or corner to resize it (down
to the panel's minimum size).

- **Windows and macOS:** each floating panel is its own window, owned by the
  main window (ADR 0008). It stays above the main window, minimizes and
  restores with it, has no taskbar or Dock entry, and can move to another
  monitor.
- **Linux:** floating panels live inside the main window, above the canvas.
  They stay within the workspace, and a window resize pulls them back inside.
  Moving or resizing a panel brings it to the front. A panel keeps its
  position and size for the current session.

**Fading:** a floating panel turns 60 % opaque when it overlaps any visible
part of the image and the pointer is elsewhere. Hovering, moving or resizing
the panel makes it fully opaque. Panels stay opaque over the gray workspace
and when no document is open. Panning and zooming update the fade as the image
moves. The change animates over 150 ms, even if the panel keeps keyboard focus.

![Linux: the floating Colors panel fades over the image; Layers and History are docked right](images/floating-faded.png)

Open the **»** menu in the Shapes tool options bar for numeric bounds (X, Y,
Width, Height and the aspect lock).

Buttons use Lucide outline icons with hover tooltips and accessible names. Text
is kept where it carries a value or choice: document names, field labels,
dropdown choices and menu entries. See THIRD_PARTY_NOTICES.md for the ISC and
Feather MIT notices.

## Implementation boundaries

- Each panel has one body component and a floating host (`ui/tools.slint`,
  `ui/colors.slint`, `ui/layers.slint`, `ui/history.slint`). The
  matching `src/*.rs` module keeps both hosts in sync and forwards actions to
  the controller. It doesn't duplicate document-editing logic.
- `src/panel_windows/` owns the platform's floating mode (owned windows on
  Windows and macOS, in-window on Linux), native ownership, the frameless
  move and resize, native fading (layered-window alpha on Windows, `alphaValue`
  on macOS) and the only `unsafe` window calls. It also owns each window's
  single winit event filter (`owned.rs` for the main window and `fade.rs` for
  panel windows), so other code must not call `on_winit_window_event`.
- `src/floating_hosts.rs` holds the in-window geometry (move, resize, clamping)
  and the fade rule (`overlaps`, `faded`), with no platform code.
- `ui/tool-options-bar.slint` and `src/tool_options.rs` read and write the tool
  settings through one adapter.
- `src/panel_hosts.rs` runs the layout pass for the floating hosts. Panels
  never dock (ADR 0012), so the canvas always fills the workspace
  (`canvas-layout-*` in `main-window.slint`).
- `src/layout.rs` holds the saved layout (rects, anchors, Colors expansion),
  the Paint.NET corner defaults and Reset Layout; `src/snap.rs` decides
  snapping.

Adding a panel means adding a layout `Panel`, a floating host and its bindings,
not copying pairwise positioning code. Platform window code stays in
`panel_windows/`; the core and controller stay shared across platforms.
