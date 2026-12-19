"""Driver contract tests. No desktop, ffmpeg, or third-party modules required."""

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

    def test_single_frame_uses_video_input(self):
        for host in ("windows", "macos", "linux"):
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

    @patch("visual_check.time.sleep")
    def test_windows_reads_maximized_rectangle(self, _sleep):
        gui = Mock()
        window = Mock(title="Hoshi Paint", width=1400, isActive=True)
        gui.getWindowsWithTitle.return_value = [window]

        def maximize():
            window.left, window.top, window.width, window.height = (-8, -8, 1040, 784)

        window.maximize.side_effect = maximize
        rect = driver.wait_for_window("windows", Mock(**{"poll.return_value": None}), gui)
        self.assertEqual(rect, (-8, -8, 1040, 784))

    @patch("visual_check.time.sleep")
    @patch("visual_check.subprocess.check_output")
    def test_mac_retries_until_system_events_finds_process(self, runner, _sleep):
        app = Mock(pid=42)
        app.poll.return_value = None
        runner.side_effect = [
            subprocess.CalledProcessError(1, "osascript", stderr="process missing (-1728)"),
            "10, 20, 800, 600",
        ]
        self.assertEqual(driver.wait_for_window("macos", app, None), (10, 20, 800, 600))
        self.assertEqual(runner.call_count, 2)

    @patch("visual_check.time.monotonic", side_effect=[0, 0, 30, 60])
    @patch("visual_check.time.sleep")
    @patch("visual_check.subprocess.check_output")
    def test_mac_logs_last_error_at_timeout(self, runner, _sleep, _clock):
        app = Mock(pid=42)
        app.poll.return_value = None
        runner.side_effect = [
            subprocess.CalledProcessError(1, "osascript", stderr=message)
            for message in ("process missing", "window missing")
        ]
        with self.assertLogs(level="ERROR") as logs, self.assertRaises(TimeoutError):
            driver.wait_for_window("macos", app, None)
        self.assertIn("window missing", logs.output[-1])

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
