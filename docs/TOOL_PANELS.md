# Window layout and tool panels

The desktop window follows ADR 0009. From top to bottom:

1. **Command bar:** Undo, Redo, Commit, Cancel and the zoom
   buttons (zoom out, fit, reset view, zoom in). The **panel rail** sits on the
   right of this bar.
2. **Document tabs.**
3. **Tool options bar:** the options for the selected tool (below).
4. **Workspace:** the canvas and any docked panels (Tools is docked left at
   startup).
5. **Status bar:** the selected layer's name (editable), the image size and the
   zoom.

Every row has a fixed height, so switching tools never moves the canvas.

![Main window: Tools docked left, Shapes options in the tool options bar, an active ellipse, and the Layers and History panels docked right](images/workspace.png)

## Tools panel

The **Tools** panel holds the tools: **Shapes**, **Brush**, **Eraser** and
**Color Picker**.
- **Docked left or right** (left at startup): one column, with a slim header
  holding only the dock/float toggle and Close.
- **Floating:** two columns, like Paint.NET's Tools window, with the same slim
  header. The dock button returns it to its last docked edge.
- **Docked top or bottom:** a wrapping row, with the normal header.

The Primary and Secondary swatches are in the Colors panel. X (swap) and D
(reset) work while the canvas has focus.

## Tool options bar

The bar under the tabs shows only the options that work for the selected tool.
Missing features aren't shown as disabled placeholders.

- **Brush and Eraser:** size, Hardness, Spacing, Fill, Path smoothing and
  antialiasing, in Paint.NET's order (extra controls go into the **»** menu when
  the bar is narrow). Brush size is one value shared by every tool.
- **Shapes:** shape type (Rectangle, Ellipse), draw mode, outline width, line
  style, fill pattern, antialiasing and **Finish**. Changing the shape type
  also changes the active shape.
- **Color Picker:** sampling (layer, image or screen), sample size and what
  happens after a click. With **Screen** selected, **Pick from screen** starts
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
| **Tools** | The four tools (above). | Docked left |
| **Colors** | Opens compact: Primary/Secondary swatches with swap and reset, plus the hue/saturation wheel. **More >>** adds the RGB, HSV and Alpha sliders, Hex, original/current with Restore, and the palette ([palette guide](PALETTES.md)). | Floating |
| **Layers** | Layers listed top first: a thumbnail of the layer's committed pixels, the name, and a visibility box on the right. Click a row to select it; rename it inline. The bottom toolbar has Add, Delete, Move Up, Move Down and Properties. **Layer Properties** (sliders button, or double-click a row) sets visibility and opacity together. Each action is one undo step. | Closed |
| **History** | The undo history; click an entry to jump to it ([disk history](DISK_HISTORY.md)). | Closed |

![Colors, compact view](images/colors-compact.png)

The toggles run in Paint.NET's order: Tools, History, Layers, Colors. The defaults become Paint.NET's (all four
panels floating at the canvas corners, remembered across restarts) after ADR 0008's
floating panels ship (#287).

Every panel header can place it on the left, right, top or bottom, or float it.
Each panel moves independently of the others. Short docks scroll their content.
Closing a panel hides it, and reopening restores current values. Docking,
floating and closing keep the editable shape preview and the undo history.
Pending numeric edits apply before a panel is hidden.

### Floating panels

A floating panel draws its own header instead of an operating-system title
bar: drag the header to move it, and drag any edge or corner to resize it (down
to the panel's minimum size). The dock button returns it to its last docked edge.

- **Windows and macOS:** each floating panel is its own window, owned by the
  main window (ADR 0008). It stays above the main window, minimizes and
  restores with it, has no taskbar or Dock entry, and can move to another
  monitor.
- **Linux:** floating panels live inside the main window, above the canvas.
  They stay within the workspace, and a window resize pulls them back inside.
  Moving or resizing a panel brings it to the front. A newly floated panel
  starts at the workspace's top-left corner; after that it keeps its own
  position and size, including after docking and floating again.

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
- `src/panel_windows.rs` owns the platform's floating mode (owned windows on
  Windows and macOS, in-window on Linux), native ownership, the frameless
  move and resize, native fading (layered-window alpha on Windows, `alphaValue`
  on macOS) and the only `unsafe` window calls. It also owns each window's
  single winit event filter, so other code must not call
  `on_winit_window_event`.
- `src/floating_hosts.rs` holds the in-window geometry (move, resize, clamping)
  and the fade rule (`overlaps`, `faded`), with no platform code.
- `ui/tool-options-bar.slint` and `src/tool_options.rs` read and write the tool
  settings through one adapter.
- `src/panel_layout.rs` calculates dock rectangles with no UI or document
  dependency: stable panel order, spacing, adaptive horizontal bands and a
  minimum canvas size.
- `src/panel_hosts.rs` applies those rectangles to the main view. Dock location
  and window size determine the layout; document edits don't.

Adding a panel means adding a `PanelId`, a panel description and host bindings,
not copying pairwise positioning code. Platform window code stays in
`panel_windows.rs`; the core and controller stay shared across platforms.
