# Paint.NET parity inventory

As of **2026-12-30**. Compares Paint.NET **5.2** (released 2026-11-10) with Hoshi
Paint at current `main` (the Slint desktop app `apps/desktop`, ADR 0006, + `hoshi-core` + `hoshi-controller`).

Hoshi Paint is *inspired by* Paint.NET's workflow. It is an original
implementation with original assets (Lucide icons, own palettes, own algorithms)
and uses no Paint.NET branding, artwork or trade dress. "Parity" here means
comparable user-facing capability, not identical UI or bit-identical pixels.
Paint.NET .NET plugins are **not** binary compatible; a future Wasm effect API is
planned instead ([ROADMAP.md](ROADMAP.md)). iPad/iOS work starts after desktop parity.

The full Paint.NET 5.2 menu tree, with shortcuts and where each command is in
Hoshi, is in [MENUS.md](MENUS.md).

## Legend

| Mark | Meaning |
| --- | --- |
| ✅ | Done in Hoshi (shipped in the desktop app or core) |
| 🟡 | Partial: what is missing is stated |
| 📋 | Planned with an open GitHub issue |
| ❌ | Missing; a roadmap version is given when [ROADMAP.md](ROADMAP.md) names one |
| (5.x) | Paint.NET version that introduced or renamed the feature, per the release posts |
| (unverified) | Not confirmed by any fetched first-party page |

## Sources (Paint.NET side)

