"""Driver contract tests. No desktop, ffmpeg, or third-party modules required."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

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
