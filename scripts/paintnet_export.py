"""Drive English Paint.NET 5.2 on Windows and verify its blend and effect exports."""

import argparse
from contextlib import contextmanager, redirect_stdout
from io import BytesIO, TextIOWrapper
from pathlib import Path
import re
import struct
import subprocess
import sys
import time
import traceback
from typing import NamedTuple


class Layer(NamedTuple):
    source: str
    mode: str = "Normal"
    opacity: int = 255


class Job(NamedTuple):
    filename: str
    layers: tuple[Layer, ...]  # bottom to top


def jobs():
    modes = (
        "Normal", "Multiply", "Additive", "Color Burn", "Color Dodge", "Reflect",
        "Glow", "Overlay", "Difference", "Negation", "Lighten", "Darken",
        "Screen", "Xor",
    )
    pairs = (("Normal", "Normal"), ("Multiply", "Screen"), ("Overlay", "Difference"))
    bottom = Layer("bottom.png")
    exports = []
    half_modes = ("Normal", "Multiply", "Screen", "Overlay")
    for opacity, suffix, group in ((255, "", modes), (128, "-o128", half_modes)):
        for mode in group:
            slug = mode.lower().replace(" ", "-")
            exports.append(Job(f"pdn-{slug}{suffix}.png",
                               (bottom, Layer("top.png", mode, opacity))))
    for opacity, suffix in ((255, ""), (128, "-o128")):
        for middle, top in pairs:
            exports.append(Job(
                f"pdn3-{middle.lower()}-{top.lower()}{suffix}.png",
                (bottom, Layer("middle.png", middle, opacity), Layer("top.png", top, opacity)),
            ))
    return exports


class EffectJob(NamedTuple):
    filename: str
    source: str
    menu: tuple[str, ...]
    item: str
    settings: dict[str, float | str]


def effect_jobs():
    photo = ("Effects", "Photo")
    adjust = ("Adjustments",)
    tone = "Highlights / Shadows"
    exports = [
        EffectJob("fx-sharpen-default.png", "edge.png", photo, "Sharpen", {}),
        EffectJob("fx-sharpen-max.png", "edge.png", photo, "Sharpen", {"Amount": "max"}),
        EffectJob("fx-highlights-shadows-default.png", "ramp.png", adjust, tone, {}),
        EffectJob("fx-highlights-max.png", "ramp.png", adjust, tone, {"Highlights": "max"}),
        EffectJob("fx-shadows-max.png", "ramp.png", adjust, tone, {"Shadows": "max"}),
    ]
    for label in ("Exposure", "Temperature", "Tint"):
        item = "Exposure" if label == "Exposure" else "Temperature / Tint"
        for limit in ("min", "max"):
            name = f"fx-{label.lower()}-{limit}.png"
            exports.append(EffectJob(name, "ramp.png", adjust, item, {label: limit}))
    return exports


def compare_rgba(expected, actual):
    """Return the number of different pixels and the largest absolute channel delta."""
    if len(expected) != len(actual) or len(expected) % 4:
        raise ValueError("expected equal numbers of complete RGBA pixels")
    count = largest = 0
    for left, right in zip(struct.iter_unpack("4B", expected), struct.iter_unpack("4B", actual)):
        if left != right:
            count += 1
            largest = max(largest, max(abs(a - b) for a, b in zip(left, right)))
    return count, largest


def report(rows):
    lines = [
        "| File | Mismatching pixels | Largest channel difference |",
        "| --- | ---: | ---: |",
    ]
    lines.extend(f"| `{name}` | {count} | {delta} |" for name, count, delta in rows)
    return "\n".join(lines) + "\n"


def png_pair(reference, exported):
    from PIL import Image

    with Image.open(reference) as original, Image.open(exported) as saved:
        expected = original.convert("RGBA")
        actual = saved.convert("RGBA")
    if expected.size != actual.size:
        raise ValueError(f"{exported}: expected {expected.size}, got {actual.size}")
    return expected, actual


def check_png(reference, exported):
    from PIL import ImageChops

    expected, actual = png_pair(reference, exported)
    result = compare_rgba(expected.tobytes(), actual.tobytes())
    if result[0]:
        # Show alpha-only changes and differences in RGB under transparent pixels.
        red, green, blue, alpha = ImageChops.difference(expected, actual).split()
        diff = ImageChops.lighter(ImageChops.lighter(red, green), ImageChops.lighter(blue, alpha))
        diff.point(lambda value: value * 255 / result[1]).save(exported.with_suffix(".diff.png"))
    return result


