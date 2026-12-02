# Hoshi Paint desktop app

The production desktop UI, built with Slint ([ADR 0006](../../docs/adr/0006-desktop-ui-toolkit.md)).
Editing behavior lives in `hoshi-core` and `hoshi-controller`; this crate is the
Slint adapter. The window layout follows [ADR 0009](../../docs/adr/0009-workspace-layout.md);
[window layout and panels](../../docs/TOOL_PANELS.md) describes it with screenshots.

## Build and run

Install rustup and the platform's native linker/toolchain. The repository pins
Rust **1.100.0** and Slint **1.18.1**, with resolved dependencies in Cargo.lock.
Linux needs pkg-config and fontconfig development files plus the X11/Wayland,
fontconfig and xkbcommon runtime libraries. On Ubuntu, start with:

```sh
sudo apt-get install build-essential pkg-config libfontconfig-dev libxkbcommon-x11-0
```

On macOS install Xcode command-line tools. On Windows use the MSVC Rust toolchain
with Visual Studio C++ build tools. Then, from the repository root:

```sh
cargo run --package hoshi-desktop --locked
```

The app uses Slint's software renderer; it doesn't enable the Qt, Skia or GPU
renderers. To select the desktop backend explicitly, set `SLINT_BACKEND` to
`winit-software`. No server, credentials or network connection is needed after
the dependencies have been downloaded.

The window starts in the operating system's light or dark scheme.

For the managed Debian 13 cloud machine, `bash scripts/setup-cloud-linux.sh`
prepares rootless packages using signed Debian indexes. Source
`scripts/cloud-env.sh` in each new shell: it activates the retained toolchain,
local pkg-config sysroot, runtime libraries and a four-job build limit.

## Documents

File offers New, Open, Open Recent, Save, Save As, Save All, Close, Close All and
Exit. Each open image has its own tab and undo history. Save `.hoshi` to keep
layers, PNG for lossless transparency, or JPEG (with quality and flattening
confirmation). See [document management](../../docs/DOCUMENT_MANAGEMENT.md) for
shortcuts and limits. Linux native file dialogs need an XDG desktop portal
provider.

Canvases go up to 262,144 pixels per side with sparse tiles; display work follows
the viewport, not the document size ([large images](../../docs/LARGE_IMAGES.md)).
Undo history spills to compressed disk storage with no fixed cap
([disk history](../../docs/DISK_HISTORY.md)).

## The window

From top to bottom: the command bar (with the **panel rail** on its right), the
document tabs, the **tool options bar** for the selected tool, the workspace, and
the status bar. The **Tools** panel is docked left at startup.

The panel rail toggles **Tools**, **History**, **Layers** and **Colors**, in Paint.NET's order. Each panel can
float or dock on the left, right, top or bottom, independently of the others.
Placement is remembered for the current session.

