"""Driver contract tests. No desktop, ffmpeg, or third-party modules required."""

import ctypes
from ctypes import wintypes
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, call, patch

import visual_check as driver


class VisualCheckTests(unittest.TestCase):
    def cli(self, *args):
        return subprocess.run(
            [sys.executable, "-S", driver.__file__, *args],
            capture_output=True, text=True,
        )

    def test_list(self):
        result = self.cli("--list")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(), ["launch", "line-curve", "panel-drag"])

    def test_unknown_scenario_lists_choices(self):
        result = self.cli("--scenario", "missing", "--app", "app", "--out", "out")
        self.assertEqual(result.returncode, 2)
        for name in ("launch", "line-curve", "panel-drag"):
            self.assertIn(name, result.stderr)

    def test_capture_sources_and_encoding(self):
        for host, device, source in [
            ("windows", "gdigrab", "desktop"),
            ("macos", "avfoundation", "Capture screen 0:none"),
            ("linux", "x11grab", ":99"),
        ]:
            with self.subTest(host=host):
                args = driver.capture_args(host, Path("output file.mp4"), ":99")
                self.assertEqual(args[0], "ffmpeg")
                self.assertEqual(args[-1], "output file.mp4")
                for flag, value in [
                    ("-f", device), ("-i", source), ("-framerate", "10"),
                    ("-c:v", "libx264"), ("-pix_fmt", "yuv420p"),
                    ("-movflags", "frag_keyframe+empty_moov"),
                ]:
                    self.assertEqual(args[args.index(flag) + 1], value)

    @patch("visual_check.subprocess.run")
    def test_macos_screenshot_uses_screencapture(self, runner):
        driver.screenshot("macos", Path("one frame.png"))
        runner.assert_called_once_with(
            ["screencapture", "-x", "one frame.png"], timeout=15, check=True,
        )

    def test_single_frame_uses_video_input(self):
        for host in ("windows", "linux"):
            with self.subTest(host=host):
                video = driver.capture_args(host, "video.mp4", ":99")
                args = driver.screenshot_args(host, Path("one frame.png"), ":99")
                self.assertEqual(args, video[:video.index("-i") + 2] + [
                    "-frames:v", "1", "-update", "1", "one frame.png",
                ])

    def test_clamp_point(self):
        screen = (1024, 768)
        self.assertEqual(driver.clamp_point(-8, 900, screen), (0, 767))
        self.assertEqual(driver.clamp_point(1024, -8, screen), (1023, 0))
        self.assertEqual(driver.clamp_point(412, 315, screen), (412, 315))

    @patch("visual_check.time.sleep")
    def test_drag_moves_in_steps_inside_screen(self, _sleep):
        gui = Mock()
        gui.size.return_value = (100, 80)
        driver.drag(gui, (-5, 60), (200, 20))
        self.assertEqual(gui.method_calls[:3], [
            call.size(), call.moveTo(0, 60, duration=0.5), call.mouseDown(0, 60),
        ])
        moves = gui.method_calls[3:-1]
        self.assertGreater(len(moves), 1)
        for move in moves:
            x, y = move.args
            self.assertTrue(0 <= x < 100 and 20 <= y <= 60)
        self.assertEqual(moves[-1].args, (99, 20))
        self.assertEqual(gui.method_calls[-1], call.mouseUp())

    @patch("ctypes.WINFUNCTYPE", ctypes.CFUNCTYPE, create=True)
    @patch("ctypes.windll", create=True)
    @patch("visual_check.time.sleep")
    def test_windows_reads_maximized_rectangle(self, _sleep, windll):
        user32 = windll.user32
        panel, hidden, foreign, main = 1, 2, 3, 0x100000004 if ctypes.sizeof(ctypes.c_void_p) == 8 else 4

        def enumerate_windows(callback, param):
            for hwnd in (panel, hidden, foreign, main):
                if not callback(hwnd, param):
                    break
            return True

        def read_pid(hwnd, pid):
            ctypes.cast(pid, ctypes.POINTER(wintypes.DWORD))[0] = 99 if hwnd == foreign else 42

        def read_rect(hwnd, bounds):
            user32.ShowWindow.assert_called_once_with(main, 3)
            self.assertEqual(hwnd, main)
            ctypes.cast(bounds, ctypes.POINTER(wintypes.RECT))[0] = wintypes.RECT(-8, -8, 1032, 776)
            return True

        user32.EnumWindows.side_effect = enumerate_windows
        user32.IsWindowVisible.side_effect = lambda hwnd: hwnd != hidden
        user32.GetWindowThreadProcessId.side_effect = read_pid
        user32.GetWindow.side_effect = lambda hwnd, flag: main if hwnd == panel and flag == 4 else 0
        user32.GetWindowRect.side_effect = read_rect
        app = Mock(pid=42, **{"poll.return_value": None})
        rect = driver.wait_for_window("windows", app, None)
        self.assertEqual(rect, (-8, -8, 1040, 784))

    def fake_quartz(self):
        return Mock(kCGWindowOwnerPID="pid", kCGWindowLayer="layer", kCGWindowBounds="bounds",
                    kCGWindowListOptionOnScreenOnly=1, kCGNullWindowID=0)

    @patch("visual_check.time.sleep")
    def test_mac_retries_until_largest_layer_zero_window_of_pid_is_visible(self, _sleep):
        def window(pid, layer, width, height):
            return {"pid": pid, "layer": layer,
                    "bounds": {"X": 10, "Y": 20, "Width": width, "Height": height}}

        quartz = self.fake_quartz()
        quartz.CGWindowListCopyWindowInfo.side_effect = [[], [
            window(99, 0, 1200, 900), window(42, 1, 1000, 800),
            window(42, 0, 900, 100), window(42, 0, 800, 600), window(42, 0, 200, 700),
        ]]
        app = Mock(pid=42, **{"poll.return_value": None})
        gui = Mock()
        with patch.dict(sys.modules, Quartz=quartz):
            self.assertEqual(driver.wait_for_window("macos", app, gui), (10, 20, 800, 600))
        self.assertEqual(quartz.CGWindowListCopyWindowInfo.call_args_list, [call(1, 0)] * 2)
        gui.click.assert_called_once_with(410, 35)

    @patch("visual_check.time.monotonic", side_effect=[0, 0, 30, 60])
    @patch("visual_check.time.sleep")
    def test_mac_logs_missing_window_at_timeout(self, _sleep, _clock):
        app = Mock(pid=42, **{"poll.return_value": None})
        quartz = self.fake_quartz()
        quartz.CGWindowListCopyWindowInfo.return_value = []
        with patch.dict(sys.modules, Quartz=quartz), self.assertLogs(level="ERROR") as logs:
            with self.assertRaises(TimeoutError):
                driver.wait_for_window("macos", app, None)
        self.assertIn("PID 42", logs.output[-1])

    @patch("visual_check.time.monotonic", side_effect=[0, 59.997, 60])
    @patch("visual_check.subprocess.check_output")
    def test_window_search_timeout_is_at_least_two_seconds_near_deadline(self, runner, _clock):
        app = Mock(pid=42, **{"poll.return_value": None})
        runner.side_effect = subprocess.TimeoutExpired("xdotool", 2)
        with self.assertLogs(level="ERROR"), self.assertRaises(TimeoutError):
            driver.wait_for_window("linux", app, None)
        self.assertGreaterEqual(runner.call_args.kwargs["timeout"], 2)

    def test_gif(self):
        args = driver.gif_args("launch.mp4", "launch.gif")
        self.assertEqual(args[args.index("-i") + 1], "launch.mp4")
        self.assertEqual(args[args.index("-vf") + 1], "fps=8,scale='min(960,iw)':-1")
        self.assertEqual(args[-1], "launch.gif")

    def test_output_names(self):
        for system, host in [("Windows", "windows"), ("Darwin", "macos"), ("Linux", "linux")]:
            with self.subTest(system=system):
                self.assertEqual(driver.os_name(system), host)
                self.assertEqual(driver.output_names(host, "line-curve"), (
                    f"{host}-line-curve.mp4", f"{host}-line-curve.gif", f"{host}-log.txt",
                ))
                self.assertEqual(driver.screenshot_name(host, 2, "committed"),
                                 f"{host}-02-committed.png")

    @patch("visual_check.platform.system", return_value="Linux")
    def test_linux_skips_panel_drag_without_app_or_display(self, _system):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp) / "visual"
            result = driver.main(["--scenario", "panel-drag", "--app", "missing", "--out", str(out)])
            self.assertEqual(result, 0)
            reason = out / "linux-panel-drag-skipped.txt"
            self.assertEqual(list(out.iterdir()), [reason])
            self.assertIn("inside the main window", reason.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