def identity_counts(expected, actual):
    """Count visible differences (including changed alpha) and hidden RGB changes."""
    visible = hidden = 0
    for left, right in zip(expected, actual, strict=True):
        if left != right:
            if left[3] or right[3]:
                visible += 1
            else:
                hidden += 1
    return visible, hidden


def run_effects(driver, fixtures, out):
    exports = effect_jobs()
    for source in dict.fromkeys(job.source for job in exports):
        original = fixtures / source
        path = out / "selfcheck" / source
        driver.open_source(original)
        driver.save(path, flatten=False)
        expected, actual = png_pair(original, path)
        visible, hidden = identity_counts(expected.getdata(), actual.getdata())
        driver.step(f"identity {source}: {visible} visible mismatches, "
                    f"{hidden} alpha-0 pixels with changed RGB")
        if visible:
            return 1

    folder = out / "fx"
    folder.mkdir(exist_ok=True)
    with (folder / "effects.md").open("w", encoding="utf-8") as table:
        print("# Paint.NET effect controls", file=table)
        previous_item = None
        for job in exports:
            driver.open_source(fixtures / job.source)
            if job.item != previous_item:
                print(f"\n## {job.item}\n", file=table)
                print("| File | Label | Value | Minimum | Maximum |", file=table)
                print("| --- | --- | ---: | ---: | ---: |", file=table)
                previous_item = job.item
            driver.apply_effect(job, table)
            driver.save(folder / job.filename, flatten=False)
            driver.undo_effect()
    return 0


def run(driver, fixtures, out, effect_fixtures=None):
    checks = out / "selfcheck"
    checks.mkdir(exist_ok=True)
    exports = jobs()
    rows = []
    for job in exports:
        if len(job.layers) == 2:
            path = checks / job.filename
            driver.export(job, path)
            driver.step(f"compare {job.filename}")
            rows.append((job.filename, *check_png(fixtures / "paintnet" / job.filename, path)))
            (out / "selfcheck.md").write_text(report(rows), encoding="utf-8")
    if any(count for _, count, _ in rows):
        driver.step("self-check failed")
        return 1
    driver.step("self-check passed")
    if effect_fixtures is not None:
        return run_effects(driver, effect_fixtures, out)
    for job in exports:
        if len(job.layers) == 3:
            driver.export(job, out / job.filename)
    return 0


TIMEOUT = 20
SAVE_OPTIONS_TITLE = r"(Save Options|Save Configuration).*"


def access_letter(key):
    """Accept UI Automation mnemonics, never arbitrary send_keys syntax."""
    match = re.fullmatch(r"(?:alt\s*\+\s*)?([a-z])", (key or "").strip(), re.I | re.ASCII)
    if not match:
        raise ValueError(f"no usable menu access key in {key!r}")
    return match.group(1).lower()


def layer_name_matches(name, source):
    stem = Path(source).stem
    return name in (source, stem) or name.startswith(f"{stem}:")


def layer_row_center(rect, index_from_top, count, row_height=None):
    """Return strip-relative click coordinates, with row zero at the top."""
    if not 0 <= index_from_top < count:
        raise ValueError(f"invalid layer index {index_from_top} for {count} layers")
    height = row_height or rect.height() / count
    return rect.width() // 2, int((index_from_top + 0.5) * height)


def choose_blend_mode(dialog, mode, write=print):
    """Walk the collapsed WinForms combo without opening or dismissing its list."""
    import win32con
    import win32gui

    combo = dialog.child_window(control_type="ComboBox")
    # Query the native count directly so UIA needn't expose the drop-down items.
    count = win32gui.SendMessage(combo.handle, win32con.CB_GETCOUNT, 0, 0)
    if count < 0:
        raise RuntimeError(f"cannot count blend modes for {mode!r}")

    def check_dialog():
        if not dialog.exists(timeout=0):
            raise RuntimeError(f"dialog closed while choosing {mode}")

    seen = []
    combo.set_focus()
    for step in range(count + 1):
        combo.type_keys("{HOME}" if step == 0 else "{DOWN}")
        check_dialog()
        try:
            selected = combo.selected_text()
        except Exception as error:
            check_dialog()
            if type(error).__name__ != "COMError":
                raise
            selected = combo.selected_text()
        write(f"blend mode read-back {selected!r}")
        seen.append(selected)
        if selected == mode:
            return
    raise RuntimeError(f"expected blend mode {mode!r}, saw {seen!r}")


def menu_name(name):
    return re.sub(r"\.\.\.|[…/\s]", "", name).casefold()


