"""Record a desktop scenario for Visual check. Only live runs need GUI modules."""

import argparse
import logging
import os
from pathlib import Path
import platform
import subprocess
import sys
import time


def os_name(system):
    return {"Windows": "windows", "Darwin": "macos", "Linux": "linux"}[system]


def output_names(host, scenario):
    return (f"{host}-{scenario}.mp4", f"{host}-{scenario}.gif", f"{host}-log.txt")


def screenshot_name(host, number, step):
    return f"{host}-{number:02d}-{step}.png"


def capture_args(host, video, display=None):
    source = {
        "windows": ["-f", "gdigrab", "-framerate", "10", "-i", "desktop"],
        "macos": ["-f", "avfoundation", "-framerate", "10", "-capture_cursor", "1",
                  "-i", "Capture screen 0:none"],
        "linux": ["-f", "x11grab", "-framerate", "10", "-i", display],
    }[host]
    return [
        "ffmpeg", "-hide_banner", "-y", *source, "-r", "10", "-c:v", "libx264",
        "-preset", "ultrafast", "-tune", "zerolatency", "-pix_fmt", "yuv420p",
        "-movflags", "frag_keyframe+empty_moov", "-flush_packets", "1", str(video),
    ]


def gif_args(video, gif):
    return [
        "ffmpeg", "-hide_banner", "-y", "-i", str(video),
        "-vf", "fps=8,scale='min(960,iw)':-1", str(gif),
    ]


def check_running(process, name):
    code = process.poll()
    if code is not None:
        raise RuntimeError(f"{name} exited early with status {code}")


def check_mac_permissions():
    import ctypes

    services = ctypes.CDLL("/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices")
    if not services.AXIsProcessTrusted():
        raise RuntimeError("Synthetic input blocked. Grant Accessibility permission to the runner.")
    if not services.CGPreflightScreenCaptureAccess():
        raise RuntimeError("Capture blocked. Grant Screen Recording permission to the runner.")


def mac_window(pid, timeout):
    script = f'''
        tell application "System Events"
            if not (exists process whose unix id is {pid}) then return ""
            tell (first process whose unix id is {pid})
                if not (exists window whose name ends with "Hoshi Paint") then return ""
                set frontmost to true
                set w to first window whose name ends with "Hoshi Paint"
                return (position of w) & (size of w)
            end tell
        end tell
    '''
    result = subprocess.check_output(["osascript", "-e", script], text=True, timeout=timeout)
    if result.strip():
        return tuple(map(int, result.split(",")))


def linux_window(timeout):
    # Bare Xvfb has no window manager to give the app keyboard focus.
    result = subprocess.check_output([
        "xdotool", "search", "--sync", "--onlyvisible", "--limit", "1",
        "--name", "Hoshi Paint$", "windowfocus", "getwindowgeometry", "--shell",
    ], text=True, timeout=timeout)
    fields = dict(line.split("=", 1) for line in result.splitlines())
    return tuple(int(fields[key]) for key in ("X", "Y", "WIDTH", "HEIGHT"))


def wait_for_window(host, app, gui):
    deadline = time.monotonic() + 60
    while (remaining := deadline - time.monotonic()) > 0:
        check_running(app, "app")
        try:
            if host == "linux":
                return linux_window(min(1, remaining))
            if host == "macos":
                rect = mac_window(app.pid, min(5, remaining))
                if rect:
                    return rect
            else:
                for window in gui.getWindowsWithTitle("Hoshi Paint"):
                    if window.title.endswith("Hoshi Paint") and window.width > 0:
                        if not window.isActive:
                            window.activate()
                        return window.left, window.top, window.width, window.height
        except subprocess.TimeoutExpired:
            continue
        time.sleep(min(0.2, remaining))
    raise TimeoutError("Hoshi Paint window did not appear within 60 seconds")


def launch(gui, rect, shot):
    shot("launch")


