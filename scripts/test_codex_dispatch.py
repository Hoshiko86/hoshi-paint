from contextlib import redirect_stdout
from datetime import datetime, timedelta, timezone
import io
import json
import os
import unittest
from unittest.mock import patch

import codex_dispatch as d


def issue(number, files, extra_labels=(), title="t"):
    body = "## Why\nx\n\n## Files (only these)\n" + files + "\n\n## Do not touch\n`apps/x.rs`\n"
    names = ["codex-queue", "codex-task", *extra_labels]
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

    def test_brace_lists_reserve_the_folder(self):
        for files in ("`apps/desktop/src/lib.rs`, `{files.rs, documents.rs}`",
                      "`apps/desktop/src/{files.rs, documents.rs}`",
                      "`apps/desktop/src/lib.rs`, `{files.rs,` `documents.rs}`"):
            self.assertIn("apps/desktop/src/", d.issue_files(issue(1, files)["body"]))
        self.assertEqual(d.issue_files(issue(1, "`{files.rs, documents.rs}`")["body"]), {"*"})

    def test_one_unknown_path_blocks_the_whole_issue(self):
        for path in ("unknown/path.rs", "../x.rs", "apps/../x.rs", "missing.rs"):
            candidate = issue(1, f"- `scripts/a.py`\n- `{path}`")
            self.assertEqual(d.choose([candidate], set(), 1), ([], {1: "unparsed files"}))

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


class RaceHoldTests(unittest.TestCase):
    def setUp(self):
        self.race = {"number": 42, "state": "open", "labels": [{"name": "needs-owner"}],
                     "title": "Check main after #39: another PR merged in between"}

    def test_finds_open_race_issue(self):
        self.assertEqual(d.race_hold([issue(1, ""), self.race]), 42)

    def test_ignores_non_blockers(self):
        for change in ({"state": "closed"}, {"labels": []},
                       {"title": "Review Check main after #39"}, {"pull_request": {}}):
            with self.subTest(change=change):
                self.assertIsNone(d.race_hold([self.race | change]))


class StaleRunningTests(unittest.TestCase):
    def test_running_issue_without_run_or_pr_is_stale(self):
        issues = [issue(1, "- `a/b`", ["codex-running"], title="one"),
                  issue(2, "- `a/c`", ["codex-running"], title="two"),
                  issue(3, "- `a/d`", ["codex-running"], title="three"),
                  issue(4, "- `a/e`", title="four")]
        for item in issues:
            item["running_since"] = datetime.now(timezone.utc) - timedelta(hours=4)
        pulls = [{"head": {"ref": "codex/2-two"}}]
        runs = [{"display_title": "one", "head_branch": "codex/3-three"}]
        self.assertEqual([i["number"] for i in d.stale_running(issues, pulls, runs)], [1])


