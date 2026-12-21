import unittest

import codex_dispatch as d


def issue(number, files, extra_labels=(), title="t"):
    body = "## Why\nx\n\n## Files (only these)\n" + files + "\n\n## Do not touch\n`apps/x.rs`\n"
    names = ["codex-queue", *extra_labels]
    return {"number": number, "title": title, "body": body,
            "labels": [{"name": n} for n in names]}


class IssueFilesTests(unittest.TestCase):
    def test_full_paths_and_shorthand(self):
        body = issue(1, "- `apps/desktop/src/view_model.rs`, `files.rs` and `documents.rs`\n"
                        "- `crates/hoshi-core/src/rendering.rs`, and `src/rendering/raster.rs`\n"
                        "- `Cargo.lock`")["body"]
        self.assertEqual(d.issue_files(body), {
            "apps/desktop/src/view_model.rs", "apps/desktop/src/files.rs",
            "apps/desktop/src/documents.rs", "crates/hoshi-core/src/rendering.rs",
            "crates/hoshi-core/src/rendering/raster.rs", "Cargo.lock"})

    def test_do_not_touch_and_commands_are_ignored(self):
        body = issue(1, "- `xtask/src/a.rs`\n- run `cargo xtask test lint`")["body"]
        self.assertEqual(d.issue_files(body), {"xtask/src/a.rs"})

    def test_unnamed_files_are_conservative(self):
        body = issue(1, "- the 12 `.slint` files that set font-size\n- some `.toml` file")["body"]
        self.assertEqual(d.issue_files(body), {"apps/desktop/ui/", "*"})

    def test_no_files_section(self):
        self.assertEqual(d.issue_files("## Why\nnothing"), set())


class ChooseTests(unittest.TestCase):
    def test_skips_overlaps_and_respects_slots(self):
        queue = [issue(5, "- `apps/desktop/src/lib.rs`"),
                 issue(6, "- `crates/hoshi-core/src/a.rs`"),
                 issue(7, "- `crates/hoshi-core/src/a.rs`"),
                 issue(8, "- `xtask/src/b.rs`")]
        started, skipped = d.choose(queue, {"apps/desktop/src/lib.rs"}, 2)
        self.assertEqual([i["number"] for i in started], [6, 8])
        self.assertIn("apps/desktop/src/lib.rs", skipped[5])
        self.assertIn(7, skipped)

    def test_folder_and_wildcard_overlap(self):
        self.assertTrue(d.overlaps({"apps/desktop/ui/"}, {"apps/desktop/ui/main-window.slint"}))
        self.assertTrue(d.overlaps({"*"}, {"docs/x.md"}))
        self.assertFalse(d.overlaps({"apps/desktop/ui/a.slint"}, {"apps/desktop/src/a.rs"}))

    def test_no_slots_starts_nothing(self):
        started, _ = d.choose([issue(1, "- `a/b.rs`")], set(), 0)
        self.assertEqual(started, [])


class QueueOrderTests(unittest.TestCase):
    def test_first_label_then_number_and_waiting_labels_skip(self):
        issues = [issue(9, "- `a/b`"), issue(3, "- `a/c`"),
                  issue(12, "- `a/d`", ["codex-queue-first"]),
                  issue(2, "- `a/e`", ["blocked"]), issue(4, "- `a/f`", ["needs-owner"])]
        issues.append({"number": 1, "labels": [], "body": ""})
        self.assertEqual([i["number"] for i in d.queue_order(issues)], [12, 3, 9])


class StaleRunningTests(unittest.TestCase):
    def test_running_issue_without_run_or_pr_is_stale(self):
        issues = [issue(1, "- `a/b`", ["codex-running"], title="one"),
                  issue(2, "- `a/c`", ["codex-running"], title="two"),
                  issue(3, "- `a/d`", ["codex-running"], title="three"),
                  issue(4, "- `a/e`", title="four")]
        pulls = [{"head": {"ref": "codex/2-two"}}]
        runs = [{"display_title": "three"}]
        self.assertEqual([i["number"] for i in d.stale_running(issues, pulls, runs)], [1])


class MainIsRedTests(unittest.TestCase):
    def test_cancelled_runner_is_not_red(self):
        jobs = [{"name": "core (macos-latest)", "conclusion": "cancelled"},
                {"name": "core (ubuntu-latest)", "conclusion": "success"},
                {"name": "ci-ok", "conclusion": "failure"}]
        self.assertFalse(d.main_is_red(jobs))

    def test_real_failure_is_red(self):
        jobs = [{"name": "core (ubuntu-latest)", "conclusion": "failure"},
                {"name": "ci-ok", "conclusion": "failure"}]
        self.assertTrue(d.main_is_red(jobs))


if __name__ == "__main__":
    unittest.main()
