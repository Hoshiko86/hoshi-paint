"""Offline tests for the Paint.NET reference driver."""

from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import Mock, patch

import paintnet_export as driver


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "crates/hoshi-core/tests/fixtures/blend"


class ExportTests(unittest.TestCase):
    def test_jobs_match_documented_files(self):
        readme = (FIXTURES / "paintnet/README.md").read_text(encoding="utf-8")
        guide = (ROOT / "docs/BLEND_REFERENCE.md").read_text(encoding="utf-8")
        two = re.findall(r"`(pdn-[a-z0-9-]+\.png)`", readme)
        three = re.findall(r"`(pdn3-[a-z0-9-]+\.png)`", guide)
        self.assertEqual((len(two), len(three)), (18, 6))
        self.assertCountEqual([job.filename for job in driver.jobs()], two + three)

    def test_layers_match_modes_and_opacities_in_filename(self):
        for name, layers in driver.jobs():
            with self.subTest(name=name):
                self.assertEqual(layers[0], driver.Layer("bottom.png", "Normal", 255))
                sources = ["middle.png", "top.png"] if name.startswith("pdn3-") else ["top.png"]
                self.assertEqual([layer.source for layer in layers[1:]], sources)
                modes = "-".join(layer.mode.lower().replace(" ", "-") for layer in layers[1:])
                self.assertEqual(modes, name.split("-", 1)[1].removesuffix(".png").removesuffix("-o128"))
                for layer in layers[1:]:
                    self.assertEqual(layer.opacity, 128 if "-o128" in name else 255)

    def test_rgba_counts_pixels_including_alpha_and_hidden_rgb(self):
        expected = bytes([255, 0, 8, 0, 1, 2, 3, 4, 0, 0, 0, 0])
        actual = bytes([1, 88, 9, 0, 1, 2, 3, 4, 0, 0, 0, 255])
        self.assertEqual(driver.compare_rgba(expected, expected), (0, 0))
        self.assertEqual(driver.compare_rgba(expected, actual), (2, 255))
        self.assertEqual(driver.compare_rgba(actual[:4], expected[:4]), (1, 254))

    def test_rgba_rejects_truncation(self):
        with self.assertRaises(ValueError):
            driver.compare_rgba(bytes(4), bytes(8))
        with self.assertRaises(ValueError):
            driver.compare_rgba(bytes(3), bytes(3))

    def test_report(self):
        self.assertEqual(
            driver.report([("a.png", 0, 0), ("b.png", 11, 49)]),
            "| File | Mismatching pixels | Largest channel difference |\n"
            "| --- | ---: | ---: |\n"
            "| `a.png` | 0 | 0 |\n"
            "| `b.png` | 11 | 49 |\n",
        )

    def test_all_checks_must_pass_before_any_three_layer_export(self):
        for first in ((1, 7), (0, 0)):
            with self.subTest(first=first), tempfile.TemporaryDirectory() as folder:
                out = Path(folder)
                ui = Mock()
                results = [first] + [(0, 0)] * 17
                with patch.object(driver, "check_png", side_effect=results) as compare:
                    self.assertEqual(driver.run(ui, FIXTURES, out), first[0])
                self.assertEqual(compare.call_count, 18)
                table = (out / "selfcheck.md").read_text(encoding="utf-8")
                self.assertEqual(table.count("| `pdn-"), 18)
                paths = [call.args[1] for call in ui.export.call_args_list]
                self.assertEqual(len(paths), 18 if first[0] else 24)
                for path in paths[:18]:
                    self.assertEqual(path.parent, out / "selfcheck")
                for path in paths[18:]:
                    self.assertEqual(path.parent, out)
                    self.assertTrue(path.name.startswith("pdn3-"))


if __name__ == "__main__":
    unittest.main()