class DispatchTests(unittest.TestCase):
    def setUp(self):
        self.task = issue(1, "`scripts/a.py`")
        self.issues = [self.task]
        self.race_during_fetch = False
        self.now = datetime.now(timezone.utc).isoformat()
        self.events = {1: [self.event(d.QUEUE)], 2: [self.event(d.QUEUE)]}
        self.comments = []
        self.runs = []
        self.fail_post = False
        self.lost_response = False

    def event(self, label, actor="Hoshiko86"):
        return {"event": "labeled", "label": {"name": label},
                "actor": {"login": actor}, "created_at": self.now}

    def reserve(self):
        self.task["labels"] = [{"name": d.TASK}, {"name": d.RUNNING}]
        self.events[1].append(self.event(d.RUNNING, "github-actions[bot]"))

    def api(self, args, token, payload=None):
        path = args[-1] if args[0] == "-X" else args[0].split("?")[0]
        if "ci.yml" in path:
            return {"workflow_runs": []}
        if d.ISSUE_WORKFLOW in path:
            return {"workflow_runs": self.runs if "in_progress" in args[0] else []}
        if path.endswith("/issues"):
            return json.loads(json.dumps(self.issues))
        if path.endswith("/pulls"):
            if self.race_during_fetch:
                self.issues.append(issue(2, "", ["needs-owner"], title="Check main after #39"))
            return []
        if path.endswith("/events"):
            return self.events[int(path.split("/")[-2])]
        if path.endswith("/comments"):
            if not payload:
                return self.comments
            self.assertEqual(token, "owner")
            self.assertTrue(path.endswith("/issues/1/comments"))
            self.assertEqual(json.loads(payload), {"body": d.COMMAND})
            self.assertIn(d.RUNNING, d.labels(self.task))
            self.assertNotIn(d.QUEUE, d.labels(self.task))
            if not self.fail_post:
                self.comments.append({"body": d.COMMAND, "author_association": "OWNER",
                                      "created_at": self.now})
            if self.fail_post or self.lost_response:
                raise RuntimeError("post failed")
            return
        if path.endswith("/labels"):
            label, = json.loads(payload)["labels"]
            self.task["labels"].append({"name": label})
            self.events[1].append(self.event(label, "github-actions[bot]"))
            return
        if args[:2] == ["-X", "DELETE"]:
            self.task["labels"].remove({"name": path.split("/")[-1]})
            return
        self.fail(args)

    def dispatch(self, limit=4):
        env = dict(GITHUB_REPOSITORY="owner/repo", GITHUB_TOKEN="token",
                   OWNER_TOKEN="owner", CODEX_MAX_RUNS=str(limit))
        output = io.StringIO()
        with patch.dict(os.environ, env, clear=True), patch.object(d, "gh", self.api), redirect_stdout(output):
            self.assertEqual(d.main(), 0)
        return output.getvalue()

    def test_race_hold_leaves_queue_untouched(self):
        self.issues.append(issue(2, "", ["needs-owner"], title="Check main after #39"))
        self.assertEqual(self.dispatch(),
                         "Main unverified after a merge race (#2): not starting anything.\n")
        self.assertEqual(d.labels(self.task), {d.QUEUE, d.TASK})
        self.assertFalse(self.comments)

    def test_late_race_hold_blocks_queued_task(self):
        self.race_during_fetch = True
        self.assertIn("Main unverified after a merge race (#2)", self.dispatch())
        self.assertFalse(self.comments)
        self.assertEqual(d.labels(self.task), {d.QUEUE, d.TASK})

    def test_late_race_hold_blocks_recovered_reservation(self):
        self.reserve()
        self.race_during_fetch = True
        self.assertIn("Main unverified after a merge race (#2)", self.dispatch())
        self.assertFalse(self.comments)
        self.assertEqual(d.labels(self.task), {d.RUNNING, d.TASK})

    def test_requires_task_and_latest_trusted_queue_event(self):
        self.task["labels"].remove({"name": d.TASK})
        self.dispatch()
        self.task["labels"].append({"name": d.TASK})
        self.events[1].append(self.event(d.QUEUE, "other"))
        self.assertIn("untrusted", self.dispatch())
        self.assertFalse(self.comments)

    def test_unparsed_files_skip_with_reason(self):
        self.task = issue(1, "`scripts/a.py` and `unknown/path.rs`")
        self.issues = [self.task]
        self.assertIn("#1 waits: unparsed files", self.dispatch())
        self.assertFalse(self.comments)

    def test_failed_post_rolls_back_and_retries_once(self):
        self.fail_post = True
        self.assertIn("post failed", self.dispatch())
        self.assertEqual(d.labels(self.task), {d.QUEUE, d.TASK})
        self.fail_post = False
        self.dispatch()
        self.dispatch()
        self.assertEqual(len(self.comments), 1)

    def test_lost_response_does_not_requeue(self):
        self.lost_response = True
        self.dispatch()
        self.dispatch()
        self.assertEqual(len(self.comments), 1)
        self.assertEqual(d.labels(self.task), {d.RUNNING, d.TASK})

    def test_recovers_before_or_after_queue_removal(self):
        self.reserve()
        self.task["labels"].append({"name": d.QUEUE})
        self.dispatch()
        self.dispatch()
        self.assertEqual(len(self.comments), 1)

    def test_older_command_does_not_suppress_recovery(self):
        self.reserve()
        old = datetime.now(timezone.utc) - timedelta(days=1)
        self.comments.append({"body": d.COMMAND, "author_association": "OWNER",
                              "created_at": old.isoformat()})
        self.dispatch(limit=1)
        self.dispatch(limit=1)
        self.assertEqual(len(self.comments), 2)

    def test_blocked_retry_still_reserves_files_and_capacity(self):
        self.reserve()
        self.task["body"] = issue(1, "`scripts/a.py`, `scripts/b.py`")["body"]
        self.issues.append(issue(2, "`scripts/b.py`"))
        self.issues.append(issue(3, "`scripts/a.py`", [d.RUNNING]))
        self.runs = [{"head_branch": "codex/3-test"}]
        self.assertIn("#2 waits: overlaps scripts/b.py", self.dispatch())
        self.issues[1] = issue(2, "`scripts/c.py`")
        self.dispatch(limit=2)
        self.assertFalse(self.comments)

    def test_unlinked_reservation_expires_after_three_hours(self):
        self.reserve()
        self.dispatch()
        self.events[1][-1]["created_at"] = (datetime.now(timezone.utc) - timedelta(hours=3)).isoformat()
        self.assertIn("stale reservation", self.dispatch())

    def test_renamed_issue_keeps_files_and_slot(self):
        self.reserve()
        self.dispatch()
        self.task["title"] = "renamed"
        self.runs = [{"display_title": "t", "head_branch": "main"}]
        self.issues.append(issue(2, "`scripts/a.py`"))
        self.assertIn("overlaps scripts/a.py", self.dispatch())
        self.runs = []
        self.issues[1] = issue(2, "`scripts/b.py`")
        self.assertIn("0 free slots", self.dispatch(limit=1))
        self.assertEqual(len(self.comments), 1)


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