def _pattern(control, name):
    try:
        return getattr(control, "iface_" + name)
    except Exception:
        # UIA raises when the provider doesn't expose this pattern.
        return None


def _effect_candidates(parent):
    children = parent.children()
    labels = {}
    for index, child in enumerate(children):
        if child.element_info.control_type == "Text":
            label = child.window_text().strip()
            if label:
                labels[index] = label
    for index, child in enumerate(children):
        if labels:
            bounds = _pattern(child, "range_value")
            kind = child.element_info.control_type
            if bounds is not None or kind in ("Spinner", "Edit", "Slider"):
                # On a tie, prefer the preceding label.
                nearest = min(labels, key=lambda pos: abs(pos - index))
                yield labels[nearest], child, bounds
        yield from _effect_candidates(child)


def effect_controls(dialog):
    """Prefer a numeric box over a slider for the same label."""
    controls = {}
    for label, child, bounds in _effect_candidates(dialog):
        key = label.casefold()
        editable = child.element_info.control_type in ("Spinner", "Edit")
        rank = (bounds is not None, editable)
        if key not in controls or rank > controls[key][0]:
            controls[key] = rank, (label, child, bounds)
    if not controls:
        raise LookupError("no labelled numeric controls")
    return [control for _, control in controls.values()]


def _effect_value(box, bounds):
    if bounds is not None:
        return bounds.CurrentValue
    value = _pattern(box, "value")
    return value.CurrentValue if value is not None else box.window_text()


def configure_effect(dialog, job, table):
    controls = effect_controls(dialog)
    for label, box, bounds in controls:
        minimum = bounds.CurrentMinimum if bounds is not None else "?"
        maximum = bounds.CurrentMaximum if bounds is not None else "?"
        print(f"| `{job.filename}` | {label} | {_effect_value(box, bounds)} | "
              f"{minimum} | {maximum} |", file=table)
    table.flush()

    for key, setting in job.settings.items():
        for label, box, bounds in controls:
            if label.casefold().startswith(key.casefold()):
                break
        else:
            raise LookupError(f"missing numeric control for {key!r}")
        if bounds is None and setting in ("min", "max"):
            raise LookupError(f"missing numeric limits for {key!r}")
        if setting == "min":
            value = bounds.CurrentMinimum
        elif setting == "max":
            value = bounds.CurrentMaximum
        else:
            value = setting
        if box.element_info.control_type in ("Spinner", "Edit"):
            box.click_input()
            box.type_keys("^a")
            box.type_keys(str(int(value)) if int(value) == value else str(value))
            box.type_keys("{TAB}")
        elif bounds is not None:
            bounds.SetValue(value)
        else:
            raise LookupError(f"missing RangeValue for {key!r}")
        actual = _effect_value(box, bounds)
        if float(actual) != value:
            raise RuntimeError(f"{key} is {actual}, expected {value}")


def _dump_uia(parent, write, depth=1):
    patterns = {"RangeValue": "range_value", "Value": "value",
                "Toggle": "toggle", "Invoke": "invoke"}
    for child in parent.children():
        try:
            info = child.element_info
            supported = [name for name, attr in patterns.items()
                         if _pattern(child, attr) is not None]
            try:
                focusable = info.element.CurrentIsKeyboardFocusable
            except Exception:
                focusable = None
            write(f"depth={depth} control_type={info.control_type} name={info.name!r} "
                  f"auto_id={info.automation_id!r} class_name={info.class_name!r} "
                  f"rectangle={child.rectangle()} is_enabled={child.is_enabled()} "
                  f"is_keyboard_focusable={focusable} patterns={supported}")
        except Exception as error:
            write(f"depth={depth} UIA properties unavailable: {error}")
        try:
            _dump_uia(child, write, depth + 1)
        except Exception as error:
            write(f"UIA children unavailable: {error}")


def _dump_win32(dialog, write):
    import win32gui

    def describe(handle, _):
        try:
            write(f"handle={handle} class={win32gui.GetClassName(handle)!r} "
                  f"text={win32gui.GetWindowText(handle)!r} "
                  f"id={win32gui.GetDlgCtrlID(handle)} rect={win32gui.GetWindowRect(handle)} "
                  f"visible={win32gui.IsWindowVisible(handle)} "
                  f"enabled={win32gui.IsWindowEnabled(handle)}")
        except Exception as error:
            write(f"handle={handle} Win32 properties unavailable: {error}")
        return True

    win32gui.EnumChildWindows(dialog.handle, describe, None)


