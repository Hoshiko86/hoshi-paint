"""Drive English Paint.NET 5.2 on Windows and verify its blend exports."""

import argparse
from pathlib import Path
import re
import struct
import subprocess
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


def check_png(reference, exported):
    from PIL import Image, ImageChops

    with Image.open(reference) as original, Image.open(exported) as saved:
        expected = original.convert("RGBA")
        actual = saved.convert("RGBA")
    if expected.size != actual.size:
        raise ValueError(f"{exported}: expected {expected.size}, got {actual.size}")
    result = compare_rgba(expected.tobytes(), actual.tobytes())
    if result[0]:
        # Show alpha-only changes and differences in RGB under transparent pixels.
        red, green, blue, alpha = ImageChops.difference(expected, actual).split()
        diff = ImageChops.lighter(ImageChops.lighter(red, green), ImageChops.lighter(blue, alpha))
        diff.point(lambda value: value * 255 / result[1]).save(exported.with_suffix(".diff.png"))
    return result


def run(driver, fixtures, out):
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
    for job in exports:
        if len(job.layers) == 3:
            driver.export(job, out / job.filename)
    return 0


TIMEOUT = 20


class PaintNet:
    def __init__(self, exe, fixtures, log):
        self.exe = exe
        self.fixtures = fixtures
        self.log = log
        self.number = 0
        self.app = None
        self.sources = ()

    def step(self, message):
        self.number += 1
        print(f"{self.number:03} {message}", file=self.log, flush=True)

    def open(self, bottom):
        from pywinauto import Application

        self.step(f"open {bottom.source}")
        command = subprocess.list2cmdline([str(self.exe), str(self.fixtures / bottom.source)])
        self.app = Application(backend="uia")
        self.app.start(command, timeout=TIMEOUT)
        self.main = self.app.window(title_re=r"(?i).*bottom\.png.*paint\.net.*")
        self.main.wait("ready", timeout=TIMEOUT)
        # Save As changes the title.
        self.main = self.app.window(handle=self.main.handle)

    def dialog(self, title):
        window = self.app.window(title_re=title)
        window.wait("ready", timeout=TIMEOUT)
        return window

    def find_visible(self, kind, pattern):
        # Menus and combo popups may be separate top-level windows.
        for window in self.app.windows():
            for control in window.descendants(control_type=kind):
                if (re.match(pattern, control.window_text(), re.I)
                        and control.is_visible() and control.is_enabled()):
                    return control
        return None

    def click(self, kind, pattern):
        from pywinauto.timings import wait_until

        control = wait_until(TIMEOUT, 0.2, lambda: self.find_visible(kind, pattern),
                             op=lambda item, _: item is not None)
        control.click_input()

    def file_dialog(self, window, path, action):
        self.step(f"{action} {path}")
        window.child_window(control_type="Edit", title_re="File name.*").set_edit_text(str(path))
        window.child_window(control_type="Button", title=action).click_input()
        window.wait_not("visible", timeout=TIMEOUT)

    def import_layer(self, layer):
        self.step(f"Layers > Import from File > {layer.source}")
        self.main.wait("ready", timeout=TIMEOUT)
        self.main.child_window(title="Layers", control_type="MenuItem").click_input()
        self.click("MenuItem", r"Import from File")
        dialog = self.dialog(r"(?i)(Open|Import).*")
        self.file_dialog(dialog, self.fixtures / layer.source, "Open")
        self.main.wait("ready", timeout=TIMEOUT)

    def properties(self, layer):
        self.step(f"F4 on {layer.source}")
        self.main.type_keys("{F4}")
        dialog = self.dialog("Layer Properties.*")
        edits = [(edit, edit.get_value()) for edit in dialog.descendants(control_type="Edit")]
        if not any(name in (layer.source, Path(layer.source).stem) for _, name in edits):
            raise RuntimeError(f"expected {layer.source}, found {[value for _, value in edits]}")
        opacity, = (edit for edit, value in edits if value.isdigit())
        self.step(f"blend mode {layer.mode}")
        dialog.child_window(control_type="ComboBox").select(layer.mode)
        self.step(f"opacity {layer.opacity}")
        opacity.type_keys("^a" + str(layer.opacity))
        if opacity.get_value() != str(layer.opacity):
            raise RuntimeError(f"opacity is {opacity.get_value()}, expected {layer.opacity}")
        self.step("confirm layer properties")
        dialog.child_window(title="OK", control_type="Button").click_input()
        dialog.wait_not("visible", timeout=TIMEOUT)

    def save(self, path):
        from pywinauto.timings import wait_until

        if path.exists():
            raise FileExistsError(path)
        self.step(f"Save As PNG {path.name}")
        self.main.type_keys("^+s")
        dialog = self.dialog("Save As")
        dialog.child_window(control_type="ComboBox", title_re="Save as type.*").expand()
        self.click("ListItem", r".*\*\.png\b")
        self.file_dialog(dialog, path, "Save")
        self.step("accept default PNG configuration")
        config = self.dialog("Save Configuration.*")
        ok = config.child_window(title="OK", control_type="Button")
        ok.wait("ready", timeout=TIMEOUT)
        ok.click_input()
        config.wait_not("visible", timeout=TIMEOUT)
        self.step("flatten")
        self.click("Button", "Flatten")
        wait_until(TIMEOUT, 0.2, lambda: path.is_file() and path.name in self.main.window_text())
        self.main.wait("ready", timeout=TIMEOUT)
        self.step("Ctrl+Z to undo flatten")
        self.main.type_keys("^z")

    def export(self, job, path):
        sources = tuple(layer.source for layer in job.layers)
        if self.sources != sources:
            self.close()
            self.open(job.layers[0])
            for layer in job.layers[1:]:
                self.import_layer(layer)
            self.sources = sources
        # Import and undo-flatten both leave the top layer selected.
        if len(job.layers) == 3:
            self.step("select middle layer (Alt+Page Down)")
            self.main.type_keys("%{PGDN}")
            self.properties(job.layers[1])
            self.step("select top layer (Alt+Page Up)")
            self.main.type_keys("%{PGUP}")
        self.properties(job.layers[-1])
        self.save(path)

    def close(self):
        if self.app is None:
            return
        self.step("close Paint.NET without saving")
        self.main.type_keys("%{F4}")
        self.click("Button", r"Don['’]t Save|Discard")
        self.app.wait_for_process_exit(timeout=TIMEOUT)
        self.app = None
        self.sources = ()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pdn", "fixtures", "out"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    fixtures = args.fixtures.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with (out / "log.txt").open("w", encoding="utf-8") as log:
        driver = PaintNet(args.pdn, fixtures, log)
        try:
            result = run(driver, fixtures, out)
            driver.close()
            return result
        except Exception:
            traceback.print_exc(file=log)
            try:
                from PIL import ImageGrab

                ImageGrab.grab(all_screens=True).save(out / f"error-{driver.number:03}.png")
            finally:
                if driver.app is not None and driver.app.is_process_running():
                    driver.step("terminate failed Paint.NET session without saving")
                    driver.app.kill()
            raise


if __name__ == "__main__":
    raise SystemExit(main())