class MainCiRunsTests(unittest.TestCase):
    def test_fork_pull_requests_named_main_are_ignored(self):
        def run(event, repo, conclusion="success"):
            return {"event": event, "conclusion": conclusion, "head_repository": {"full_name": repo}}
        runs = [run("pull_request", "fork/hoshi-paint"), run("push", "o/r", "cancelled"),
                run("workflow_dispatch", "o/r", "failure"), run("push", "o/r")]
        self.assertEqual(d.main_ci_runs(runs, "o/r"), runs[2:])


class StarvedJobsTests(unittest.TestCase):
    MAC = {"id": 1, "name": "core (macos-latest)", "conclusion": "cancelled"}
    OK = {"id": 2, "name": "ci-ok", "conclusion": "failure"}
    STARVED = ["The job was not acquired by Runner of type hosted even after multiple attempts"]

    def test_starved_job_and_summary_are_rerun(self):
        jobs = [self.MAC, self.OK, {"id": 3, "name": "core (ubuntu-latest)", "conclusion": "success"}]
        self.assertEqual(d.starved_jobs(jobs, {1: self.STARVED}), [self.MAC, self.OK])

    def test_real_failure_is_not_rerun(self):
        real = {"id": 3, "name": "coverage", "conclusion": "failure"}
        self.assertEqual(d.starved_jobs([self.MAC, real, self.OK], {1: self.STARVED, 3: ["exit 1"]}), [])

    def test_cancel_without_annotation_is_not_rerun(self):
        self.assertEqual(d.starved_jobs([self.MAC, self.OK], {}), [])

    def test_summary_alone_needs_its_own_annotation(self):
        self.assertEqual(d.starved_jobs([self.OK], {}), [])
        self.assertEqual(d.starved_jobs([self.OK], {2: self.STARVED}), [self.OK])

    def test_green_run_has_nothing_to_rerun(self):
        self.assertEqual(d.starved_jobs([{"id": 3, "name": "ci-ok", "conclusion": "success"}], {}), [])

    PR = {"number": 7, "head": {"sha": "abc", "ref": "codex/7-x", "repo": {"full_name": "o/r"}}}

    def make_run(self, **extra):
        return {"id": 9, "status": "completed", "conclusion": "failure", "created_at": "2026-12-22T00:00:00Z",
                "run_attempt": 2, "head_branch": "codex/7-x", "head_repository": {"full_name": "o/r"}, **extra}

    def sweep(self, responses, pulls=None):
        calls = []

        def fake(arguments, token, payload=None):
            calls.append(arguments)
            key = arguments[-1] if arguments[0] == "-X" else arguments[0]
            value = responses.get(key)
            if isinstance(value, Exception):
                raise value
            return value

        with patch.object(d, "gh", side_effect=fake), redirect_stdout(io.StringIO()):
            d.requeue_starved("o/r", pulls or [self.PR], "t", dry_run=False)
        return calls

    def responses(self, run=None, head="abc", latest=None):
        run = run or self.make_run()
        return {
            "repos/o/r/actions/workflows/ci.yml/runs?head_sha=abc&per_page=20": {"workflow_runs": [run]},
            "repos/o/r/actions/runs/9/jobs?per_page=100": {"jobs": [self.MAC, self.OK]},
            "repos/o/r/check-runs/1/annotations": [{"message": self.STARVED[0]}],
            "repos/o/r/check-runs/2/annotations": [],
            "repos/o/r/pulls/7": {"head": {"sha": head}},
            "repos/o/r/actions/runs/9": latest or run,
        }

    RERUN = ["-X", "POST", "repos/o/r/actions/runs/9/rerun-failed-jobs"]

    def test_requeue_reruns_finished_starved_runs(self):
        self.assertIn(self.RERUN, self.sweep(self.responses()))
        self.assertIn(self.RERUN, self.sweep(self.responses(self.make_run(conclusion="cancelled"))))

    def test_requeue_skips_running_exhausted_and_foreign_runs(self):
        for run in (self.make_run(status="in_progress", conclusion=None),
                    self.make_run(run_attempt=d.MAX_CI_ATTEMPTS),
                    self.make_run(head_branch="other"),
                    self.make_run(head_repository={"full_name": "fork/r"})):
            self.assertNotIn(self.RERUN, self.sweep(self.responses(run)))

    def test_requeue_skips_fork_prs(self):
        fork = {"number": 7, "head": {"sha": "abc", "ref": "codex/7-x", "repo": {"full_name": "fork/r"}}}
        self.assertEqual(self.sweep(self.responses(), [fork]), [])

    def test_requeue_skips_superseded_runs(self):
        self.assertNotIn(self.RERUN, self.sweep(self.responses(head="def")))
        self.assertNotIn(self.RERUN, self.sweep(self.responses(latest=self.make_run(run_attempt=3))))

    def test_one_failing_pr_does_not_stop_the_sweep(self):
        other = {"number": 8, "head": {"sha": "zzz", "ref": "codex/8-y", "repo": {"full_name": "o/r"}}}
        responses = self.responses()
        responses["repos/o/r/actions/workflows/ci.yml/runs?head_sha=zzz&per_page=20"] = RuntimeError("boom")
        self.assertIn(self.RERUN, self.sweep(responses, [other, self.PR]))


