# Paint.NET 5.2 menus

Every menu in Paint.NET 5.2's menu bar, with its shortcuts, as recorded by the
owner on Windows (2026-12-01). The **Hoshi** column says where each command is
today:

- ✅ in Hoshi's menu bar;
- 🟡 available elsewhere (command bar, a panel or a key) but not in a menu;
- 📋 core support only, no UI yet;
- ❌ missing.

Keyboard routing and hints follow [ADR 0011](adr/0011-keyboard-shortcuts.md);
feature status lives in [PARITY.md](PARITY.md). Hoshi's menu bar today has
**File**, **Edit**, **View**, **Image**, **Layers**, **Adjustments**, **Effects** and **Help**.

On Windows, press Alt and a menu's access letter (Alt+F for File in English),
then press an item's access letter. Letters vary by language. Linux and macOS
display the same menu titles without access-key markers.

## File

| Command | Shortcut | Hoshi |
| --- | --- | --- |
| New… | Ctrl+N | ✅ |
| Open… | Ctrl+O | ✅ |
| Open Recent ▸ (thumbnails, name and folder; **Clear this list**) | | ✅ (names only, with Clear) |
| Acquire ▸ | | ❌ |
| Save | Ctrl+S | ✅ |
| Save As… | Ctrl+Shift+S | ✅ |
| Save All | Ctrl+Alt+S | ✅ |
| Print… | Ctrl+P | ❌ |
| Close | Ctrl+W | ✅ |
| Exit | | ✅ |

Hoshi extra: **Close All** (Ctrl+Shift+W).

## Edit

| Command | Shortcut | Hoshi |
| --- | --- | --- |
| Undo | Ctrl+Z | ✅ |
| Redo | Ctrl+Y | ✅ |
| Cut | Ctrl+X | ✅ |
| Copy | Ctrl+C | ✅ |
| Copy Flattened | Ctrl+Shift+C | ✅ |
| Paste | Ctrl+V | ✅ |
| Paste into New Layer | Ctrl+Shift+V | ✅ |
| Paste into New Image | Ctrl+Alt+V | ✅ |
| Copy Selection | Ctrl+Alt+Shift+C | ✅ |
| Paste Selection ▸ Replace / Add (union) / Exclude / Intersect / Invert ("xor") | Ctrl+Alt+Shift+V (Replace) | ✅ |
| Erase Selection | Del | ✅ |
| Fill Selection | Backspace | ✅ |
| Invert Selection | Ctrl+I | ✅ |
| Select All | Ctrl+A | ✅ |
| Deselect | Ctrl+D (or Enter) | ✅ |

In Edit, Copy Selection and Paste Selection use **O** and **N** in English,
**L** and **G** in Spanish. In both languages the submenu uses **R** for
Replace, **A** for Add, **X** for Exclude, **I** for Intersect and **V** for Invert.

## View

| Command | Shortcut | Hoshi |
| --- | --- | --- |
| Zoom In | Ctrl++ | ✅ |
| Zoom Out | Ctrl+− | ✅ |
| Zoom to Window | Ctrl+B | ✅ |
| Zoom to Selection | Ctrl+Shift+B | ✅ |
| Actual Size | Ctrl+0 | ✅ |
| Pixel grid (toggle) | | ✅ |
| Rulers (toggle) | | ❌ |
| Pixels / Inches / Centimeters (ruler units, one checked) | | ❌ |

