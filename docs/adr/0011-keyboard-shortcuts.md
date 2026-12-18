# 0011. Keyboard shortcuts: one table, one dispatcher, app-wide routing

- Status: Accepted (owner, 2026-12-01); amended 2026-12-08 (§6, layout-independent keys;
  slice 7 spike result); slice 7 shipped (#467, 2026-12-16; owner checked Windows);
  slice 4 extended with Merge Layer Down (Ctrl+M) and Top/Bottom layer keys (#477);
  slice 6 shipped: Edit menu Select All, Deselect, Invert Selection with
  Ctrl+A/D/I (#484, 2026-12-17); slice 8 shipped: layout-independent keys
  (#445, PR #505, 2026-12-18; macOS native-menu check by the owner pending)
- Date: 2026-12-01
- Deciders: owner (approve), Claude (architect)
- Related: #11 (UX-1 keyboard routing), ADR 0003 (tool IDs), ADR 0008 (floating
  panels), ADR 0009 (panel rail), `docs/PARITY.md` (Settings, shortcuts)

## Context

- **Paint.NET is keyboard-driven.** Its [keyboard and mouse commands][kmc] page
  (checked 2026-12-01; revision 14 Oct 2026) lists shortcuts for File, Edit,
  View, Image, Layers, tool letters, window toggles (F5–F8), brush width and
  colors. Tools that share a letter cycle: "pressing the shortcut repeatedly
  will cycle through each of the tools in turn", with presses "less than a
  second apart" (S: Rectangle → Lasso → Ellipse → Magic Wand; O: Line/Curve →
  Shapes; M: Move Pixels → Move Selection; Shift+letter goes the other way).
- **Hoshi today** handles keys in Slint, in two places:
  - the canvas `FocusScope` in `ui/main-window.slint` (`[` `]`, arrows, Space,
    X/D, Enter/Esc, Ctrl+R/Shift+R/Shift+F/Z/Y);
  - a `FileShortcuts` scope copied into every window (`ui/file-shortcuts.slint`:
    Ctrl+N/O/S/W, Ctrl+Tab).
- **So shortcuts need canvas focus,** floating panels get file keys only (#11,
  PARITY "Global shortcut routing"), and each new feature has deferred its keys
  ("shortcuts follow-up" in #189, #190, #317, #327).
- `ToolId` already gives every tool a stable key (ADR 0003).

## Decision

1. **One table, in Rust.** `apps/desktop/src/shortcuts.rs` holds the whole
   mapping as data, testable without a UI:
   ```rust
   pub(crate) struct Chord { key: Key /* normalized */, ctrl: bool, shift: bool, alt: bool }
   pub(crate) enum Command { File(FileAction), Undo, Redo, Tool(ToolId), CycleTools { letter: char, reverse: bool },
       TogglePanel(PanelId), ResetPanel(PanelId), Layer(LayerCommand), Selection(SelectionCommand),
       Zoom(ZoomCommand), Image(ImageCommand), BrushWidth(i8), SwapColors, ResetColors, SwitchActiveColor, Commit, … }
   pub(crate) fn command(chord: Chord) -> Option<Command>;
   ```
   - **Ctrl means Cmd on macOS** (`meta`), normalized once in `Chord`.
   - Letters are case-folded, so Caps Lock doesn't matter (#41).
   - Only features that exist are bound; a key for a missing feature stays
     unbound, with no placeholder (ADR 0009 §2).
2. **One dispatcher.** Every window (the main window, the owned panel windows
   and the in-window hosts) wraps its content in one root `FocusScope`. That
   scope forwards **unhandled** key events to a single Rust callback,
   `shortcut(text, ctrl, shift, alt, meta) -> bool` (accept or reject), which
   looks up `command()` and runs it against the active document.
   - **Focused text fields win:** Slint delivers keys to the focused element
     first, so a `LineEdit`/`SpinBox` keeps letters, Space, arrows and
     Enter/Esc. Only keys it rejects reach the dispatcher.
   - **Canvas-only keys** stay in the canvas scope, because they need the
     pointer and canvas focus: arrows (move the active shape), Space (temporary
     pan), `[` `]` while dragging.
   - **The modal rule:** while a modal dialog is open, only the modal's own keys
     work, as today.
   - `FileShortcuts` is retired. Its keys move into the table.
3. **Tool letters cycle** like Paint.NET's: a repeated letter within **1 s**
   moves to the next tool sharing it, and Shift+letter steps backwards. The
   cycle state is a small value in the dispatcher, with the time injected so
   tests don't depend on a clock.
4. **The mapping is Paint.NET's** ([kmc]), plus the existing Hoshi extras:
   - **D** resets the colors (Paint.NET has no key for it; Ctrl+D stays
     Deselect);
   - **Ctrl+Shift+W** is Close All;
   - **Ctrl+Shift+Z** stays reserved for Layers → Rotate / Zoom, never Redo
     (CLAUDE.md).
5. **Discoverability:** tooltips and menu items show the chord from the same
   table (`shortcuts::label(Command)`), with key names from the catalogs, so a
   change in the table updates every hint.

6. **Shortcuts follow the key, not the keyboard layout's script** (amendment,
   owner, 2026-12-08). Slint 1.18 reports a key press as the typed text from
   winit's layout-dependent `logical_key`, with no physical key. On a Russian,
   Greek, Hebrew, Arabic, Thai or Korean (Hangul) layout the B key arrives as
   `и`, `β`, `נ`, …, so no letter shortcut would match. Paint.NET on Windows
   matches virtual-key codes, which stay Latin on those layouts. Hoshi
   resolves the key once, before the table lookup.
   - **Latin text is used as typed** (except on digit-row keys, see below).
     ASCII and the Latin Unicode blocks (Latin-1 Supplement, Latin
     Extended-A/B, Latin Extended Additional) keep their own letter. AZERTY,
     QWERTZ and Dvorak users get the letter printed on their key, and AltGr
     letters like `ś` or `é` never turn into Ctrl+Alt shortcuts.
   - **Apply these rules in order.**
     1. If the physical key is `Digit0` through `Digit9` and the typed text
        is not an ASCII letter or digit, use the corresponding digit, even
        for Latin-1 text such as AZERTY `à` or `é`. Ctrl+0 still means Actual
        Size when the key types `à`.
     2. Otherwise, use Latin text as typed.
     3. Otherwise, fall back to the physical key's US-QWERTY letter. The
        key labelled B/и is B, so Ctrl+S is "Ctrl plus the key labelled
        S/ы", as in Photoshop, browsers and Office.
   - The physical key comes from winit's `physical_key` (`KeyCode::KeyA…KeyZ`,
     `Digit0…Digit9`), seen by each window's single winit event filter in
     `panel_windows.rs` (CLAUDE.md known debt 3) just before Slint delivers
     the same event to the `FocusScope`s. Text fields and IME composition are
     unaffected: they consume their keys before the dispatcher.
   - Labels and hints keep showing the Latin letter. Shortcut letters are
     never translated per UI language: tutorials and Paint.NET habits work in
     every locale.

## Alternatives considered

- **Keep per-window Slint handlers:** the cause of the current gaps. Every
  window repeats the logic, and nothing is testable as data.
- **Put the mapping in the controller:** key chords are presentation policy, and
  the controller stays UI-free (ADR 0003). The desktop owns the table; the
  controller owns the commands.
- **User-configurable shortcuts now:** Paint.NET doesn't offer them. The table
  design allows them later.

## Consequences

- Shortcuts work from any Hoshi window, not just the focused canvas, as in
  Paint.NET.
- Each feature issue adds its key as one row in the table, plus a test.
- The canvas `FocusScope` shrinks to canvas-only keys.

## Implementation slices

1. **Dispatcher + table, behavior-preserving:** `src/shortcuts.rs` (+ unit
   tests), and the root scopes and the `shortcut` callback in `ui/main-window.slint`
   and the panel windows. It moves today's keys into the table, unchanged, and
   retires `FileShortcuts`. **It also adds every shortcut hint** to existing
   tooltips and menu items from the table (owner, 2026-12-01), so later slices
   only add table rows.
2. **Window toggles:** F5–F8 toggle Tools, History, Layers and Colors;
   Ctrl+Shift+F5–F8 reset a panel to its default placement.
3. **Tool letters** with cycling: B, E, K, O (Shapes now), with S and M once the
   selection tools exist.
4. **Layer keys:** Ctrl+Shift+N/D/Delete, Ctrl+, (visibility), Alt(+Shift)+PgUp/PgDn,
   F4 (Layer Properties).
5. **View and Image keys:** Ctrl++/−/0/B; Ctrl+H/G (rotate); C (switch the
   active color).
6. **Selection keys** with #327: Ctrl+A, Ctrl+D (and Enter), Ctrl+I. Enter
   follows Paint.NET: it commits a live edit, then deselects (a separate
   history step); Esc only commits.
7. **Menu access keys** (Alt+F, Alt+E, Alt+V, Alt+I, Alt+L, Alt+H, …; owner
   wants them, 2026-12-01). Spike result (2026-12-08, Slint 1.18.1 source):
   - **Windows:** `MenuBar` is native (Slint passes titles unchanged to
     `muda`, which builds Win32 menus). A `&` before a letter in a title is
     the platform's own access key: the letter is underlined, Alt+letter
     opens the menu, and letters work inside open menus. No dispatcher code.
   - **macOS:** native too; `muda` strips `&` (macOS has no access keys).
     Nothing to do.
   - **Linux:** Slint draws its own menu bar (`MenuBarImpl`). It has no
     access keys, shows `&` literally, and has no public API to open a menu
     from code. Hoshi strips the markers there; Linux access keys wait for
     Slint support (upstream request) and aren't faked.

   So the work is copy:
   - menu titles in both catalogs carry `&` markers, unique within each
     menu per locale (a test checks this);
   - the adapter keeps the markers on Windows and strips them elsewhere
     (`&&` → `&`);
   - menus stop sharing catalog keys with buttons;
   - user text in menus (recent file paths) escapes `&` as `&&` on Windows.
8. **Layout-independent keys** (§6): resolve the typed text with the physical
   key before the table lookup, for every window and OS, with tests for
   Russian, Greek, AZERTY, AZERTY digit-row input (Ctrl+0 typing `à`), and
   AltGr input.

## Parity notes

This unblocks every "missing key" row in PARITY.md for features that exist.
Deliberate differences: D resets the colors, and Ctrl+Shift+W is Close All
(both Hoshi extras).

## Open questions

Answered by the owner on 2026-12-01: menu access keys are wanted (slice 7, starting with a spike); every shortcut hint goes into slice 1.

[kmc]: https://paint.net/doc/latest/KeyboardMouseCommands.html