All fetched on 2026-11-12. The official docs live at
[getpaint.net/doc/latest](https://www.getpaint.net/doc/latest/), which redirects to
`paint.net/doc/latest`. Page revisions date from 4 March 2026 to 24 October 2026. A
few pages still have older text: for example, the Menu Bar page quotes "33 effects
in seven sub menus", and the Adjustments count on that page is also stale. The
per-category Effects pages are used instead.

- Doc index and Features: [index.html](https://www.getpaint.net/doc/latest/index.html)
- Release posts: [5.0](https://blog.paint.net/2023/01/10/paint-net-5-0-is-now-available/) (2023-01-10),
  [5.1](https://blog.paint.net/2024/11/12/paint-net-5-1-is-now-available/) (2024-11-12),
  [5.2](https://blog.paint.net/2026/11/10/paint-net-5-2-is-now-available/) (2026-11-10),
  [5.2 alpha build 9719](https://blog.paint.net/2026/08/10/paint-net-5-2-alpha-build-9719/) (new effects)
- System requirements and downloads: [GitHub releases](https://github.com/paintdotnet/release/releases)
- `www.paint.net/roadmap.html` returned HTTP 403 through the session proxy, so its change log was not read.
  The release posts cover the same features.

Key release facts:

- **5.0**: pen pressure (Windows Ink); path smoothing and spacing for all brush
  tools; GPU rendering for almost all effects and adjustments; new GPU effect
  plugin system; Exposure, Highlights / Shadows, Temperature / Tint; Straighten,
  Drop Shadow, Bokeh Blur (replaces Unfocus); Adaptive and Lanczos resampling;
  Line/Curve Straight mode.
- **5.1**: full color management (Image → Color Profile, Windows Advanced
  Color on HDR/WCG displays); Sketch Blur, Square Blur, and Median Blur (moved from
  Noise → Median); Settings → Canvas customization. Canvas Size no longer fills
  with the Secondary color by default.
- **5.2**: FP32 layer rendering engine; new versioned FileType plugin system
  (RGBA64, CMYK, RGBA FP16); Plugin SDK on NuGet; CICP (AVIF/JPEG XL/PNG); HDR
  tone-mapped to SDR on load; 8 new effects; Ctrl selects Image sampling for Paint
  Bucket and Color Picker; Eraser fill pattern. Renames: "Move Selected Pixels" →
  **Move Pixels** and "Copy Merged" → **Copy Flattened**. Also new: Nearest
  Neighbor (Antialiased) for Move Pixels, PNG tEXt/iTXt metadata preservation, an
  Uzbek translation, .NET 11, experimental Wine (Linux/Mac).
- **6.0 (announced in the 5.2 post)**: a new .PDN format; first up are high bit-depth
  formats, new blend modes and layer folders, then adjustment layers, text layers and HDR.

---

## Tools

Docs: [ToolsWindow](https://www.getpaint.net/doc/latest/ToolsWindow.html),
[Toolbar](https://www.getpaint.net/doc/latest/Toolbar.html),
[KeyboardMouseCommands](https://www.getpaint.net/doc/latest/KeyboardMouseCommands.html),
plus each tool page that is linked in the table.

The **Tools panel** (#283, two columns, always floating, ADR 0012)
exposes Move Pixels, Line/Curve, Shapes (Rectangle, Ellipse), Paintbrush,
Eraser and the canvas Color Picker. Each tool's options are in the **tool options bar** (#249, ADR 0009).
Screen sampling is the Color Picker's **Screen** source. The controller `Tool`
enum also has `Pan`, which has no button.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Tools window | Icon grid, F5 toggle, Ctrl+Shift+F5 reset; tool drop-down Alt+T | 🟡 | Tools panel (#283), two columns; F5 (#375); always floats and snaps (ADR 0012, #381), opens top-left; Ctrl+Shift+F5 reset (#419). Missing: Alt+T |
| Tool keys | S (cycles Rect/Lasso/Ellipse/Wand), M, Z, H, F, G, B, E, P, K, L, R, T, O (Line/Curve, then Shapes) | 🟡 | Letters with Paint.NET's cycling for the tools that exist (#404, ADR 0011 slice 3); the rest arrive with their tools |
| [Rectangle Select](https://www.getpaint.net/doc/latest/RectangleSelectionTool.html) | Normal / Fixed Ratio / Fixed Size; Shift = square | ✅ | Tools button and S key (#610); Normal / Fixed Ratio / Fixed Size in the tool options bar (#920, #944) |
| [Ellipse Select](https://www.getpaint.net/doc/latest/EllipseSelectionTool.html) | Shift = circle | ✅ | Tools button and the repeated-S cycle in the desktop (#812), on the controller tool with Shift circles and all five selection modes (#705) |
| [Lasso Select](https://www.getpaint.net/doc/latest/LassoSelectionTool.html) | Freeform outline | ✅ | Tools button and the S cycle Rectangle → Lasso → Ellipse → Magic Wand (#919), controller tool (#869) |
| [Magic Wand](https://www.getpaint.net/doc/latest/MagicWand.html) | Tolerance; Contiguous/Global flood (Shift = global); Layer/Image sampling | ✅ | Tools button and S key (#851), Flood mode, Sampling and Tolerance in the tool options bar (#853), controller tool (#846), core (#774, #786) |
| [Move Pixels](https://www.getpaint.net/doc/latest/MoveTools.html) (renamed 5.2) | Move/resize/rotate pixels, Ctrl = copy; resampling incl. Nearest Neighbor (Antialiased) (5.2) | ✅ | Tool in the desktop (#469): lift, move, Ctrl-copy, scale, rotate, Finish Pixels, one undo step (#429, #441, #454); eight resampling methods in the tool options bar (#958) |
| [Move Selection](https://www.getpaint.net/doc/latest/MoveTools.html) | Edits the outline only | ✅ | Second Tools button and the M cycle with Move Pixels, with handles, rotate and hover cursors (#1206); controller tool sharing Move Pixels' gestures (#1202), core live outline (#1179) |
| [Zoom tool](https://www.getpaint.net/doc/latest/ViewTools.html) | Left click in, right click out | 🟡 | Zoom buttons, View menu and Ctrl++/−/B/0 (#395), wheel zoom at the pointer; no Zoom tool |
| [Pan tool](https://www.getpaint.net/doc/latest/ViewTools.html) | H; Space+drag from any tool; middle drag | 🟡 | Middle-drag, Space+drag and H (#404); no Pan tool button |
| [Paint Bucket](https://www.getpaint.net/doc/latest/PaintBucket.html) | Tolerance, flood mode, Layer/Image sampling, Ctrl = Image (5.2); fill style, AA, blend mode | 🟡 | Tools button and F key (#851), Flood mode, Sampling and Tolerance (#853), Fill style with the eight patterns (#983, #991), controller tool (#849), core (#820). Missing: antialiasing, blend mode |
| [Gradient](https://www.getpaint.net/doc/latest/GradientTool.html) | 7 types: Linear, Linear (Reflected), Diamond, Radial, Conical, Spiral (Clockwise), Spiral (Anticlockwise); Color/Transparency mode; repeat modes; editable nubs | 🟡 | Tool button and G key (#1309); all 7 types, Color/Transparency mode and repeat modes in the options bar (#1316); drag, nubs, swap and commit (#1294). Missing: tool blend mode (waits on ADR 0004). Multi-stop gradients (#24) are a later Hoshi extra |
| [Paintbrush](https://www.getpaint.net/doc/latest/Paintbrush.html) | Decimal size, pressure (5.0), hardness, spacing (5.0), smoothing (5.0), fill style, AA, blend mode | 🟡 | Size, Hardness, Spacing, Fill, Path smoothing and AA in the tool options bar (ADR 0010, #377); Primary/Secondary by button; one history entry per stroke. B key (#404). Missing: pressure in the desktop (the controller takes it, #694; ADR 0005), blend mode |
| [Eraser](https://www.getpaint.net/doc/latest/EraserTool.html) | Size, pressure, hardness; fill pattern (5.2) | 🟡 | Shares the brush settings in the bar (#377); E key (#404). Missing: pressure in the desktop (controller: #694) |
| [Pencil](https://www.getpaint.net/doc/latest/Pencil.html) | 1-px aliased; blend mode | 🟡 | Tools panel and P key; 1-px Primary/Secondary strokes, one history entry each (#767). Missing: blend mode |
| [Color Picker](https://www.getpaint.net/doc/latest/ColorPicker.html) | Layer/Image sampling (Ctrl = Image, 5.2); six sampling sizes; after click: stay / previous tool / Pencil | ✅ | Left = Primary, right = Secondary; Layer/Image sampling with Ctrl = Image; region sizes; after click stay / previous tool (#166) / Pencil (#937); Screen source (Hoshi extra). K key (#404) |
| [Clone Stamp](https://www.getpaint.net/doc/latest/CloneStamp.html) | Ctrl+click source; size, pressure, hardness, spacing, smoothing, AA, blend mode | 🟡 | Tools button, L key and brush options (#1001), Ctrl+click source with a locked offset (#999), source and destination circles (#1003), core stroke (#992). Missing: pressure, blend mode |
| [Recolor](https://www.getpaint.net/doc/latest/RecolorTool.html) | Replaces Secondary with Primary; tolerance, sampling, brush options | ❌ | Not in an issue |
| [Text](https://www.getpaint.net/doc/latest/TextTool.html) | Font, size (points or Fixed 96 DPI), Bold/Italic/Underline/Strikeout, rendering mode, justification, AA; movable until commit | ❌ | Roadmap 0.6.0; tracker #567 |
| [Line/Curve](https://www.getpaint.net/doc/latest/LineCurveTool.html) | Straight (5.0) / Cubic Spline / Bézier; start/end caps; line and fill styles; AA; blend; right-drag rotate | 🟡 | Tool button and O key; draw, reshape, rotate, nudge (#494, #500, #507); options bar: curve type, start/end caps, width, dash, fill, AA (#524). Blend mode waits on layer blend modes (ADR 0004) |
| [Shapes](https://www.getpaint.net/doc/latest/ShapeTools.html) | Presets: rectangle, rounded rectangle, ellipse, diamond, trapezoid, parallelogram, triangles, polygons/stars, arrows, callouts, symbols (lightning, check, multiply, gear, heart); A / Shift+A cycle | 🟡 | Rectangle, Rounded Rectangle with Corner Size (#757), Ellipse (#249), Diamond, Trapezoid, Parallelogram, Triangle, Right Triangle (#1186), Pentagon to Octagon and 3- to 6-point stars (#1192), Arrow, Notched Arrow, Pentagon Arrow and Chevron Arrow (#1241) in the tool options bar; A / Shift+A cycle (#1286); Line/Curve is its own tool (ADR 0015). Missing: callouts, symbols |
| Shape: draw mode | Outline / Fill / Outline+Fill, Primary/Secondary roles | ✅ | Roles follow the mouse button |
| Shape: brush width | Decimal; `[` `]`, Ctrl = ±5 | ✅ | 0.01–65,536 px; same keys |
| Shape: line style | Dash styles in the toolbar | 🟡 | Solid, Dash, Dot, Dash-dot, Dash-dot-dot; no caps; dash gaps transparent in Fill & Outline, as in Paint.NET (#73) |
| Shape: fill style | Hatch patterns with both colors | 🟡 | 8 procedural patterns; full catalog missing |
| Shape: handles, move, rotate | Nubs; Shift aspect, Alt center; drag inside; right-drag rotates, Shift = 15°; arrows ±1, Ctrl ±10 | ✅ | All of these, plus a movable pivot and numeric X/Y/W/H (the bar's `»` menu, #306) |
| Toolbar: Antialiasing | Split button per tool | ✅ | One shared toggle in the tool options bar; Paintbrush and Eraser tips use it too |
| Toolbar: tool blend mode | Layer modes plus Overwrite | ❌ | SHAPE_RENDERING.md remaining work |
| Toolbar: Finish | Enter commits | ✅ | Enter, Esc (#50) or the commit icon; Enter also deselects, like Paint.NET |

## Selection

Docs: [SelectionTools](https://www.getpaint.net/doc/latest/SelectionTools.html),
[EditMenu](https://www.getpaint.net/doc/latest/EditMenu.html),
[KeyboardMouseCommands](https://www.getpaint.net/doc/latest/KeyboardMouseCommands.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Rect / ellipse / lasso / wand selections | See Tools | ✅ | Rectangle (#610), Lasso (#919), Ellipse (#812) and Magic Wand (#851) in the desktop |
| Selection modes | Replace, Add (union), Subtract, Intersect, Invert; Ctrl/Alt with left or right drag | 📋 | #52; `combine` modes: #168 |
| Selection clipping | Pixelated / Antialiased | 📋 | #52. Core clips committed edits and live previews to an antialiased mask (#364, #379); no Pixelated/Antialiased setting yet (no selection UI) |
| Select All / Deselect | Ctrl+A / Ctrl+D (or Enter) | ✅ | Edit menu + Ctrl+A/D (#484); Enter commits a live edit, then deselects (ADR 0011 slice 6) |
| Invert Selection | Ctrl+I | ✅ | Edit menu + Ctrl+I (#484). Deliberate difference: with nothing selected, Hoshi selects all (Paint.NET does nothing; owner, 2026-12-01) |
| Erase Selection / Fill Selection | Delete / Backspace | ✅ | Edit menu, Delete / Backspace (#751) |
| Copy Selection / Paste Selection | Ctrl+Alt+Shift+C / V; polygon JSON; Paste combine modes | ✅ | Edit menu and keys with all five combine modes (#984), polygon JSON codec (#964, #973) |
| Crop to Selection | Image menu, Ctrl+Shift+X | ✅ | Image menu and Ctrl+Shift+X (#751) |
| Zoom to Selection | Ctrl+Shift+B | ✅ | View menu and Ctrl+Shift+B; Zoom to Window when nothing is selected (#890) |
| Selection-limited adjustments/effects | Applies only inside the selection | 📋 | #52 (one `clip` path, ADR 0001) |

## Edit & clipboard

Docs: [EditMenu](https://www.getpaint.net/doc/latest/EditMenu.html),
[KeyboardMouseCommands](https://www.getpaint.net/doc/latest/KeyboardMouseCommands.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Edit menu | Present | ✅ | Undo and Redo (#395), selection commands (#484, #751), Cut/Copy/Copy Flattened/Paste and the paste variants (#855, #859, #897, #907), Copy/Paste Selection (#984) |
| Undo / Redo | Ctrl+Z / Ctrl+Y | ✅ | Plus toolbar and History. **Note:** Paint.NET binds Ctrl+Shift+Z to Layers → Rotate / Zoom, not Redo. Hoshi follows Paint.NET: Ctrl+Shift+Z is unbound, reserved for Rotate / Zoom; Caps Lock fixed (#41) |
| Cut / Copy / Paste | Ctrl+X/C/V; Copy with no selection copies the layer; Paste selects and activates Move Pixels | ✅ | Edit menu and keys with the system clipboard (#855, #859); Paste floats the pixels in Move Pixels (#857) |
| Copy Flattened (renamed 5.2) | Ctrl+Shift+C, all layers | ✅ | Edit menu and Ctrl+Shift+C (#855) |
| Paste into New Layer | Ctrl+Shift+V | ✅ | Edit menu and Ctrl+Shift+V (#897); one undo step (#879) |
| Paste into New Image | Ctrl+Alt+V, sized to the clipboard | ✅ | Edit menu and Ctrl+Alt+V, also with no image open (#907). History shows Paste and Finish Pixels as two entries |
| Paste canvas-resize prompt | Offered when the paste is larger than the canvas | ✅ | Desktop prompt (#989) on the controller's grow-to-fit paste (#971) |
| New image sized from clipboard | File → New defaults to the clipboard image size | ❌ | IMAGE_MENU.md "clipboard-based defaults" |

## View

Docs: [ViewMenu](https://www.getpaint.net/doc/latest/ViewMenu.html),
[ViewTools](https://www.getpaint.net/doc/latest/ViewTools.html),
[StatusBar](https://www.getpaint.net/doc/latest/StatusBar.html),
[ImageList](https://www.getpaint.net/doc/latest/ImageList.html),
[SettingsDialog](https://www.getpaint.net/doc/latest/SettingsDialog.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| View menu | Present | 🟡 | Zoom In/Out, Zoom to Window, Actual Size (#395); Reset Layout (#419). Pixel Grid (#449). No Rulers or Units |
| Zoom In / Out | Ctrl++ / Ctrl+−, Ctrl+wheel; fixed steps up to 6400% | 🟡 | Buttons, View menu, Ctrl++ (or =) / Ctrl+− (#395), Ctrl+wheel at the pointer; ×1.2 steps, not Paint.NET's fixed steps |
| Zoom to Window | Ctrl+B (pressing twice restores) | 🟡 | Ctrl+B, View menu, Fit button (#395); pressing twice doesn't restore |
| Actual Size | Ctrl+0 | ✅ | Ctrl+0, View menu, reset-view button (#395) |
| Status-bar zoom slider/box | Slider and percent box | 🟡 | Zoom label only |
| Pixel Grid | View menu and toolbar; shown at ≥200% | 🟡 | View menu at ≥4 device pixels per image pixel (#449) |
| Rulers | Highlights the selection bounds and cursor | ❌ | |
| Units | Pixels / Inches / Centimeters (View menu or status bar) | 🟡 | Only in the New/Resize dialogs |
| Keyboard scrolling | PgUp/PgDn, Home/End, Space+arrows | ❌ | |
| Canvas customization (5.1) | Settings → Canvas: drop shadow, border color, checkerboard brightness | ❌ | |
| Image list (tabs) | Live thumbnails, drag reorder, unsaved asterisk, context menu | 🟡 | Thumbnails, dirty marker, close, tooltip; no drag reorder |
| Image switching | Ctrl+Tab / Ctrl+PgUp/PgDn | 🟡 | Ctrl+Tab and Ctrl+Shift+Tab |
| Center new/opened image | Centered in the window | 📋 | #31 |
| High-DPI-correct input | | ✅ | Physical-to-document mapping uses the scale factor |

## Image menu

Docs: [ImageMenu](https://www.getpaint.net/doc/latest/ImageMenu.html),
[KeyboardMouseCommands](https://www.getpaint.net/doc/latest/KeyboardMouseCommands.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Crop to Selection | Ctrl+Shift+X | ✅ | Image menu and Ctrl+Shift+X (#751) |
| Resize | Ctrl+R; percent or absolute; aspect lock; resolution; print size | ✅ | [IMAGE_MENU.md](IMAGE_MENU.md) |
| Resampling | Bicubic (default), Bicubic (Smooth), Bilinear, Bilinear (Low Quality), Adaptive (Sharp), Lanczos, Fant, Nearest Neighbor; gamma correction | 🟡 | All 8 plus gamma. No golden-image comparison yet. Hoshi's own Adaptive (Sharp) policy |
| Canvas Size | Ctrl+Shift+R; anchor; Fill: Transparent, Primary, Secondary, White, Black | 🟡 | Anchor works; fill is Transparent or Secondary only |
| Flip Horizontal / Vertical | | ✅ | |
| Rotate 90° CW / 90° CCW / 180° | Ctrl+H / Ctrl+G / pressing either twice | 🟡 | Commands done; no shortcuts |
| Color Profile (5.1) | Assign/Convert; sRGB, Adobe RGB, Display P3, ProPhoto RGB, .icc/.icm import/export | ❌ | sRGB only |
| Flatten | Ctrl+Shift+F | ✅ | |
| Resolution units | Per the New/Resize dialogs | 🟡 | Pixels/inch only (physical sizes accept cm) |

## Layers (incl. blend modes)

Docs: [LayersMenu](https://www.getpaint.net/doc/latest/LayersMenu.html),
[LayersWindow](https://www.getpaint.net/doc/latest/LayersWindow.html),
[WorkingWithLayers](https://www.getpaint.net/doc/latest/WorkingWithLayers.html),
[BlendModes](https://www.getpaint.net/doc/latest/BlendModes.html),
[RotateZoom](https://www.getpaint.net/doc/latest/RotateZoom.html).

The **Layers panel** (#275, #290) lists layers top first with thumbnails and
visibility. Its toolbar offers Add, Delete, Duplicate, Merge Layer Down, Move
Up/Down and Properties. Every edit is one undo step. Rename is inline and in
the status bar.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Layers window | F7; thumbnails, visibility checkboxes, drag reorder | ✅ | #275, #290: thumbnails, visibility; F7 (#375); floats and snaps (ADR 0012); drag reorder (#510) |
| Add New Layer | Ctrl+Shift+N; transparent, above the active layer | ✅ | Toolbar button, Layers menu, Ctrl+Shift+N (#400); inserts above the active layer (#324) |
| Delete Layer | Ctrl+Shift+Delete; the last layer can't be deleted | ✅ | Toolbar button, Layers menu, Ctrl+Shift+Delete (#400) |
| Duplicate Layer | Ctrl+Shift+D | ✅ | Toolbar button (#334), Layers menu, Ctrl+Shift+D (#400); "<name> copy" above the original |
| Merge Layer Down | Ctrl+M | ✅ | Toolbar button, Layers menu and shortcut (#447) |
| Toggle Layer Visibility | Ctrl+, | ✅ | Row check box, Layers menu, Ctrl+, (#400) |
| Import From File | One or more files as layers; grows the canvas | ✅ | Layers menu, one or more files, one layer each (#995); grows the canvas, one undo step per file (#978) |
| Layer Flip H/V, Rotate 180° | Active layer only | ❌ | Image-level only |
| Rotate / Zoom | Ctrl+Shift+Z; roll/tilt, pan, zoom, quality, tiling (Transparent/Wrap/Mirror), sampling | ❌ | |
| Go to Top/Above/Below/Bottom | Alt/Ctrl+Alt+PgUp/PgDn | ✅ | Go to Layer Above/Below: Alt+PgUp/PgDn and Layers menu (#400); Top/Bottom via Layers menu and shortcuts (#447) |
| Move Layer Up/Down/Top/Bottom | Alt+Shift / Ctrl+Alt+Shift + PgUp/PgDn | ✅ | Up/Down: buttons, Layers menu, Alt+Shift+PgUp/PgDn (#400); Top/Bottom via Layers menu and shortcuts (#447) |
| Layer Properties | F4 or double-click: name, visible, blend mode, opacity | 🟡 | #277: button, double-click, F4 and Layers menu (#400); visibility and opacity as one step. Missing: blend mode, name field |
| Layer opacity | Slider in Properties | ✅ | #190, PR #277: synchronized 0–255 Slider/SpinBox; OK applies visibility + opacity as one undoable entry; no live preview |
| Blend modes (14) | Normal, Multiply, Additive, Color Burn, Color Dodge, Reflect, Glow, Overlay, Difference, Negation, Lighten, Darken, Screen, Xor | 📋 | All 14 per-pixel formulas in core, exact against the owner's Paint.NET 5.2 references (#351, ADR 0004); not a layer property or UI yet |
| Layer count | Limited by memory | ✅ | Limited by memory, with a defensive reader bound |
| FP32 layer rendering (5.2) | Avoids multi-layer rounding artifacts | 📋 | Rounding pinned (FP32 straight colour, half-up, #348); multi-layer compositing waits on the owner's 3-layer references (`docs/BLEND_REFERENCE.md`) and ADR 0013's tile cache |
| Layer folders, new blend modes (6.0 plan) | Announced, not shipped | ❌ | Paint.NET hasn't shipped these either |

## Adjustments

Docs: [AdjustmentsMenu](https://www.getpaint.net/doc/latest/AdjustmentsMenu.html),
[Curves](https://www.getpaint.net/doc/latest/Curves.html),
[Levels](https://www.getpaint.net/doc/latest/Levels.html).

Hoshi has an Adjustments menu with shortcuts (#1077) and a schema-driven dialog with
live preview (#1074, ADR 0002), including Auto-Level and the 5.0 adjustments
Exposure, Highlights / Shadows and Temperature / Tint. Missing: a background job
runner for slow previews (tracker #561).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Live preview + selection clipping | Dialog preview | ✅ | Schema-driven dialog with live preview (#1074), clipped to the selection, one history entry (#785); runs on the UI thread, no background job runner yet |
| Auto-Level | Ctrl+Shift+L; no dialog; equivalent to Levels → Auto | ✅ | Adjustments → Auto-Level and Ctrl+Shift+L (#1235, #1259) |
| Black and White | Ctrl+Shift+G; no dialog | ✅ | Adjustments menu and Ctrl+Shift+G (#1077) |
| Brightness / Contrast | Ctrl+Shift+T | ✅ | Adjustments menu, dialog and Ctrl+Shift+T (#1074, #1077) |
| Curves | Ctrl+Shift+M; Luminosity or RGB | ✅ | Adjustments → Curves… and Ctrl+Shift+M; curve editor in Luminosity and RGB modes, live preview, one undo step (#1217, core #1198) |
| Exposure (5.0) | | ✅ | Adjustments → Exposure… with live preview (#1299) |
| Highlights / Shadows (5.0) | | ✅ | Adjustments → Highlights / Shadows… with live preview (#1319) |
| Hue / Saturation | Ctrl+Shift+U; hue, saturation, lightness | ✅ | Adjustments menu, dialog and Ctrl+Shift+U (#1076, #1080) |
| Invert Alpha | Ctrl+Alt+I | ✅ | Adjustments menu and Ctrl+Alt+I (#875, #1077) |
| Invert Colors | Ctrl+Shift+I | ✅ | Adjustments menu and Ctrl+Shift+I (#1077) |
| Levels | Ctrl+L; per-channel input/output/gamma, Auto | ✅ | Menu, dialog and Ctrl+L; input/output/gamma per R/G/B (#1092), Auto button (#1328), input and output histograms (#1334) |
| Posterize | Ctrl+Shift+P; 2–64 levels; alpha (5.0) | 🟡 | Menu, dialog and Ctrl+Shift+P; R/G/B levels with Linked checkbox (#1052, #1077, #1332). No alpha channel option |
| Sepia | Ctrl+Shift+E; intensity (5.0) | ✅ | Menu, intensity dialog and Ctrl+Shift+E (#1052, #1077) |
| Temperature and Tint (5.0) | | ✅ | Adjustments → Temperature / Tint… with live preview (#1305) |

## Effects

Docs: [EffectsMenu](https://www.getpaint.net/doc/latest/EffectsMenu.html): nine
submenus (Artistic, Blurs, Color, Distort, Noise, Object, Photo, Render,
Stylize). Hoshi's Effects menu (#1077) has 10 effects so far, with Repeat (Ctrl+F). The rest of the built-in effects are scoped for roadmap
0.4.0 (tracker #562) and external effects through Wasm for 0.7.0.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Repeat last effect | Ctrl+F; same parameters, no dialog | ✅ | Effects → Repeat and Ctrl+F (#1071, #1077) |
| GPU effect rendering | All but Quantize and Red Eye Removal (5.1) | ❌ | CPU-only core |

### Artistic

Doc: [EffectsArtisticMenu](https://www.getpaint.net/doc/latest/EffectsArtisticMenu.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Ink Sketch | Ink outline, coloring | ❌ | |
| Linocut (5.2) | Parallel / Contour / Cross-hatch | ❌ | |
| Mosaic (5.2) | 10 tile shapes, grout, bevel, lighting | ❌ | |
| Oil Painting | | ❌ | |
| Pencil Sketch | | ❌ | |
| Pointillism (5.2) | | ❌ | |
| Stained Glass (5.2) | | ❌ | |

### Blurs

Doc: [EffectsBlursMenu](https://www.getpaint.net/doc/latest/EffectsBlursMenu.html) (ten effects; Bokeh replaced Unfocus in 5.0).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Bokeh Blur (5.0) | Radius, gamma, quality | 🟡 | Effects → Blurs; radius and gamma (#1232). No quality setting |
| Fragment Blur | | ✅ | Effects → Blurs; fragment count, distance, rotation (#1225) |
| Gaussian Blur | Radius in 0.1 px steps; gamma boost; quality 1–4 | 🟡 | Effects → Blurs with radius and gamma (#1059, #1077). No quality setting |
| Median Blur (5.1) | Formerly Noise → Median | ✅ | Effects → Blurs; radius and percentile (#1103) |
| Motion Blur | Gaussian kernel (5.1) | ✅ | Effects → Blurs; angle, distance, centered (#1100) |
| Radial Blur | | ✅ | Effects → Blurs; angle, center, quality (#1213) |
| Sketch Blur (5.1) | | ✅ | Effects → Blurs; radius, percentile, smoothness (#1228) |
| Square Blur (5.1) | | ✅ | Effects → Blurs; radius, gamma (#1224) |
| Surface Blur | | ✅ | Effects → Blurs; radius, threshold (#1226) |
| Zoom Blur | | ✅ | Effects → Blurs; amount, center (#1210) |

### Color

Doc: [EffectsColorMenu](https://www.getpaint.net/doc/latest/EffectsColorMenu.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Ordered Dither (5.2) | Bayer, spiral, dual spiral, blue/white noise | ❌ | |
| Quantize / Dither | Median Cut or Octree; ≤256 colors; nine dither levels | ❌ | |

### Distort

Doc: [EffectsDistortMenu](https://www.getpaint.net/doc/latest/EffectsDistortMenu.html). The page intro still says "nine"; 11 are documented.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Bulge | Edge behavior: Clamp/Wrap/Mirror/Transparent | ❌ | |
| Crystalize | | ❌ | |
| Dents | | ❌ | |
| Frosted Glass | Diffusion, Randomize | ❌ | |
| Morphology | | ❌ | |
| Pixelate | Scale-down/up modes | 🟡 | Effects → Distort; cell size only (#1090). No scale-down/up modes |
| Polar Inversion | | ❌ | |
| Spherize (5.2) | | ❌ | |
| Tile Reflection | Edge behavior | ❌ | |
| Twist | | ❌ | |
| Waves (5.2) | Waves, ripples, spirals, flowers | ❌ | |

### Noise

Doc: [EffectsNoiseMenu](https://www.getpaint.net/doc/latest/EffectsNoiseMenu.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Add Noise | Randomize button | ✅ | Effects → Noise; intensity, color saturation, coverage, seed (#1098) |
| Reduce Noise | | ✅ | Effects → Noise; radius and strength (#1111) |

### Object

Doc: [EffectsObjectMenu](https://www.getpaint.net/doc/latest/EffectsObjectMenu.html). Works on pixels surrounded by transparency.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Drop Shadow (5.0) | Radius, distance, angle, opacity, color, shadow-only | ❌ | |

### Photo

Doc: [EffectsPhotoMenu](https://www.getpaint.net/doc/latest/EffectsPhotoMenu.html). The intro says "five"; six are documented.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Glow | | ❌ | |
| Red Eye Removal | | ❌ | |
| Sharpen | Threshold (5.0) | 🟡 | Effects → Photo; amount only (#1117). No threshold |
| Soften Portrait | | ❌ | |
| Straighten (5.0) | ±45°, auto-scale, sampling | ❌ | |
| Vignette | | ❌ | |

### Render

Doc: [EffectsRenderMenu](https://www.getpaint.net/doc/latest/EffectsRenderMenu.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Clouds | Blend modes; Colors tab (5.1) | ❌ | |
| Julia Fractal | Blend mode (5.0) | ❌ | |
| Mandelbrot Fractal | Blend mode (5.0) | ❌ | |
| Turbulence | Blend mode | ❌ | |

### Stylize

Doc: [EffectsStylizeMenu](https://www.getpaint.net/doc/latest/EffectsStylizeMenu.html). The page has a second "Emboss" heading whose text describes an outline effect, which looks like a doc error.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Edge Detect | Sobel/Prewitt, strength, blurring (5.0) | ❌ | |
| Emboss | Angle | ✅ | Effects → Stylize; angle (#1081) |
| Halftone (5.2) | CMYK or B/W dots | ❌ | |
| Outline | Radius | ✅ | Effects → Stylize; thickness and intensity (#1106) |
| Relief | | ✅ | Effects → Stylize; angle (#1085) |

## Colors & palettes

Docs: [ColorsWindow](https://www.getpaint.net/doc/latest/ColorsWindow.html),
[WorkingWithPalettes](https://www.getpaint.net/doc/latest/WorkingWithPalettes.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Colors window | F8; minimized/expanded (More/Less) | ✅ | Compact/More (#267); floats and snaps (ADR 0012); panel-rail toggle (F8: ADR 0011) |
| Primary / Secondary | Active slot; left/right click roles | ✅ | |
| Swap colors | X | ✅ | Canvas focus only |
| Switch active slot | C | 🟡 | Selectable in the panel; no C key |
| Reset to black/white | Not documented as a key | ✅ | Hoshi uses D (a Hoshi convention) |
| Color wheel | Left = active slot, right = inactive; Ctrl/Alt/Shift modifiers | ✅ | Hue/saturation wheel (#265); right-click edits the inactive slot, Ctrl/Alt/Shift modifiers (#1325) |
| RGB / HSV / Opacity sliders | | ✅ | |
| Hex entry | Editable; pasted values accepted | ✅ | Hex RGB or RGBA |
| 96-color palette | Default palette | ✅ | 96 entries; Hoshi's own default colors |
| Palette files | Open palettes folder, reset to default, .txt palette files | ✅ | Paint.NET text format import/export, Save As, dirty state |
| Add color to palette | Add icon, then click a slot | ✅ | "Add active color" works the same way |
| Color Picker tool (canvas) | See Tools | 🟡 | Options shipped (#166, tool options bar) |

## History

Docs: [HistoryWindow](https://www.getpaint.net/doc/latest/HistoryWindow.html),
[index (Unlimited History)](https://www.getpaint.net/doc/latest/index.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| History window | F6; click a row to jump; undone rows grey | ✅ | Virtualized list; floats and snaps (ADR 0012) |
| Undo / Redo icons | In the window | ✅ | |
| Length limited by disk and memory | Per the features page | ✅ | [DISK_HISTORY.md](DISK_HISTORY.md) |
| A new edit after undo discards redo | | ✅ | |
| Undo to save point clears the asterisk | | ✅ | |
| One entry per committed edit | | ✅ | Shapes, brush/eraser strokes (#43) and image ops |
| Shortcuts Ctrl+Z / Ctrl+Y | | ✅ | Work with Caps Lock (#41) |
| History robustness | | ✅ | No `.expect` in `checkpoint` (#37) |

## File formats

Docs: [FileMenu](https://www.getpaint.net/doc/latest/FileMenu.html),
[index (formats)](https://www.getpaint.net/doc/latest/index.html).
Hoshi details: [DOCUMENT_MANAGEMENT.md](DOCUMENT_MANAGEMENT.md), [FILE_FORMAT.md](FILE_FORMAT.md).
The docs list the supported formats without saying which ones are open-only or save-only.
Per-format save support is therefore (unverified), except where Save Options names a format.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| New | Default 800×600 scaled by DPI, or the clipboard size; aspect lock; resolution; print size | 🟡 | Units, resolution, aspect lock and background done; no clipboard default |
| Open / Open Recent | Ctrl+O; open from a URL | 🟡 | Multi-select open; 10 recent files; no URL |
| Save / Save As / Save All | Ctrl+S / Ctrl+Shift+S / Ctrl+Alt+S; Save Options dialog with Auto-detect bit depth | 🟡 | Atomic writes; JPEG quality; no bit-depth options |
| Close / Exit prompts | Ctrl+W; unsaved-changes prompt | ✅ | Save / Don't Save / Cancel |
| Print | Ctrl+P | ❌ | |
| Acquire | From a scanner | ❌ | |
| Native layered format | `.pdn`, lossless; new format planned for 6.0 | 🟡 | Own `.hoshi` (V2 sparse tiles). `.pdn` not supported. Spec hardening: #9 |
| PNG | Listed; Save Options | 🟡 | Open/save with density. Decode limits and acceptance: #10 |
| JPEG (.jpg .jpeg .jpe .jfif .exif) | Listed; Save Options | ✅ | Quality 1–100; flattens on white |
| BMP (.bmp .dib .rle) | Listed; Save Options | 🟡 | Open only |
| GIF | Listed; Save Options | 🟡 | Open only (first frame) |
| TGA | Listed; Save Options | 🟡 | Open only |
| TIFF | Listed | 🟡 | Open only (first page) |
| WebP | Listed; max 16383 px | 🟡 | Open only |
| DDS | Listed; DDS FileType Plus bundled (5.2) | ❌ | |
| HEIC/HEIF | Requires the Microsoft HEVC extension | ❌ | After v0.0.0, under evaluation: opening only, and HEVC patent licensing must be settled before any implementation is chosen |
| AVIF | Listed; max 65536 px | ❌ | |
| JPEG XL | Listed | ❌ | |
| JPEG XR (.jxr .wdp .wmp) | Listed | ❌ | |
| Metadata preservation | EXIF/XMP/IPTC; PNG tEXt/iTXt (5.2) | ❌ | Not preserved on save |
| Embedded color profiles (5.1) | Applied in real time | 🟡 | PNG and JPEG tagged with an sRGB profile open unchanged (#1180); other profiles are still rejected on open |
| CICP / HDR tone mapping (5.2) | AVIF, JPEG XL, PNG (CICP); also HEIC, JPEG XR (HDR) | ❌ | Channels above 8 bits are rejected |
| CMYK import | CMYK32/40/64/80 (5.1–5.2) | ❌ | |
| Command-line open | `paintdotnet:` protocol | ✅ | Paths open as tabs |
| Drag-and-drop open, file associations | Not covered by the fetched pages | ❌ | DOCUMENT_MANAGEMENT.md future work |

## Settings, shortcuts, plugins

Docs: [SettingsDialog](https://www.getpaint.net/doc/latest/SettingsDialog.html),
[KeyboardMouseCommands](https://www.getpaint.net/doc/latest/KeyboardMouseCommands.html),
[Translations](https://www.getpaint.net/doc/latest/Translations.html),
[InstallPlugins](https://www.getpaint.net/doc/latest/InstallPlugins.html).

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| Settings dialog | Tabs: User Interface, Canvas, Tools, Pen & Tablet, Graphics, Color Management, Updates, Plugin Errors, Diagnostics | ❌ | Only config files (recent files, palettes) |
| User Interface options | Tab exists; individual options not listed in the doc text (unverified) | ❌ | |
| Languages | 37 languages listed; Uzbek added in 5.2 | 🟡 | en-US and es-ES; UI text from both catalogs (#119, #125); localizer fallback (#39). Remaining migration: #32 |
| Regional number/unit formatting | | 📋 | #32 |
| Tool defaults | Settings → Tools: Load from Toolbar, Reset | ❌ | Shape and brush settings are shared across tabs (#391, #405) but last for the session only |
| Updates | Settings → Updates → Check Now | ❌ | Packaging: #13 |
| File shortcuts | Ctrl+N/O/S/Shift+S/Alt+S/W/P | 🟡 | All except Print; adds Ctrl+Shift+W (Close All) |
| Image shortcuts | Ctrl+R, Ctrl+Shift+R, Ctrl+Shift+F, Ctrl+H/G, Ctrl+Shift+X | 🟡 | Resize, Canvas Size and Flatten, from every window (#347). Missing: Ctrl+H/G, Ctrl+Shift+X |
| Layer/Adjustment/Effect shortcuts | See those sections | 🟡 | Layer keys (#400); adjustments and effects don't exist yet |
| Window toggles | F5–F8; Ctrl+Shift+F5–F8 reset | ✅ | F5–F8 (#375) and the panel rail; Ctrl+Shift+F5–F8 reset (#419) |
| Brush width `[` `]` | Ctrl = ±5 | ✅ | Shared brush and shape outline width |
| Help | F1 opens the online docs | ❌ | About dialog only |
| Global shortcut routing | Shortcuts work app-wide | ✅ | From every Hoshi window, outside text fields and dialogs (ADR 0011; #347, #355); hints in tooltips and menus (#367) |
| Effect plugins | .dll in Documents\Paint.NET App Files\Effects; GPU system (5.0); classic system deprecated (5.2) | ❌ | Not binary compatible. Wasm effect API: roadmap 0.7.0 |
| FileType plugins | New versioned system (5.2); legacy system being deprecated | ❌ | No format plugin plan yet |
| Shape plugins | App Files\Shapes folder | ❌ | |
| Plugin SDK | Paint.NET.Plugin.SDK on NuGet (5.2) | ❌ | |

## Platform

Sources: [GitHub releases](https://github.com/paintdotnet/release/releases),
[SystemRequirements](https://www.getpaint.net/doc/latest/SystemRequirements.html),
[SettingsDialog](https://www.getpaint.net/doc/latest/SettingsDialog.html), and the release posts.

| Feature | Paint.NET notes | Hoshi status | Issue/notes |
| --- | --- | --- | --- |
| OS support | Windows 10 21H2+/11/Server 2022; x64 (AVX2; SSE4.2 required) or ARM64; experimental Wine package (5.2) | ✅ | Windows, macOS and Linux on CI. Packaging: #13 |
| Pen pressure (5.0) | Windows Ink; Settings → Pen & Tablet | ❌ | Roadmap 0.2.0 |
| Pointer capture / focus loss | | ✅ | Commits the active stroke; a failed commit discards it (#44, #77) |
| High DPI | New-image size scales with system DPI | ✅ | Logical/physical mapping; viewport texture bounded at HiDPI |
| Color management (5.1) | Windows Advanced Color on HDR/WCG; sRGB mode on SDR | ❌ | sRGB only; only sRGB-tagged images open (#1180) |
| HDR editing | Tone-mapped on load (5.2); native editing planned | ❌ | |
| GPU acceleration | Direct3D 11; Settings → Graphics | 🟡 | Slint software renderer; pixel work on the CPU. Render path: #137 |
| Max canvas | 262,144 px per axis ([LARGE_IMAGES.md](LARGE_IMAGES.md) source) | ✅ | Sparse tiles |
| Performance budgets | | 📋 | #12 |
| Dirty tracking / prompts | Asterisk and unsaved prompt | 🟡 | Done; keyboard routing: #11 |
| iPad / iOS | Not offered | ❌ | Roadmap 1.x, after desktop parity; tracker #572, toolkit gate #4 |
| Accessibility | High-contrast canvas border (5.1) | 🟡 | Accessible names and labels; ADR 0017: semantics, size tokens, hit tolerance and reduced motion in v0.0.0; keyboard canvas, High Contrast theme and canvas text in 0.1.0 |

---

## Hoshi-only extras

| Feature | Notes |
| --- | --- |
| Screen Picker | Samples any pixel on the OS screen with the native picker (macOS `NSColorSampler`; Linux XDG portal PickColor on GNOME/KDE; Windows native). The result is opaque sRGB. This is separate from the canvas Color Picker. On the tool rail (#47); specification/tests (#48) |
| Cross-platform | One core/controller on Windows, macOS and Linux. Paint.NET is Windows-only, apart from its experimental Wine package. iPad is planned after desktop parity |
| 262,144 px sparse canvases | 128×128 copy-on-write tiles, so a blank maximum-size image stores no pixel array. Global memory budget |
| Disk-backed unlimited undo | Compressed, checksummed, shared tiles; distant History rows load directly |
| Localization | Runtime locale files (en-US, es-ES); #32 |
| Shape pivot and numeric bounds | Movable rotation pivot; X/Y/W/H fields with ratio lock. Paint.NET's documented shape editing has nub/drag/rotate but no numeric fields |
| Floating panels with snapping | Tools, Colors, Layers and History float, snap to the workspace edges and each other, follow the window, and fade over the image (ADR 0008, ADR 0012). Owned frameless windows on Windows/macOS, in-window on Linux |
| Zoom down to 1/4096 | Fits maximum-size images in small viewports |
| ICO open | Not in Paint.NET's built-in format list |

## Summary

Counts are per table row in each area. Hoshi-only extras are not counted.

| Area | ✅ | 🟡 | 📋 | ❌ | Rows |
| --- | --- | --- | --- | --- | --- |
| Tools | 12 | 14 | 0 | 3 | 29 |
| Selection | 7 | 0 | 3 | 0 | 10 |
| Edit & clipboard | 7 | 0 | 0 | 1 | 8 |
| View | 2 | 8 | 1 | 3 | 14 |
| Image menu | 4 | 4 | 0 | 1 | 9 |
| Layers (incl. blend modes) | 11 | 1 | 2 | 3 | 17 |
| Adjustments | 13 | 1 | 0 | 0 | 14 |
| Effects | 14 | 4 | 0 | 32 | 50 |
| Colors & palettes | 10 | 2 | 0 | 0 | 12 |
| History | 8 | 0 | 0 | 0 | 8 |
| File formats | 3 | 11 | 0 | 11 | 25 |
| Settings, shortcuts, plugins | 3 | 4 | 1 | 9 | 17 |
| Platform | 4 | 3 | 1 | 4 | 12 |
| **Total** | **98** | **52** | **8** | **67** | **225** |

The largest gaps (2026-12-28), in the order planned:
1. **Selections in the UI** (#52): Move Selection (#1206), Rectangle (#610, #944), Lasso (#919), Ellipse (#812) and Magic Wand (#851, #853) selection tools, Cut/Copy/Paste and the paste variants (#855, #859, #897, #907, #989), Copy/Paste Selection (#984), Erase/Fill/Crop to Selection (#751), Move Pixels, marching ants and the Edit menu's selection commands have shipped (#469, #453, #484).
2. **Missing tools**: Text, Recolor (tracker #565); Paint Bucket's antialiasing and blend mode, Clone Stamp's pressure and blend mode (both tools shipped, #851, #1001). Line/Curve, Pencil and Gradient (#1309, #1316) have shipped except their blend modes.
3. **Layer blend modes on real layers** (ADR 0004 formulas done, #351): FP32 multi-layer compositing via ADR 0013's tile cache, the blend property, `.hoshi` V3; also Rotate / Zoom.
4. **Adjustments and effects** (ADR 0002): the Adjustments and Effects menus, the live-preview dialog and Repeat have shipped (#1074, #1077), with 13 adjustments including Curves (#1217), Auto-Level (#1235) and the 5.0 adjustments Exposure, Highlights / Shadows and Temperature / Tint (#1299, #1319, #1305), and 17 effects including seven more blurs (#1210, #1213, #1224–#1226, #1228, #1232); next the remaining ~33 effects and a background job runner.
5. **View polish**: Pixel Grid done (#449, View menu only); next Rulers, Units, keyboard scrolling, zoom steps, and a Pixel Grid toolbar toggle.
6. **Pen pressure** (ADR 0005) and tool blend modes.

File I/O, the Image menu, history, the Colors window, layers, keyboard routing and the brush options are the most complete areas.