Paint.NET has no layout command in any menu; it resets single windows with
Ctrl+Shift+F5–F8. Hoshi has those keys too, plus a Hoshi extra: **View → Reset
Layout** puts every panel back in its default corner (ADR 0012, #419).

## Image

| Command | Shortcut | Hoshi |
| --- | --- | --- |
| Crop to Selection | Ctrl+Shift+X | ✅ |
| Resize… | Ctrl+R | ✅ |
| Canvas Size… | Ctrl+Shift+R | ✅ |
| Flip Horizontal | | ✅ |
| Flip Vertical | | ✅ |
| Rotate 90° Clockwise | Ctrl+H | ✅ |
| Rotate 90° Counter-Clockwise | Ctrl+G | ✅ |
| Rotate 180° | | ✅ |
| Color Profile… | | ❌ |
| Flatten | Ctrl+Shift+F | ✅ |

## Layers

| Command | Shortcut | Hoshi |
| --- | --- | --- |
| Add New Layer | Ctrl+Shift+N | ✅ |
| Import From File… | | ✅ (access key F in English, O in Spanish) |
| Delete Layer | Ctrl+Shift+Del | ✅ |
| Duplicate Layer | Ctrl+Shift+D | ✅ |
| Merge Layer Down | Ctrl+M | ✅ |
| Toggle Layer Visibility | Ctrl+, | ✅ |
| Flip Horizontal (layer) | | ✅ |
| Flip Vertical (layer) | | ✅ |
| Rotate 180° (layer) | | ✅ |
| Rotate / Zoom… | Ctrl+Shift+Z | ❌ |
| Go to Top Layer | Ctrl+Alt+PgUp | ✅ |
| Go to Layer Above | Alt+PgUp | ✅ |
| Go to Layer Below | Alt+PgDn | ✅ |
| Go to Bottom Layer | Ctrl+Alt+PgDn | ✅ |
| Move Layer to Top | Ctrl+Alt+Shift+PgUp | ✅ |
| Move Layer Up | Alt+Shift+PgUp | ✅ |
| Move Layer Down | Alt+Shift+PgDn | ✅ |
| Move Layer to Bottom | Ctrl+Alt+Shift+PgDn | ✅ |
| Layer Properties… | F4 | ✅ |

## Adjustments

| Command | Shortcut | Hoshi |
| --- | --- | --- |
| Auto-Level | Ctrl+Shift+L | ✅ |
| Black and White | Ctrl+Shift+G | ✅ |
| Brightness / Contrast… | Ctrl+Shift+T | ✅ |
| Curves… | Ctrl+Shift+M | ✅ |
| Exposure… | | ✅ |
| Highlights / Shadows… | | ❌ |
| Hue / Saturation… | Ctrl+Shift+U | ✅ |
| Invert Alpha | Ctrl+Alt+I | ✅ |
| Invert Colors | Ctrl+Shift+I | ✅ |
| Levels… | Ctrl+L | ✅ Histogram and Auto button planned for later. |
| Posterize… | Ctrl+Shift+P | ✅ |
| Sepia… | Ctrl+Shift+E | ✅ |
| Temperature / Tint… | | ✅ |

## Effects

| Command | Shortcut | Hoshi |
| --- | --- | --- |
| Repeat last effect | Ctrl+F | ✅ |

Only the effects marked ✅ are available in Hoshi's submenus.

| Submenu | Effects |
| --- | --- |
| Artistic | Ink Sketch…, Linocut…, Mosaic…, Oil Painting…, Pencil Sketch…, Pointillism…, Stained Glass… |
| Blurs | Bokeh Blur… ✅, Fragment… ✅, Gaussian Blur… ✅, Median Blur… ✅, Motion Blur… ✅, Radial Blur… ✅, Sketch Blur… ✅, Square Blur… ✅, Surface Blur… ✅, Zoom Blur… ✅ |
| Color | Ordered Dither…, Quantize / Dither… |
| Distort | Bulge…, Crystalize…, Dents…, Frosted Glass…, Morphology…, Pixelate… ✅, Polar Inversion…, Spherize…, Tile Reflection…, Twist…, Waves… |
| Noise | Add Noise… ✅, Reduce Noise… ✅ |
| Object | Drop Shadow… |
| Photo | Glow…, Red Eye Removal…, Sharpen… ✅, Soften Portrait…, Straighten…, Vignette… |
| Render | Clouds…, Julia Fractal…, Mandelbrot Fractal…, Turbulence… |
| Stylize | Edge Detect…, Emboss… ✅, Halftone…, Outline… ✅, Relief… ✅ |