def _foreground_focus():
    # GetFocus only sees the caller's input queue. Query the foreground thread too.
    import ctypes
    from ctypes import wintypes

    class GuiThreadInfo(ctypes.Structure):
        _fields_ = [("cbSize", wintypes.DWORD), ("flags", wintypes.DWORD),
                    ("hwndActive", wintypes.HWND), ("hwndFocus", wintypes.HWND),
                    ("hwndCapture", wintypes.HWND), ("hwndMenuOwner", wintypes.HWND),
                    ("hwndMoveSize", wintypes.HWND), ("hwndCaret", wintypes.HWND),
                    ("rcCaret", wintypes.RECT)]

    info = GuiThreadInfo()
    info.cbSize = ctypes.sizeof(info)
    if not ctypes.windll.user32.GetGUIThreadInfo(0, ctypes.byref(info)):
        raise ctypes.WinError()
    return info.hwndFocus


def _dump_tab_order(dialog, write):
    import win32gui
    from pywinauto.keyboard import send_keys
    from pywinauto.uia_defines import IUIA

    automation = IUIA().iuia
    dialog.set_focus()
    first = None
    for step in range(1, 21):
        send_keys("{TAB}")
        try:
            element = automation.GetFocusedElement()
            rect = element.CurrentBoundingRectangle
            write(f"tab={step} control_type={element.CurrentControlType} "
                  f"name={element.CurrentName!r} auto_id={element.CurrentAutomationId!r} "
                  f"rectangle={(rect.left, rect.top, rect.right, rect.bottom)}")
        except Exception as error:
            write(f"tab={step} UIA focus unavailable: {error}")
            element = None
        for source, query in (("GetFocus", win32gui.GetFocus),
                              ("GetGUIThreadInfo", _foreground_focus)):
            try:
                handle = query()
                name = win32gui.GetClassName(handle) if handle else None
                write(f"tab={step} {source} handle={handle} class={name!r}")
            except Exception as error:
                write(f"tab={step} {source} unavailable: {error}")
        if first is None:
            first = element
        elif element is not None and automation.CompareElements(first, element):
            break


def dump_effect_dialog(dialog, write):
    """Keep the other diagnostic views available if one provider fails."""
    for section, dump in (("UIA", _dump_uia), ("Win32", _dump_win32),
                          ("Tab order", _dump_tab_order)):
        write(f"Effect dialog: {section}")
        try:
            dump(dialog, write)
        except Exception:
            write(traceback.format_exc())