Floating panels draw their own header: drag it to move the panel, and drag an
edge or corner to resize it. On Windows and macOS each one is a window owned by
the main window (always above it, minimized with it, no taskbar or Dock entry).
On Linux they float inside the main window. On every OS, a panel over the
canvas fades to 60 % until you point at it, so the image shows through
([floating panels](../../docs/TOOL_PANELS.md#floating-panels)).

## Tools

- **Shapes.** Choose Rectangle or Ellipse in the tool options bar, then drag on
  the canvas. Release keeps the shape editable (below). The bar also has draw
  mode (fill, outline, or both), outline width (0.01–65,536 canvas pixels,
  inset inside the bounds), line style, fill pattern, antialiasing and
  **Finish**. Settings apply live to the active shape and to future shapes
  ([shape rendering](../../docs/SHAPE_RENDERING.md)).
- **Brush** and **Eraser.** The tool options bar has size, **Hardness** (default
  75 %), **Spacing** (default 15 %), **Fill**, **Path smoothing** and
  antialiasing, in Paint.NET's order; narrow windows move the extra controls
  into the **»** menu. Brush and Eraser share these values, brush size is shared
  by every tool, and they carry across tabs. A change applies to the next
  stroke ([brush engine](../../docs/adr/0010-brush-engine.md)).
- **Color Picker.** Left click samples into Primary, right click into Secondary.
  Sampling reads the current **Layer** or the whole **Image**; holding Ctrl
  samples the image for that click. The bar also sets the sample size and
  whether to switch back to the previous tool after a click. Choose **Screen**
  and click **Pick from screen** to sample anywhere on the desktop (below).

Fill-only and outline-only shapes use Primary. With both, outlines use Primary
and fills use Secondary. Right-drag starts a shape with the roles reversed.

## Editing a shape

- Hold **Shift** while drawing for a square or circle; press or release it during
  the drag to toggle the constraint live. **Alt** draws from the center.
- Drag any of the eight square handles: corners resize both dimensions, edge
  midpoints resize one. The opposite handle stays fixed (within pixel rounding),
  even after rotation; crossing it flips the shape. **Shift** keeps the aspect
  ratio from the start of the drag, **Alt** resizes around the center.
- Drag the round handle above the top edge to rotate in one-degree steps;
  **Shift** snaps to 15°. Drag the central crosshair to move the pivot.
- Drag inside the shape to move it. Handles keep their screen size when zoomed.
- **Enter**, **Escape**, **Finish** or a click outside commits the shape as one
  undo step (Escape commits, as in Paint.NET). The command bar's **Cancel**
  discards it.
- The Shapes tool options bar’s **»** menu has numeric X, Y, Width and Height
  with an aspect lock ([shape editing](../../docs/SHAPE_EDITING.md)).

## Colors

Primary and Secondary start as black and white; their swatches are in the Colors
panel. Click a swatch to choose which
slot you're editing. **X** swaps them and **D** resets them, while the canvas
has focus.

The Colors panel opens compact: the swatches (with swap and reset) and a
hue/saturation wheel. **More >>** adds:

- RGB (0–255), HSV (degrees and percentages) and Alpha sliders whose tracks show
  the reachable colors;
- Hex, as `#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA` (press Enter to apply);
- **Original / Current** with **Restore**, which returns to the color you had
  when Colors opened, without committing the shape or adding history;
- named-color search and the editable, saved palette
  ([palette guide](../../docs/PALETTES.md)).

Changes apply live. While a shape is active the panel says **Editing the active
shape**; otherwise the color applies to the next drawing and existing pixels stay
unchanged.

## Layers and History

The **Layers** panel lists layers top first. Each row shows a thumbnail of the
layer's committed pixels (updated when an edit is committed), the name, and a
visibility box on the right. Click a row to select it, and rename the selected
layer inline or in the status bar. The bottom toolbar's Add, Delete, Move Up and
Move Down are each one undo step. **Layer Properties**
(the sliders button, or double-click a row) sets visibility and opacity (0–255)
together as one undo step; Cancel or Escape changes nothing. Any of these commits
an active shape first.

The **History** panel lists committed actions, the current state and grayed redo
entries; click a step to jump to it. Commit or cancel an active shape first. The
first row means **Oldest available state**, not necessarily the original image.

Undo and redo are also in the command bar, the **Edit** menu, and on
Ctrl/Cmd+Z and Ctrl/Cmd+Y. Ctrl/Cmd+Shift+Z is reserved for Layers → Rotate /
Zoom, as in Paint.NET.

## Keyboard shortcuts

Shortcuts work from any Hoshi window, including floating panels, except while
typing in a text field or while a dialog is open. Tooltips and menus show each
one, from the same table ([ADR 0011](../../docs/adr/0011-keyboard-shortcuts.md)).

| Keys | Action |
| --- | --- |
| Ctrl/Cmd+N, O, S, Shift+S, Alt+S, W, Shift+W | New, Open, Save, Save As, Save All, Close, Close All |
| Ctrl/Cmd+Tab, Ctrl/Cmd+Shift+Tab | Next and previous tab |
| Ctrl/Cmd+Z, Ctrl/Cmd+Y | Undo, Redo |
| Ctrl/Cmd++ (or =), Ctrl/Cmd+−, Ctrl/Cmd+B, Ctrl/Cmd+0 | Zoom in, zoom out, zoom to window, actual size |
| Ctrl/Cmd+R, Ctrl/Cmd+Shift+R, Ctrl/Cmd+Shift+F | Resize, Canvas Size, Flatten |
| F5, F6, F7, F8 | Show or hide Tools, History, Layers, Colors |
| X, D | Swap colors, reset colors to black and white |
| Enter, Esc | Commit the active shape (Esc also ends a Space pan) |
| `[` `]` (with the canvas focused) | Outline width down / up (Ctrl: by 5) |
| Arrow keys (with an active shape) | Nudge the shape |

## Navigation

**Ctrl/Cmd + wheel** zooms about the pointer. A plain wheel pans vertically
(trackpads also pan horizontally); **Shift + wheel** pans horizontally.
**Space + left-drag** or **middle-drag** pans without changing the tool, shape or
history. Release, Escape, capture loss or focus loss end temporary navigation;
Space in a text field stays text. The command bar and the **View** menu have
zoom in, zoom out, zoom to window (fit) and actual size (reset view).

Losing window focus or pointer capture commits an unfinished brush stroke; a
released active shape survives. Clicks and zero-area drags paint no stray pixels.

## Image menu

**File → New…** sets up an image. The **Image** menu has Resize, Canvas Size,
horizontal and vertical flips, 90° and 180° rotations, and Flatten. The size
dialogs take pixels, inches or centimeters with an aspect lock; Resize also takes
percentages, resolution, the eight Paint.NET resampling modes and gamma
correction (Bicubic and gamma correction by default). Canvas Size uses a
nine-point anchor and crops or pads without scaling. See
[resampling](../../docs/RESAMPLING.md) and
[Image menu parity](../../docs/IMAGE_MENU.md).

**Not yet available:** selections, text, gradients, rounded rectangles, lines
and curves, and layer blend modes. Core support for a feature doesn't
mean its UI has shipped; [PARITY.md](../../docs/PARITY.md) tracks the gaps.

## Screen sampling

Select the Color Picker, set Sampling to **Screen**, and click **Pick from
screen**. Pick a visible pixel on any connected display, or press Escape to
cancel. The opaque RGB result goes to the selected color slot, updating an
active shape without committing it. Sampling adds no undo entry. Clicking the
canvas still samples the canvas.

- **Windows:** a temporary desktop overlay catches the click and shows an
  eyedropper cursor. Coordinates cover the whole virtual desktop, including
  monitors left of or above the primary display.
- **macOS:** AppKit's `NSColorSampler` supplies its loupe and cursor. The system
  may ask for screen-recording permission.
- **Linux:** the desktop portal's `Screenshot.PickColor` request, including on
  Wayland. It needs a session bus and a portal backend that implements
  PickColor (such as GNOME or KDE); otherwise Colors shows an error. A bare Xvfb
  session doesn't provide it.

Protected content may not be sampleable. Sampling returns the displayed color,
not an image's original pixel or alpha. No screenshot is saved or uploaded.

The waiting cursor is an outlined Lucide pipette with a tip hotspot, tested
under X11 at 1x and 2x scale. Slint 1.18.1's `MouseCursor.custom` is
experimental, so `.cargo/config.toml` enables its compiler flag and the toolkit
version stays pinned; recheck native cursors on toolkit upgrades.

## Validation

```sh
cargo xtask test lint      # rustfmt + clippy -D warnings
cargo xtask test unit      # unit, integration and doc tests
cargo xtask test smoke     # native smoke examples (Linux: Xvfb)
cargo xtask test coverage  # line coverage with floors
```

[docs/TESTING.md](../../docs/TESTING.md) describes the suites. The integration
tests run Slint's headless software renderer, dispatch synthetic pointer, key and
focus events, and compare rendered pixels. They aren't physical-input or OS
capture tests. Each native smoke example opens a real winit window, for
example:

```sh
SLINT_BACKEND=winit-software HOSHI_DESKTOP_SNAPSHOT=target/desktop.png \
  xvfb-run -a cargo run --package hoshi-desktop --example smoke --locked -- desktop_smoke
```

Prefer `cargo xtask test smoke desktop_smoke`, which sets this up.

CI builds and tests on Windows, macOS and Ubuntu, runs the smoke suite, and
uploads unsigned **debug** executables as `desktop-<os>` artifacts (smoke
screenshots go to `smoke-snapshots-<os>`). They need the runtime libraries above
and aren't installers or signed bundles.

## Rendering and open checks

Each refresh composites the visible viewport on the CPU and copies it into a
Slint pixel buffer; #137 removes that copy. Dirty-tile redraw and a GPU renderer
are later steps. No GPU, zero-copy or latency claim is made.
Development builds optimize the core, controller, software renderer and Slint
core while keeping debug info ([resize measurements](../../docs/RESIZE_PERFORMANCE.md)).

Still to verify on real hardware: pointer capture outside the window, native
IME, mixed-DPI monitors, X11/Wayland manual input, screen readers and release
performance budgets. iPad/iOS is a separate toolkit decision
([Apple-host checklist](../../docs/IOS_SPIKE_CHECKLIST.md)).

## License and attribution

Hoshi Paint and the selected Slint license option are GPL-3.0-only; Help → About
keeps the Slint attribution. Icons are Lucide 1.71.0 (ISC / Feather MIT). See
[third-party notices](../../THIRD_PARTY_NOTICES.md). A complete transitive license
inventory remains a packaged-release gate.