def line_curve(gui, rect, shot):
    left, top, width, height = rect
    x, y = left + width // 2, top + round(height * 0.60)
    third = width // 12
    start = x - 3 * third // 2
    gui.press("o")
    time.sleep(0.5)
    gui.moveTo(start, y, duration=0.5)
    gui.dragTo(start + 3 * third, y, duration=1)
    time.sleep(0.5)
    # The inner nubs are at one and two thirds, not at the midpoint.
    gui.moveTo(start + third, y, duration=0.5)
    gui.dragTo(start + third, y - height // 7, duration=0.6)
    shot("bent")
    gui.press("enter")
    shot("committed")


def panel_drag(gui, rect, shot):
    left, top, width, _ = rect
    x, y = left + width // 2, top + 15
    shot("before")
    gui.moveTo(x, y, duration=0.5)
    # dragTo interpolates small steps and emits native drag events on macOS.
    gui.dragTo(x + 200, y + 100, duration=2)
    shot("after")


SCENARIOS = {"launch": launch, "line-curve": line_curve, "panel-drag": panel_drag}


def screenshot(host, path):
    logging.info("Screenshot %s", path)
    # Pillow can capture Xvfb directly without a desktop session or scrot.
    from PIL import ImageGrab

    if host == "linux":
        ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).save(path)
    else:
        ImageGrab.grab().save(path)


def terminate(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def record(host, scenario, out, video, app, gui, rect, log):
    command = capture_args(host, video, os.environ.get("DISPLAY"))
    logging.info("Starting %s", command)
    recorder = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=log, stderr=log)
    number = 0

    def shot(step):
        nonlocal number
        time.sleep(0.6)
        check_running(app, "app")
        check_running(recorder, "ffmpeg")
        number += 1
        screenshot(host, out / screenshot_name(host, number, step))

    try:
        # Wait for the fragmented MP4 header before driving the UI.
        deadline = time.monotonic() + 30
        while not video.exists() or not video.stat().st_size:
            check_running(app, "app")
            check_running(recorder, "ffmpeg")
            if time.monotonic() >= deadline:
                raise TimeoutError("ffmpeg did not start capturing within 30 seconds")
            time.sleep(0.1)
        time.sleep(0.6)
        SCENARIOS[scenario](gui, rect, shot)
        time.sleep(0.6)
        check_running(app, "app")
        check_running(recorder, "ffmpeg")
    finally:
        try:
            recorder.communicate(b"q", timeout=15)
        finally:
            terminate(recorder)
    if recorder.returncode:
        raise RuntimeError(f"ffmpeg capture failed with status {recorder.returncode}")


def run(host, scenario, app_path, out):
    out.mkdir(parents=True, exist_ok=True)
    if host == "linux" and scenario == "panel-drag":
        (out / "linux-panel-drag-skipped.txt").write_text(
            "Linux panels live inside the main window. Xvfb has no window manager.\n",
            encoding="utf-8",
        )
        return 0

    video, gif, log_path = (out / name for name in output_names(host, scenario))
    with log_path.open("w", encoding="utf-8") as log:
        logging.basicConfig(stream=log, level=logging.INFO, format="%(asctime)s %(message)s")
        logging.info("Running %s on %s with %s", scenario, host, app_path)
        app = None
        try:
            if host == "macos":
                check_mac_permissions()
            import pyautogui as gui

            app = subprocess.Popen([app_path.resolve()], stdout=log, stderr=log)
            rect = wait_for_window(host, app, gui)
            logging.info("Window rectangle %s", rect)
            record(host, scenario, out, video, app, gui, rect, log)
            check_running(app, "app")
            subprocess.run(gif_args(video, gif), stdout=log, stderr=log,
                           timeout=120, check=True)
            check_running(app, "app")
        except Exception:
            logging.exception("Visual check failed")
            if host == "macos":
                logging.error("Check Accessibility, Automation (System Events) and Screen Recording permissions.")
            try:
                screenshot(host, out / screenshot_name(host, 0, "failure"))
            except Exception:
                logging.exception("Could not save failure screenshot")
            print(f"Visual check failed. See {log_path}", file=sys.stderr)
            return 1
        finally:
            if app is not None:
                terminate(app)
        logging.info("Visual check complete")
        return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--scenario", choices=SCENARIOS)
    parser.add_argument("--app", type=Path)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args(argv)
    if args.list:
        print(*SCENARIOS, sep="\n")
        return 0
    if not (args.scenario and args.app and args.out):
        parser.error("provide --list or --scenario, --app and --out")
    return run(os_name(platform.system()), args.scenario, args.app, args.out)


if __name__ == "__main__":
    sys.exit(main())