class PaintNet:
    def __init__(self, exe, fixtures, log):
        self.exe = exe
        self.fixtures = fixtures
        self.log = log
        self.number = 0
        self.app = None
        self.sources = ()
        self.main_handle = None

    def write(self, message):
        print(message, flush=True)
        print(message, file=self.log, flush=True)

    def step(self, message):
        self.number += 1
        self.write(f"{self.number:03} {message}")

    @contextmanager
    def action(self, message):
        self.step(f"start {message}")
        number = self.number
        start = time.monotonic()
        status = "failed"
        try:
            yield
            status = "done"
        finally:
            self.write(f"{number:03} {status} {message} ({time.monotonic() - start:.2f}s)")

    def diagnostics(self):
        if self.app is None:
            return
        try:
            windows = self.app.windows(visible_only=False)
        except Exception:
            self.write(traceback.format_exc())
            return
        self.write(f"Paint.NET top-level windows: {len(windows)}")
        trees = []
        for window in windows:
            try:
                visible = window.is_visible()
                self.write(f"handle={window.handle} title={window.window_text()!r} "
                           f"class={window.class_name()!r} type={window.element_info.control_type!r} "
                           f"visible={visible}")
                if visible or window.handle == self.main_handle:
                    depth = None if window.element_info.automation_id == "EffectConfigForm" else 3
                    trees.append((window.handle, depth))
            except Exception:
                self.write(traceback.format_exc())
        for handle, depth in trees:
            self.write(f"UI tree for handle={handle}")
            # Give pywinauto a stdout with a real encoding, including on Windows.
            with TextIOWrapper(BytesIO(), encoding="utf-8") as tree:
                try:
                    with redirect_stdout(tree):
                        spec = self.app.window(handle=handle, visible_only=False)
                        spec.print_control_identifiers(depth=depth)
                except Exception:
                    traceback.print_exc(file=tree)
                tree.seek(0)
                self.write(tree.read())

    def open(self, bottom):
        from pywinauto import Application

        command = subprocess.list2cmdline([str(self.exe), str(self.fixtures / bottom.source)])
        self.app = Application(backend="uia")
        with self.action(f"open {bottom.source}"):
            self.app.start(command, timeout=TIMEOUT)
        with self.action("wait for main window"):
            name = re.escape(Path(bottom.source).name)
            main = self.app.window(title_re=rf"(?i).*{name}.*paint\.net.*")
            main.wait("ready", timeout=TIMEOUT)
            # Save As changes the title.
            self.main_handle = main.handle
            self.main = self.app.window(handle=self.main_handle)

    def dialogs(self):
        # UIA normally reports dialogs as Window, even when the tree says Dialog.
        for child, windows in ((True, self.main.descendants()),
                               (False, self.app.windows(visible_only=True))):
            for window in windows:
                if window.element_info.control_type not in ("Window", "Dialog"):
                    continue
                if not child and window.handle == self.main_handle:
                    continue
                if window.is_visible():
                    title = window.window_text()
                    # A child can lack an HWND. Top-level handles survive title changes.
                    key = (window.handle, title) if child else window.handle
                    yield key, child, window, title

    def dialog_snapshot(self):
        return {key for key, _, _, _ in self.dialogs()}

    def _dialog_spec(self, child, window, title, enabled_only):
        if child:
            return self.main.child_window(
                title=title, control_type=window.element_info.control_type,
                visible_only=True, enabled_only=enabled_only,
            )
        return self.app.window(handle=window.handle)

    def find_dialog(self, pattern, required=None, previous=(), seen=None, *, enabled_only=True):
        match = None
        for key, child, window, title in self.dialogs():
            if key in previous:
                continue
            if seen is not None and key not in seen:
                seen.add(key)
                location = "child" if child else "top-level"
                self.write(f"new {location} dialog title={title!r}")
            if match is not None or title in ("Colors", "Layers", "History", "Tools"):
                continue
            if not re.match(pattern, title, re.I) or (enabled_only and not window.is_enabled()):
                continue
            if required is not None and not required(window):
                continue
            match = self._dialog_spec(child, window, title, enabled_only)
        return match

    def wait_dialog(self, pattern, required=None, previous=(), description=None):
        from pywinauto.timings import wait_until

        seen = set() if required is not None else None
        with self.action(f"wait for {description or pattern}"):
            return wait_until(TIMEOUT, 0.2,
                              lambda: self.find_dialog(pattern, required, previous, seen),
                              op=lambda item, _: item is not None)

    def _overwrite_button(self, dialogs, save_as, expected_name):
        prompts = [window for _, _, window, title in dialogs if title == "Confirm Save As"]
        # A top-level Save As can own a prompt outside the main window's tree.
        if not prompts:
            for _, _, window, title in dialogs:
                if title == save_as:
                    prompts.extend(child for child in window.descendants()
                                   if child.element_info.control_type in ("Window", "Dialog")
                                   and child.window_text() == "Confirm Save As")
        for prompt in prompts:
            if not prompt.is_visible() or not prompt.is_enabled():
                continue
            text = [item.window_text() for item in prompt.descendants(control_type="Text")]
            self.write(f"Confirm Save As: {text!r}")
            message = " ".join(text).strip()
            matches = re.match(rf"{re.escape(expected_name)} already exists(?:[.…])?(?:\s|$)", message)
            answer = "Yes" if matches else "No"
            for button in prompt.descendants(control_type="Button"):
                if (button.window_text() in (answer, "&" + answer)
                        and button.is_visible() and button.is_enabled()):
                    return answer, button
        return None

    def wait_closed(self, title, *, expected_name=None):
        """Poll by literal title without retaining the dismissed UIA element."""
        pattern = re.compile(re.escape(title), re.I)
        deadline = time.monotonic() + TIMEOUT
        while True:
            try:
                dialogs = list(self.dialogs())
                if not any(pattern.fullmatch(name) for _, _, _, name in dialogs):
                    return
                choice = None
                if expected_name:
                    choice = self._overwrite_button(dialogs, title, expected_name)
            except Exception as error:
                # Windows-only UIA exceptions can occur mid-enumeration.
                if type(error).__name__ in ("COMError", "ElementNotAvailable", "ElementNotFoundError"):
                    return
                raise
            if choice is not None:
                answer, button = choice
                with self.action(f"click {answer} on Confirm Save As"):
                    button.click_input()
                if answer == "No":
                    raise RuntimeError(f"refused unexpected overwrite, expected {expected_name!r}")
                expected_name = None
            if time.monotonic() >= deadline:
                raise TimeoutError(f"dialog still visible: {title!r}")
            time.sleep(0.2)

    def confirm(self, button, previous):
        pattern = r"Flatten\Z" if button == "Flatten" else f"(?i){button}"

        def has_button(window):
            return any(re.match(pattern, control.window_text())
                       and control.is_visible() and control.is_enabled()
                       for control in window.descendants(control_type="Button"))

        dialog = self.wait_dialog(".*", has_button, previous, f"dialog with {button}")
        with self.action(f"click Button {button}"):
            title = dialog.window_text()
            dialog.child_window(control_type="Button", title_re=pattern).click_input()
            self.wait_closed(title)

    def find_visible(self, kind, pattern):
        # Menus and combo popups may be separate top-level windows.
        for window in self.app.windows():
            for control in window.descendants(control_type=kind):
                if (re.match(pattern, control.window_text(), re.I)
                        and control.is_visible() and control.is_enabled()):
                    return control
        return None

    def wait_visible(self, kind, pattern):
        from pywinauto.timings import wait_until

        return wait_until(TIMEOUT, 0.2, lambda: self.find_visible(kind, pattern),
                          op=lambda item, _: item is not None)

    def click(self, kind, pattern):
        with self.action(f"click {kind} {pattern}"):
            self.wait_visible(kind, pattern).click_input()

    def file_dialog(self, window, path, action):
        with self.action(f"enter file name {path}"):
            filename = self._filename_control(window)
            if filename is None:
                raise LookupError("file-name control disappeared")
            if filename.element_info.control_type != "Edit":
                edits = [edit for edit in filename.descendants(control_type="Edit")
                         if edit.is_visible()]
                if filename.element_info.automation_id == "FileNameControlHost":
                    edits = [edit for edit in edits if edit.element_info.automation_id == "1001"]
                if len(edits) != 1:
                    raise LookupError(f"expected one file-name Edit, found {len(edits)}")
                filename = edits[0]
            expected = str(path)
            # The dialog needs keyboard edits to register the new file name.
            filename.click_input()
            filename.type_keys("^a")
            filename.type_keys("{DELETE}")
            # Quote send_keys metacharacters in literal paths.
            keys = re.sub(r"[+^%~(){}]", r"{\g<0>}", expected)
            filename.type_keys(keys, with_spaces=True)
            value = filename.get_value()
            if value != expected:
                raise RuntimeError(f"file name is {value!r}, expected {expected!r}")
        with self.action(f"press Enter to {action}"):
            title = window.window_text()
            self.write(f"file name before {action}: {value!r}")
            filename.type_keys("{ENTER}")
            self.wait_closed(title, expected_name=path.name if action == "Save" else None)

    @staticmethod
    def _filename_control(window):
        for kind, ids in (("ComboBox", ("1148", "FileNameControlHost")), ("Edit", ("1001",))):
            for control in window.descendants(control_type=kind):
                if control.element_info.automation_id in ids and control.is_visible():
                    return control
        return None

    @staticmethod
    def has_filename(window):
        return PaintNet._filename_control(window) is not None

    def wait_file_dialog(self, previous):
        from pywinauto.timings import TimeoutError as UIATimeoutError

        try:
            return self.wait_dialog(".*", self.has_filename, previous, "new file-name dialog")
        except (TimeoutError, UIATimeoutError):
            try:
                candidates = list(self.dialogs())
            except Exception:
                self.write(traceback.format_exc())
                candidates = []
            for key, child, window, title in candidates:
                if key in previous:
                    continue
                try:
                    self._dialog_spec(child, window, title, False).print_control_identifiers()
                except Exception:
                    self.write(traceback.format_exc())
            raise

    def open_import(self):
        from pywinauto.keyboard import send_keys

        with self.action("focus Paint.NET"):
            self.main.wait("ready", timeout=TIMEOUT)
            self.main.set_focus()
        previous = self.dialog_snapshot()
        layers = self.main.child_window(title="Layers", control_type="MenuItem")
        try:
            with self.action("activate menu with Alt"):
                send_keys("{VK_MENU}")
            with self.action("read Layers access key"):
                key = access_letter(layers.element_info.element.CurrentAccessKey)
            with self.action(f"Layers via {key}"):
                send_keys(key, vk_packet=False)
            with self.action("read Import from File access key"):
                item = self.wait_visible("MenuItem", r"Import from File")
                key = access_letter(item.element_info.element.CurrentAccessKey)
            with self.action(f"Import from File via {key}"):
                send_keys(key, vk_packet=False)
            return self.wait_file_dialog(previous)
        except Exception:
            self.write(traceback.format_exc())
            self.diagnostics()
            # A slow dialog may have appeared during diagnostics.
            dialog = self.find_dialog(".*", self.has_filename, previous, set())
            if dialog is not None:
                return dialog
        with self.action("dismiss menu before click fallback"):
            send_keys("{ESC}{ESC}")
        with self.action("click Layers"):
            layers.click_input()
        self.click("MenuItem", r"Import from File")
        return self.wait_file_dialog(previous)

    def import_layer(self, layer):
        dialog = self.open_import()
        self.step(f"import dialog title={dialog.window_text()!r}")
        with self.action("wait for import dialog ready"):
            dialog.wait("ready", timeout=TIMEOUT)
        self.file_dialog(dialog, self.fixtures / layer.source, "Open")
        with self.action(f"wait for {layer.source} import"):
            self.main.wait("ready", timeout=TIMEOUT)

    def select_layer(self, index_from_top):
        with self.action(f"select layer {index_from_top} from top"):
            for _, _, window, title in self.dialogs():
                if title != "Layers" or window.element_info.automation_id != "LayersForm":
                    continue
                for strip in window.descendants(control_type="Pane"):
                    if strip.element_info.automation_id != "layersStrip":
                        continue
                    children = strip.children()
                    height = children[0].rectangle().height() if children else None
                    coords = layer_row_center(strip.rectangle(), index_from_top,
                                              len(self.sources), height)
                    strip.click_input(coords=coords)
                    return
            raise LookupError("layersStrip not found in Layers")

    def properties(self, layer):
        with self.action(f"F4 on {layer.source}"):
            self.main.type_keys("{F4}")
        dialog = self.wait_dialog("Layer Properties.*")
        with self.action("check selected layer"):
            edits = [(edit, edit.get_value()) for edit in dialog.descendants(control_type="Edit")]
            if not any(layer_name_matches(name, layer.source) for _, name in edits):
                message = f"expected {layer.source}, found {[value for _, value in edits]}"
                self.write(message)
                dialog.type_keys("{ESC}")
                raise RuntimeError(message)
            opacity, = (edit for edit, value in edits if value.isdigit())
        with self.action(f"blend mode {layer.mode}"):
            choose_blend_mode(dialog, layer.mode, self.write)
        with self.action(f"opacity {layer.opacity}"):
            opacity.type_keys("^a" + str(layer.opacity))
            if opacity.get_value() != str(layer.opacity):
                raise RuntimeError(f"opacity is {opacity.get_value()}, expected {layer.opacity}")
        with self.action("confirm layer properties"):
            title = dialog.window_text()
            dialog.child_window(title="OK", control_type="Button").click_input()
            self.wait_closed(title)

    def open_source(self, path):
        source = str(path.resolve())
        if self.sources != (source,):
            self.close()
            self.open(Layer(source))
            self.sources = (source,)

    def effect_close_prompt(self, previous):
        deadline = time.monotonic() + TIMEOUT
        waiting_for_exit = False
        while self.app.is_process_running():
            try:
                if not waiting_for_exit and self.dialog_snapshot() - previous:
                    return True
            except Exception:
                if not self.app.is_process_running():
                    return False
                import win32gui

                if win32gui.IsWindow(self.main_handle):
                    raise
                self.write("main window closed; waiting for exit")
                waiting_for_exit = True
            if time.monotonic() >= deadline:
                raise TimeoutError("waiting for Paint.NET exit or discard prompt")
            time.sleep(0.2)
        return False

    def click_menu(self, name):
        target = menu_name(name)
        deadline = time.monotonic() + TIMEOUT
        with self.action(f"click menu item {name}"):
            while True:
                names = []
                for window in self.app.windows():
                    for item in window.descendants(control_type="MenuItem"):
                        if not item.is_visible():
                            continue
                        text = item.window_text()
                        names.append(text)
                        if menu_name(text) == target and item.is_enabled():
                            item.click_input()
                            return
                if time.monotonic() >= deadline:
                    self.write(f"available menu items: {names!r}")
                    raise LookupError(f"missing menu item {name!r}")
                time.sleep(0.2)

    def apply_effect(self, job, table):
        self.main.wait("ready", timeout=TIMEOUT)
        self.main.set_focus()
        previous = self.dialog_snapshot()
        for name in (*job.menu, job.item):
            self.click_menu(name)
        dialog = self.wait_dialog(".*", previous=previous, description=job.item)
        with self.action(f"configure {job.filename}"):
            dialog.wait("ready", timeout=TIMEOUT)
            title = dialog.window_text()
            try:
                try:
                    configure_effect(dialog, job, table)
                except Exception:
                    dump_effect_dialog(dialog, self.write)
                    raise
                dialog.child_window(title="OK", control_type="Button").click_input()
            except Exception:
                try:
                    with redirect_stdout(self.log):
                        dialog.print_control_identifiers()
                except Exception:
                    self.write(traceback.format_exc())
                raise
            self.wait_closed(title)

    def undo_effect(self):
        with self.action("Ctrl+Z to undo effect"):
            self.main.type_keys("^z")

    def save(self, path, flatten=True):
        from pywinauto.timings import wait_until

        try:
            path.unlink()
        except FileNotFoundError:
            pass
        else:
            self.write(f"removed existing export {path}")
        previous = self.dialog_snapshot()
        with self.action(f"Save As PNG {path.name}"):
            self.main.type_keys("^+s")
        dialog = self.wait_file_dialog(previous)
        with self.action("expand file types"):
            for lookup in ({"auto_id": "FileTypeControlHost"}, {"title_re": "Save as type.*"}):
                file_type = dialog.child_window(control_type="ComboBox", **lookup)
                if file_type.exists(timeout=0):
                    file_type.expand()
                    self.click("ListItem", r".*\*\.png\b")
                    break
            else:
                self.write("file type not set: no type box found, using full .png path")
        self.file_dialog(dialog, path, "Save")
        config = self.wait_dialog(SAVE_OPTIONS_TITLE)
        with self.action("accept default PNG configuration"):
            ok = config.child_window(title="OK", control_type="Button")
            ok.wait("ready", timeout=TIMEOUT)
            previous = self.dialog_snapshot()
            title = config.window_text()
            ok.click_input()
            self.wait_closed(title)
        if flatten:
            self.confirm("Flatten", previous)
        with self.action("wait for flattened PNG" if flatten else "wait for PNG"):
            wait_until(TIMEOUT, 0.2, lambda: path.is_file() and path.name in self.main.window_text())
            self.main.wait("ready", timeout=TIMEOUT)
        if flatten:
            with self.action("Ctrl+Z to undo flatten"):
                self.main.type_keys("^z")

    def export(self, job, path):
        sources = tuple(layer.source for layer in job.layers)
        if self.sources != sources:
            self.close()
            self.open(job.layers[0])
            for layer in job.layers[1:]:
                self.import_layer(layer)
            self.sources = sources
        if len(job.layers) == 3:
            self.select_layer(1)
            self.properties(job.layers[1])
        self.select_layer(0)
        self.properties(job.layers[-1])
        self.save(path)
        # Undoing Flatten can leave Background selected.
        self.select_layer(0)

    def close(self):
        if self.app is None:
            return
        previous = self.dialog_snapshot()
        with self.action("close Paint.NET without saving"):
            self.main.type_keys("%{F4}")
        # A single-layer identity Save As leaves a clean document and exits directly.
        if len(self.sources) != 1 or self.effect_close_prompt(previous):
            self.confirm(r"Don['’]t Save|Discard", previous)
        with self.action("wait for Paint.NET exit"):
            self.app.wait_for_process_exit(timeout=TIMEOUT)
        self.app = None
        self.main_handle = None
        self.sources = ()