class StarvedMainTests(unittest.TestCase):
    MAC = StarvedJobsTests.MAC
    OK = StarvedJobsTests.OK
    STARVED = StarvedJobsTests.STARVED
    PUSH = "repos/o/r/actions/workflows/ci.yml/runs?branch=main&event=push&per_page=5"
    DISPATCH = "repos/o/r/actions/workflows/ci.yml/runs?branch=main&event=workflow_dispatch&per_page=5"
    RERUN = ["-X", "POST", "repos/o/r/actions/runs/9/rerun-failed-jobs"]

    def make_run(self, **extra):
        return {"id": 9, "status": "completed", "conclusion": "failure", "created_at": "2026-12-23T00:00:00Z",
                "run_attempt": 1, "event": "workflow_dispatch", "head_sha": "abc",
                "head_repository": {"full_name": "o/r"}, **extra}

    def responses(self, runs=None, head="abc", latest=None, annotations=None, pushes=None):
        run = self.make_run()
        return {
            self.DISPATCH: {"workflow_runs": runs if runs is not None else [run]},
            self.PUSH: {"workflow_runs": pushes or []},
            "repos/o/r/actions/runs/9/jobs?per_page=100": {"jobs": [self.MAC, self.OK]},
            "repos/o/r/check-runs/1/annotations": annotations if annotations is not None
            else [{"message": self.STARVED[0]}],
            "repos/o/r/check-runs/2/annotations": [],
            "repos/o/r/commits/main": {"sha": head},
            "repos/o/r/actions/runs/9": latest or run,
        }

    def sweep(self, responses):
        calls = []
        seen = {}

        def fake(arguments, token, payload=None):
            calls.append(arguments)
            key = arguments[-1] if arguments[0] == "-X" else arguments[0]
            value = responses.get(key)
            if isinstance(value, list) and value and isinstance(value[0], dict) and "workflow_runs" in value[0]:
                # A list of successive answers for one URL.
                index = seen.get(key, 0)
                seen[key] = index + 1
                return value[min(index, len(value) - 1)]
            return value

        with patch.object(d, "gh", side_effect=fake), redirect_stdout(io.StringIO()):
            d.requeue_starved_main("o/r", "t", dry_run=False)
        return calls

    def test_reruns_newest_starved_main_run(self):
        self.assertIn(self.RERUN, self.sweep(self.responses()))

    def test_reruns_a_cancelled_main_run(self):
        run = self.make_run(conclusion="cancelled")
        self.assertIn(self.RERUN, self.sweep(self.responses([run], latest=run)))

    def test_skips_real_failures_and_unannotated_cancels(self):
        self.assertNotIn(self.RERUN, self.sweep(self.responses(annotations=[])))

    def test_skips_running_green_exhausted_and_foreign_runs(self):
        for run in (self.make_run(status="in_progress", conclusion=None),
                    self.make_run(conclusion="success"),
                    self.make_run(run_attempt=d.MAX_CI_ATTEMPTS),
                    self.make_run(head_repository={"full_name": "fork/r"})):
            self.assertNotIn(self.RERUN, self.sweep(self.responses([run])))

    def test_queries_push_and_dispatch_events_separately(self):
        calls = self.sweep(self.responses())
        self.assertIn([self.PUSH], calls)
        self.assertIn([self.DISPATCH], calls)

    def test_skips_when_a_newer_run_exists_or_main_moved(self):
        newer = self.make_run(id=10, created_at="2026-12-23T01:00:00Z", status="queued", conclusion=None)
        self.assertNotIn(self.RERUN, self.sweep(self.responses(pushes=[newer])))
        self.assertNotIn(self.RERUN, self.sweep(self.responses(head="def")))
        self.assertNotIn(self.RERUN, self.sweep(self.responses(latest=self.make_run(run_attempt=2))))

    def test_skips_when_a_newer_run_appears_before_the_rerun(self):
        newer = self.make_run(id=10, created_at="2026-12-23T01:00:00Z", status="queued", conclusion=None)
        responses = self.responses()
        responses[self.PUSH] = [{"workflow_runs": []}, {"workflow_runs": [newer]}]
        self.assertNotIn(self.RERUN, self.sweep(responses))


if __name__ == "__main__":
    unittest.main()