def main():
    # Redirected Windows output can otherwise reject characters in UI titles.
    if isinstance(sys.stdout, TextIOWrapper):
        sys.stdout.reconfigure(errors="backslashreplace")
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pdn", "fixtures", "out"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--set", choices=("blend", "effects"), default="blend")
    parser.add_argument("--effect-fixtures", type=Path)
    args = parser.parse_args()
    effects = None
    if args.set == "effects":
        if args.effect_fixtures is None:
            parser.error("--set effects requires --effect-fixtures")
        effects = args.effect_fixtures.resolve()
    out = args.out.resolve()
    fixtures = args.fixtures.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with (out / "log.txt").open("w", encoding="utf-8") as log:
        driver = PaintNet(args.pdn, fixtures, log)
        try:
            result = run(driver, fixtures, out, effects)
            driver.close()
            return result
        except Exception:
            driver.write(traceback.format_exc())
            driver.diagnostics()
            try:
                from PIL import ImageGrab

                ImageGrab.grab(all_screens=True).save(out / f"error-{driver.number:03}.png")
            except Exception:
                driver.write(traceback.format_exc())
            try:
                if driver.app is not None and driver.app.is_process_running():
                    with driver.action("terminate failed Paint.NET session without saving"):
                        driver.app.kill()
            except Exception:
                driver.write(traceback.format_exc())
            raise


if __name__ == "__main__":
    raise SystemExit(main())
