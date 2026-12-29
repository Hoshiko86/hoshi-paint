import datetime as dt
import json
import subprocess
import unittest
from unittest.mock import Mock

import health
import health_backfill
import health_agents
import health_pipeline
import health_schedule

NOW = dt.datetime(2026, 12, 18, 12, tzinfo=dt.timezone.utc)
FLOORS = [
    {"package": "hoshi-core", "path": "crates/hoshi-core/", "floor": 96},
    {"package": "hoshi-desktop", "path": "apps/desktop/", "floor": 82},
]


def comment(body, at="2026-12-18T01:00:00Z", login="Hoshiko86", app=None):
    return {"body": body, "created_at": at, "user": {"login": login},
            "performed_via_github_app": {"slug": app} if app else None}


class CoverageTests(unittest.TestCase):
    def test_floors_match_xtask(self):
        floors = health.parse_floors((health.ROOT / "xtask/src/coverage.rs").read_text())
        self.assertEqual([f["package"] for f in floors],
                         ["hoshi-core", "hoshi-controller", "hoshi-desktop"])
        self.assertTrue(all(50 <= f["floor"] <= 100 for f in floors))

    def test_lcov_sums_lines_per_crate_and_skips_others(self):
        lcov = "\n".join([
            "SF:/home/runner/work/x/x/crates/hoshi-core/src/a.rs", "LF:10", "LH:9", "end_of_record",
            "SF:D:\\a\\x\\apps\\desktop\\src\\b.rs", "LF:20", "LH:15", "end_of_record",
            "SF:/home/runner/work/x/x/xtask/src/main.rs", "LF:50", "LH:0", "end_of_record",
        ])
        result = health.parse_lcov(lcov, FLOORS)
        self.assertEqual([c["percent"] for c in result["crates"]], [90.0, 75.0])
        self.assertEqual(result["percent"], 80.0)


class CountTests(unittest.TestCase):
    def test_counts_every_kind_in_this_repository(self):
        result = health.count_test_types()
        self.assertEqual(len(result["kinds"]), 5)
        self.assertTrue(all(k["count"] > 0 for k in result["kinds"]), result)
        self.assertEqual(result["total"], sum(k["count"] for k in result["kinds"]))

    def test_junit_totals(self):
        xml = '<testsuites name="nextest-run" tests="812" failures="1" errors="0" time="93.5">'
        self.assertEqual(health.junit_totals(xml),
                         {"executed": 812, "failures": 1, "seconds": 93.5})


class MutantsTests(unittest.TestCase):
    def test_score_ignores_unviable_and_baseline(self):
        def mutant(summary, line=1):
            return {"summary": summary, "scenario": {"Mutant": {
                "file": "crates/hoshi-core/src/a.rs", "replacement": "true",
                "function": {"function_name": "f"}, "span": {"start": {"line": line}}}}}
        shard = {"outcomes": [{"summary": "Success", "scenario": "Baseline"},
                              mutant("CaughtMutant"), mutant("CaughtMutant"),
                              mutant("MissedMutant", 7), mutant("Unviable")]}
        result = health.summarize_mutants([shard, {"outcomes": [mutant("Timeout")]}])
        self.assertEqual((result["caught"], result["missed"], result["timeout"],
                          result["unviable"]), (2, 1, 1, 1))
        self.assertEqual(result["score"], 50.0)
        self.assertEqual(result["sample_missed"][0]["line"], 7)


class SpeedTests(unittest.TestCase):
    CPU = "Test CPU"

    def result(self, move, cpu=None, **extra):
        rows = {"move_pixels_400": {"p50": move, "p95": move * 1.1, "samples": 45}, **extra}
        return {"commit": "abcdef123456", "cpus": 4, "cpu_model": cpu or self.CPU, "results": rows}

    def trend(self, nights, latest, cpu=None):
        day = dt.date(2026, 12, 1)
        trend = []
        for i, value in enumerate(nights):
            trend = health.append_speed(trend, self.result(value), day + dt.timedelta(days=i))
        return health.append_speed(trend, self.result(latest, cpu), day + dt.timedelta(days=len(nights)))

    def row(self, summary, key="move_pixels_400"):
        return next(r for r in summary["rows"] if r["key"] == key)

    def test_flags_more_than_a_quarter_slower_on_the_same_cpu(self):
        summary = health.summarize_speed(self.trend([100, 100, 100], 126))
        self.assertEqual(self.row(summary)["median_7d"], 100)
        self.assertTrue(self.row(summary)["slower"])
        self.assertEqual(summary["slower"], 1)

    def test_within_a_quarter_is_not_flagged(self):
        summary = health.summarize_speed(self.trend([100, 100, 100], 124))
        self.assertFalse(self.row(summary)["slower"])
        self.assertEqual(summary["slower"], 0)

    def test_a_different_cpu_model_is_not_compared(self):
        summary = health.summarize_speed(self.trend([100, 100, 100], 200, cpu="Other CPU"))
        self.assertIsNone(self.row(summary)["median_7d"])
        self.assertFalse(self.row(summary)["slower"])

    def test_unknown_cpu_is_never_compared(self):
        day = dt.date(2026, 12, 1)
        trend = []
        for i, value in enumerate([100, 100, 100, 200]):
            trend = health.append_speed(trend, self.result(value, cpu="unknown"), day + dt.timedelta(days=i))
        row = self.row(health.summarize_speed(trend))
        self.assertIsNone(row["median_7d"])
        self.assertFalse(row["slower"])

    def test_threshold_uses_the_unrounded_median(self):
        # 1.25 × 7.604 = 9.505: 9.504 is within it, though the rounded median (7.6) would flag it.
        self.assertFalse(self.row(health.summarize_speed(self.trend([7.604] * 3, 9.504)))["slower"])
        self.assertTrue(self.row(health.summarize_speed(self.trend([7.604] * 3, 9.506)))["slower"])

    def test_sparkline_only_shows_the_same_cpu_model(self):
        day = dt.date(2026, 12, 1)
        trend = health.append_speed([], self.result(100), day)
        trend = health.append_speed(trend, self.result(200, cpu="Other CPU"), day + dt.timedelta(days=1))
        trend = health.append_speed(trend, self.result(100), day + dt.timedelta(days=2))
        series = self.row(health.summarize_speed(trend))["series"]
        self.assertEqual([p["p50"] for p in series], [100, 100])

    def test_needs_three_nights_within_seven_days(self):
        self.assertIsNone(self.row(health.summarize_speed(self.trend([100, 100], 200)))["median_7d"])
        old = self.trend([100, 100, 100], 100)
        # Nights older than 7 days before the latest drop out of the median.
        late = health.append_speed(old, self.result(200), dt.date(2026, 12, 20))
        self.assertIsNone(self.row(health.summarize_speed(late))["median_7d"])

    def test_same_day_rerun_replaces_and_old_nights_are_trimmed(self):
        day = dt.date(2026, 12, 1)
        trend = health.append_speed([], self.result(100), day)
        trend = health.append_speed(trend, self.result(90), day)
        self.assertEqual([p["p50"]["move_pixels_400"] for p in trend], [90])
        later = health.append_speed(trend, self.result(80), day + dt.timedelta(days=health.SPEED_KEEP_DAYS))
        self.assertEqual([p["date"] for p in later], [(day + dt.timedelta(days=90)).isoformat()])
        self.assertEqual(later[0]["commit"], "abcdef1")

    def test_missing_and_unknown_workloads_do_not_crash(self):
        trend = self.trend([100, 100, 100], 100)
        trend[-1]["p50"] = {"wand_click": 25, "new_workload": 3}
        summary = health.summarize_speed(trend)
        self.assertEqual([r["key"] for r in summary["rows"]], ["wand_click"])
        self.assertIsNone(summary["rows"][0]["median_7d"])

    def test_dashboard_renders_the_speed_card(self):
        speed = health.summarize_speed(self.trend([100, 100, 100], 130))
        script = health.DASHBOARD.read_text().split("<script>")[1].split("</script>")[0]
        fixture = """
const panels = {}, tiles = {};
const document = { querySelector: s => s === "#panels" ? panels : s === "#tiles" ? tiles : {}, addEventListener() {} };
const speed = JSON.parse(require("fs").readFileSync(0, "utf8"));
const metrics = new Proxy({speed}, {get: (obj, k) => obj[k] || {ok:false, error:"absent"}});
const fetch = async url => ({json: () => url === "health.json" ? {metrics} : []});
setImmediate(() => console.log((tiles.innerHTML || "") + panels.innerHTML));
"""
        html = subprocess.check_output(["node", "-e", fixture + script], text=True, input=json.dumps(speed))
        self.assertEqual(html.count("<h3>Tool speed</h3>"), 1)
        self.assertIn("Move Selected Pixels, 400×400, per step", html)
        self.assertIn("1 slower", html)
        self.assertIn("130 ms", html)

    def test_no_runs_yet_is_reported(self):
        with self.assertRaises(RuntimeError):
            health.summarize_speed([])

    def test_speed_command_appends_to_the_site(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as tmp:
            out, result = Path(tmp) / "site", Path(tmp) / "result.json"
            result.write_text(json.dumps(self.result(120, wand_click={"p50": 25, "p95": 26, "samples": 5})))
            self.assertEqual(health.main(["speed", "--out", str(out), str(result)]), 0)
            trend = json.loads((out / "speed.json").read_text())
            self.assertEqual(trend[-1]["p50"], {"move_pixels_400": 120, "wand_click": 25})
            self.assertEqual(health.collect_speed(out)["rows"][0]["key"], "move_pixels_400")


class ParityTests(unittest.TestCase):
    def test_counts_rows_by_area_and_skips_summary(self):
        markdown = "\n".join([
            "As of **2026-12-08**.", "## Tools", "| Feature | PDN | Status | Notes |",
            "| --- | --- | --- | --- |", "| A | x | ✅ | |", "| B | x | 🟡 | |",
            "### Sub", "| C | x | ❌ Roadmap 0.2 | |", "## Hoshi-only extras", "| D | x | ✅ | |",
            "## Summary", "| Tools | 1 | 1 | 0 | 1 | 3 |",
        ])
        result = health.parse_parity(markdown)
        self.assertEqual((result["done"], result["partial"], result["missing"], result["rows"]),
                         (1, 1, 1, 3))
        self.assertEqual(result["percent"], 50.0)
        self.assertEqual(result["as_of"], "2026-12-08")

    def test_real_inventory_parses(self):
        result = health.collect_parity()
        self.assertGreater(result["rows"], 100)


class IssueTests(unittest.TestCase):
    def test_story_counts_questions_and_cycle_from_first_start(self):
        issue = {"number": 7, "title": "T", "html_url": "u", "state_reason": "completed",
                 "closed_at": "2026-12-18T05:00:00Z"}
        comments = [
            comment("/codex-implement codex/7-x", "2026-12-18T02:00:00Z"),
            comment("May I add tests/settings.rs?", "2026-12-18T02:10:00Z", app=health.CONNECTOR),
            comment("❓ **Codex** stopped with a scope question", login="github-actions[bot]"),
            comment("**Architect: approved.**", "2026-12-18T02:20:00Z", app="claude"),
        ]
        timeline = [
            {"event": "cross-referenced", "source": {"issue": {
                "pull_request": {"url": "p"}, "created_at": "2026-12-18T01:00:00Z"}}},
            {"event": "labeled", "label": {"name": "needs-owner"}},
        ]
        story = health.issue_story(issue, comments, timeline)
        self.assertEqual(story["questions"], 2)
        self.assertEqual(story["owner_pings"], 1)
        self.assertEqual(story["cycle_hours"], 4.0)

    def test_not_planned_has_no_cycle_time(self):
        issue = {"number": 8, "title": "T", "html_url": "u", "state_reason": "not_planned",
                 "closed_at": "2026-12-18T05:00:00Z"}
        story = health.issue_story(issue, [comment("/codex-implement")], [])
        self.assertIsNone(story["cycle_hours"])

    def test_summary(self):
        stories = [
            {"number": 1, "title": "a", "url": "", "questions": 0, "owner_pings": 0,
             "started": "x", "closed": "2026-12-17T00:00:00+00:00", "cycle_hours": 2.0},
            {"number": 2, "title": "b", "url": "", "questions": 3, "owner_pings": 1,
             "started": "x", "closed": "2026-12-17T00:00:00+00:00", "cycle_hours": 10.0},
            {"number": 3, "title": "c", "url": "", "questions": 0, "owner_pings": 0,
             "started": "2026-12-18T00:00:00+00:00", "closed": None, "cycle_hours": None},
            {"number": 4, "title": "never started", "url": "", "questions": 0,
             "owner_pings": 0, "started": None, "closed": None, "cycle_hours": None},
        ]
        result = health.summarize_issues(stories, NOW)
        self.assertEqual(result["quality"]["issues"], 3)
        self.assertEqual(result["quality"]["percent_clean"], 66.7)
        self.assertEqual(result["cycle"]["median_hours"], 6.0)
        self.assertEqual([s["number"] for s in result["cycle"]["in_progress"]], [3])


class CiAndReviewTests(unittest.TestCase):
    def test_rerun_classes(self):
        self.assertEqual(health.classify_rerun("failure", "success"), "flaky")
        self.assertEqual(health.classify_rerun("cancelled", "success"), "infra")
        self.assertIsNone(health.classify_rerun("failure", "failure"))

    def test_attempt_causes(self):
        starved = {"name": "core (macos-latest)", "conclusion": "cancelled", "steps": []}
        green = {"name": "core (ubuntu-latest)", "conclusion": "success", "steps": []}
        gate = {"name": "ci-ok", "conclusion": "failure",
                "steps": [{"name": "Run echo", "conclusion": "failure"}]}
        self.assertEqual(health.classify_attempt([starved, green, gate]),
                         {"kind": "runner", "platforms": ["macOS"]})
        apt = {"name": "core (ubuntu-latest)", "conclusion": "failure",
               "steps": [{"name": "Linux desktop prerequisites", "conclusion": "failure"}]}
        self.assertEqual(health.classify_attempt([apt, starved, gate])["kind"], "infra")
        smoke = {"name": "core (macos-latest)", "conclusion": "failure", "html_url": "u",
                 "steps": [{"name": "Set up job", "conclusion": "success"},
                           {"name": "Native desktop smoke suite", "conclusion": "failure"}]}
        result = health.classify_attempt([smoke, apt, gate])
        self.assertEqual(result["kind"], "flaky")
        self.assertEqual(result["tests"], [{"job": "core (macos-latest)",
                                            "step": "Native desktop smoke suite", "url": "u"}])
        midrun = {"name": "coverage", "conclusion": "cancelled",
                  "steps": [{"name": "Set up job", "conclusion": "success"},
                            {"name": "Build", "conclusion": "cancelled"}]}
        self.assertEqual(health.classify_attempt([midrun])["kind"], "infra")
        self.assertEqual(health.classify_attempt([gate])["kind"], "infra")

    def test_reruns_split_by_cause(self):
        def run(kind, **extra):
            return {"run_attempt": 2, "rerun_kind": kind, "html_url": "u", "head_branch": "b",
                    "created_at": "2026-12-22T00:00:00Z", **extra}
        runs = [run("flaky", rerun_tests=[{"job": "coverage", "step": "x", "url": "j"}]),
                run("runner", rerun_platforms=["macOS"], rerun_delay_minutes=30.0),
                run("runner", rerun_platforms=["macOS"], rerun_delay_minutes=45.5),
                run("infra"), {"run_attempt": 1}] + [{"run_attempt": 1}] * 5
        result = health.summarize_reruns(runs)
        self.assertEqual((result["count"], result["percent"]), (1, 10.0))
        self.assertEqual(result["runner"]["count"], 2)
        self.assertEqual(result["runner"]["percent"], 20.0)
        self.assertEqual(result["runner"]["by_platform"],
                         [{"platform": "macOS", "count": 2, "delay_minutes": 75.5}])
        self.assertEqual(result["infra"], {"count": 1, "percent": 10.0})
        self.assertEqual(result["infra_reruns"], 3)
        self.assertEqual(result["recent"][0]["tests"][0]["job"], "coverage")

    def test_rerun_delay(self):
        detail = health.rerun_detail([{"name": "core (macos-latest)", "conclusion": "cancelled",
                                       "steps": []}],
                                     {"updated_at": "2026-12-22T01:00:00Z"},
                                     {"updated_at": "2026-12-22T01:40:00Z"})
        self.assertEqual(detail["rerun_kind"], "runner")
        self.assertEqual(detail["rerun_delay_minutes"], 40.0)

    def test_setup_steps_vs_tests_named_cache(self):
        for name in ("Run Swatinem/rust-cache@v2", "Cache cargo", "Restore cache",
                     "Linux desktop prerequisites", "Set up job"):
            self.assertTrue(health.SETUP_STEP.search(name), name)
        for name in ("Run cargo test composite_cache", "Native desktop smoke suite"):
            self.assertFalse(health.SETUP_STEP.search(name), name)

    def test_main_red_without_runner_is_not_counted(self):
        main = [{"conclusion": "failure", "red_kind": "runner"},
                {"conclusion": "failure", "red_kind": "flaky"},
                {"conclusion": "success"}, {"conclusion": "success"}, {"conclusion": "success"},
                {"conclusion": "cancelled"}]
        result = health.summarize_main(main)
        self.assertEqual((result["green"], result["red"], result["red_no_runner"],
                          result["cancelled"]), (3, 1, 1, 1))
        self.assertEqual(result["percent"], 75.0)
        self.assertEqual(result["percent_with_no_runner"], 60.0)
        self.assertEqual(result["last"], "failure")

    def test_merges_landing_together_and_breaks(self):
        def commit(sha, when):
            return {"sha": sha, "commit": {"committer": {"date": when}}}
        commits = [commit("m1", "2026-12-20T10:00:00Z"), commit("m2", "2026-12-20T10:05:00Z"),
                   commit("m3", "2026-12-20T10:06:00Z"), commit("m4", "2026-12-20T11:00:00Z")]
        def pull(number, sha, head):
            return {"number": number, "title": f"PR {number}", "merged_at": "2026-12-20T10:00:00Z",
                    "merge_commit_sha": sha, "head": {"sha": head}}
        pulls = [pull(1, "m2", "h1"), pull(2, "m3", "h2"), pull(3, "m4", "h3"), pull(4, "gone", "h4")]
        runs = [  # h2's CI started before m2 landed: m3 landed on a main it never saw
            {"head_sha": "h1", "head_branch": "a", "conclusion": "success", "run_started_at": "2026-12-20T10:01:00Z"},
            {"head_sha": "h2", "head_branch": "b", "conclusion": "success", "run_started_at": "2026-12-20T10:02:00Z"},
            {"head_sha": "h3", "head_branch": "c", "conclusion": "success", "run_started_at": "2026-12-20T10:30:00Z"}]
        verdicts = {"m1": "green", "m2": "cancelled", "m3": "red-test", "m4": "red-test"}
        result = health.summarize_merge_overlap(pulls, commits, runs, verdicts)
        self.assertEqual((result["merges"], result["unseen"], result["percent"]), (3, 1, 33.3))
        self.assertEqual(result["breaks"], 1)  # m4 continues the same red streak
        self.assertEqual(result["recent"][0]["sha"], "m3")
        self.assertEqual([m["number"] for m in result["recent"][0]["merges"]], [2])
        # A red after green with only clean merges in between is not a break.
        self.assertEqual(health.summarize_merge_overlap(
            pulls, commits, runs, {"m3": "green", "m4": "red-test"})["breaks"], 0)

    def test_main_verdicts(self):
        gh = Mock(spec=health.GitHub)
        gh.get.return_value = {"jobs": [{"name": "core (macos-latest)", "conclusion": "cancelled", "steps": []}]}
        runs = [{"head_branch": "main", "event": "push", "head_sha": "a", "conclusion": "failure", "id": 1},
                {"head_branch": "main", "event": "workflow_dispatch", "head_sha": "a", "conclusion": "success", "id": 2},
                {"head_branch": "main", "event": "workflow_dispatch", "head_sha": "b", "conclusion": "failure", "id": 3},
                {"head_branch": "main", "event": "push", "head_sha": "c", "conclusion": "failure", "id": 4,
                 "red_kind": "flaky"},
                {"head_branch": "main", "event": "push", "head_sha": "d", "conclusion": "cancelled", "id": 5}]
        self.assertEqual(health.main_verdicts(gh, runs),
                         {"a": "green", "b": "red-other", "c": "red-test", "d": "cancelled"})

    def test_platform_names(self):
        self.assertEqual(health.job_platform("core (macos-latest)"), "macOS")
        self.assertEqual(health.job_platform("coverage"), "coverage")

    def test_verdicts_are_bot_only_and_ordered(self):
        comments = [
            comment("**Verdict:** Ready\n\nok", "2026-12-18T03:00:00Z", login="github-actions[bot]"),
            comment("**Verdict:** Needs fixes", "2026-12-18T02:00:00Z", login="github-actions[bot]"),
            comment("**Verdict:** Ready", "2026-12-18T01:00:00Z"),
        ]
        self.assertEqual([v for _, v in health.verdicts(comments)], ["Needs fixes", "Ready"])


class AuditorTests(unittest.TestCase):
    url = "https://github.com/example/repo/pull/12#issuecomment-1"

    def marker(self, number, kind, **data):
        body = f"<!-- second-opinion-{kind} {json.dumps(data)} -->\nComment"
        return dict(comment(body, login="github-actions[bot]"), id=number, html_url=self.url[:-1] + str(number))

    def collect(self, comments, issues=()):
        gh = Mock(spec=health.GitHub)
        gh.pages.side_effect = [comments, issues]
        return health.guarded("auditor", health.collect_auditor, gh, NOW)

    def test_window_results_and_tokens(self):
        old = self.marker(1, "audit", result="evaluated")
        old["created_at"] = "2026-09-19T11:59:59Z"
        manual = self.marker(3, "audit", result="not_evaluated")
        manual["html_url"] = "https://github.com/example/repo/issues/3"
        metric = self.collect([old, self.marker(2, "audit", result="evaluated", tokens=42),
                               comment("<!-- second-opinion-audit {bad} -->", login="github-actions[bot]"),
                               comment("<!-- second-opinion-dispositions [] -->", login="github-actions[bot]")], [manual])
        self.assertEqual((metric["evaluated"], metric["not_evaluated"]), (1, 1))
        self.assertEqual([a["tokens"] for a in metric["audits"]], [42, None])

    def test_first_novelty_and_latest_disposition_per_finding(self):
        first = [
            dict(id="A", severity="high", disposition="accepted", novelty="new_valid"),
            dict(id="B", severity="medium", disposition="deferred", novelty="new_invalid"),
            dict(id="C", severity="low", disposition="deferred", issue=7, novelty="already_known"),
            dict(id="D", severity="low", disposition="declined", novelty="unclear"),
        ]
        update = dict(first[0], disposition="resolved", novelty="unclear")
        metric = self.collect([
            self.marker(1, "audit", result="evaluated"),
            self.marker(3, "dispositions", audit=self.url, findings=[update]),
            self.marker(2, "dispositions", audit=self.url, findings=first),
        ])
        self.assertEqual(metric["severity"], dict(high=1, medium=1, low=2))
        self.assertEqual(metric["dispositions"], dict(accepted=0, resolved=1, declined=1, deferred=2))
        self.assertEqual(metric["deferred_unfiled"], 1)
        self.assertEqual(metric["novelty"], dict(new_valid=1, new_invalid=1, already_known=1, unclear=1))
        self.assertEqual(metric["new_valid"], [{"id": "A", "audit": self.url}])

    def test_owner_decision_deferral_is_not_unfiled(self):
        findings = [dict(id="A", severity="high", disposition="deferred", owner=True, novelty="new_valid"),
                    dict(id="B", severity="low", disposition="deferred", novelty="new_valid")]
        metric = self.collect([self.marker(1, "audit", result="evaluated"),
                               self.marker(2, "dispositions", audit=self.url, findings=findings)])
        self.assertEqual(metric["dispositions"]["deferred"], 2)
        self.assertEqual(metric["deferred_unfiled"], 1)
        self.assertEqual(metric["owner_held"], 1)
        self.assertEqual([f["owner"] for f in metric["findings"]], [True, False])

    def test_findings_list_has_titles_summaries_and_outcomes(self):
        gh = Mock(spec=health.GitHub)
        gh.get.return_value = {"title": "[PASTE-3] Paste into New Layer"}
        audit = self.marker(1, "audit", result="evaluated")
        long = "word " * 80
        answers = self.marker(2, "dispositions", audit=self.url, findings=[
            dict(id="F1", severity="low", disposition="accepted", novelty="new_valid", summary="Low one."),
            dict(id="F2", severity="high", disposition="deferred", issue=9, novelty="new_valid", summary=long)])
        gh.pages.side_effect = [[audit, answers], []]
        metric = health.guarded("auditor", health.collect_auditor, gh, NOW)
        self.assertEqual([f["id"] for f in metric["findings"]], ["F2", "F1"])  # high first
        high = metric["findings"][0]
        self.assertEqual((high["number"], high["title"], high["issue"], high["disposition"]),
                         (12, "[PASTE-3] Paste into New Layer", 9, "deferred"))
        self.assertTrue(high["summary"].endswith("…") and len(high["summary"]) <= 221)
        self.assertEqual(metric["audits"][0]["findings"], 2)
        self.assertEqual(metric["audits"][0]["title"], "[PASTE-3] Paste into New Layer")
        gh.get.assert_called_once()

    def test_only_workflow_or_owner_can_update_an_audit(self):
        finding = dict(id="A", severity="medium", disposition="deferred", novelty="unclear")
        filed = self.marker(3, "dispositions", audit=self.url, findings=[dict(finding, issue=7)])
        filed.update(user={"login": "Hoshiko86"}, author_association="OWNER")
        forged = self.marker(4, "dispositions", audit=self.url, findings=[finding])
        forged.update(user={"login": "visitor"}, author_association="NONE")
        metric = self.collect([self.marker(1, "audit", result="evaluated"),
                               self.marker(2, "dispositions", audit=self.url, findings=[finding]),
                               filed, forged])
        self.assertEqual(metric["dispositions"]["deferred"], 1)
        self.assertEqual(metric["deferred_unfiled"], 0)

    def test_dashboard_renders_audit_markers(self):
        metric = self.collect([
            self.marker(1, "audit", commit="abc", result="evaluated", tokens=42),
            self.marker(2, "dispositions", audit=self.url, findings=[
                dict(id="A<1>", severity="high", disposition="accepted", novelty="new_valid")]),
            self.marker(3, "audit", commit="abc", result="not_evaluated"),
        ])
        script = health.DASHBOARD.read_text().split("<script>")[1].split("</script>")[0]
        # Run the page with fixture fetch responses and capture the rendered details.
        fixture = """
const panels = {};
const document = { querySelector: s => s === "#panels" ? panels : {}, addEventListener() {} };
const auditor = JSON.parse(require("fs").readFileSync(0, "utf8"));
const metrics = new Proxy({auditor}, {get: (obj, k) => obj[k] || {ok:false, error:"absent"}});
const fetch = async url => ({json: () => url === "health.json" ? {metrics} : []});
setImmediate(() => console.log(panels.innerHTML));
"""
        html = subprocess.check_output(["node", "-e", fixture + script], text=True, input=json.dumps(metric))
        self.assertEqual(html.count("Independent auditor"), 1)
        self.assertIn("1 PR audited in 90 days, 1 not evaluated. 1 finding:", html)
        self.assertIn("Architect's own view", html)
        self.assertIn("Finding A&lt;1&gt;", html)  # escaped, with no summary to show
        self.assertIn("Accepted, fixed in the PR", html)
        self.assertIn("1 finding · 42 tokens", html)
        self.assertIn("Not evaluated", html)
        self.assertNotIn("pager-nav", html)  # one page: no buttons


class DependencyAndSpendTests(unittest.TestCase):
    def test_cargo_update_lines(self):
        stderr = ("    Updating crates.io index\n     Locking 2 packages\n"
                  "    Updating zerocopy v0.8.65 -> v0.8.66\n"
                  "   Unchanged zbus v5.19.0 (available: v6.7.0)\n")
        self.assertEqual(health.parse_cargo_update(stderr), {
            "updates": ["zerocopy v0.8.65 -> v0.8.66"],
            "behind": ["zbus v5.19.0 (available: v6.7.0)"]})

    def test_daily_costs(self):
        buckets = [{"start_time": 1797552000, "results": [
            {"amount": {"value": 1.234}}, {"amount": {"value": "0.5"}}]}]
        self.assertEqual(health.daily_costs(buckets), [{"date": "2026-12-18", "usd": 1.73}])


class HistoryTests(unittest.TestCase):
    def test_one_point_per_day(self):
        history = [{"date": "2026-12-17", "coverage": 1}, {"date": "2026-12-18", "coverage": 2}]
        merged = health.merge_history(history, {"date": "2026-12-18", "coverage": 3})
        self.assertEqual([h["coverage"] for h in merged], [1, 3])

    def test_headline_tolerates_failed_metrics(self):
        report = {"generated": "2026-12-18T00:00:00+00:00",
                  "metrics": {"coverage": {"ok": False, "error": "x"},
                              "parity": {"percent": 31.6}}}
        point = health.headline(report)
        self.assertIsNone(point["coverage"])
        self.assertEqual(point["parity"], 31.6)


class TrafficTests(unittest.TestCase):
    def test_archive_keeps_days_github_forgot(self):
        archive = {"days": [{"date": "2026-11-01", "views": 4, "views_unique": 2}]}
        views = {"views": [{"timestamp": "2026-12-01T00:00:00Z", "count": 3, "uniques": 1}]}
        clones = {"clones": [{"timestamp": "2026-12-01T00:00:00Z", "count": 9, "uniques": 5}]}
        merged = health.merge_traffic(archive, views, clones)["days"]
        self.assertEqual([d["date"] for d in merged], ["2026-11-01", "2026-12-01"])
        self.assertEqual(merged[1], {"date": "2026-12-01", "views": 3, "views_unique": 1,
                                     "clones": 9, "clones_unique": 5})


class BackfillTests(unittest.TestCase):
    def test_fill_history_keeps_measured_values(self):
        history = [{"date": "2026-12-17", "coverage": 97.1, "parity": None}]
        points = [{"date": "2026-12-16", "parity": 30.0},
                  {"date": "2026-12-17", "coverage": None, "parity": 31.0}]
        merged = health.fill_history(history, points)
        self.assertEqual([p["date"] for p in merged], ["2026-12-16", "2026-12-17"])
        self.assertEqual(merged[1], {"date": "2026-12-17", "coverage": 97.1, "parity": 31.0})

    def test_issues_as_of_reopens_later_closes(self):
        stories = [
            {"number": 1, "title": "", "url": "", "questions": 1, "owner_pings": 0,
             "started": "2026-12-10T00:00:00+00:00", "closed": "2026-12-12T00:00:00+00:00",
             "cycle_hours": 48.0},
            {"number": 2, "title": "", "url": "", "questions": 0, "owner_pings": 0,
             "started": "2026-12-15T00:00:00+00:00", "closed": None, "cycle_hours": None},
        ]
        when = dt.datetime(2026, 12, 11, 23, 59, tzinfo=dt.timezone.utc)
        result = health_backfill.issues_as_of(stories, when)
        self.assertEqual(result["quality"]["issues"], 1)
        self.assertIsNone(result["cycle"]["median_hours"])
        self.assertEqual([s["number"] for s in result["cycle"]["in_progress"]], [1])

    def test_ci_and_first_pass_as_of(self):
        when = dt.datetime(2026, 12, 10, 23, 59, tzinfo=dt.timezone.utc)
        runs = [
            {"created_at": "2026-12-10T01:00:00Z", "head_branch": "main", "event": "push",
             "conclusion": "success", "rerun_kind": "flaky"},
            {"created_at": "2026-12-09T01:00:00Z", "head_branch": "main", "event": "push",
             "conclusion": "failure", "rerun_kind": "runner"},
            {"created_at": "2026-12-11T01:00:00Z", "head_branch": "main", "event": "push",
             "conclusion": "failure"},
        ]
        self.assertEqual(health_backfill.ci_as_of(runs, when),
                         {"flaky_percent": 50.0, "runner_wait_percent": 50.0,
                          "main_green": 50.0})
        early = dt.datetime(2026, 12, 10, 1, tzinfo=dt.timezone.utc)
        late = dt.datetime(2026, 12, 12, 1, tzinfo=dt.timezone.utc)
        pulls = [{"created_at": "2026-12-09T00:00:00Z", "verdicts": [(early, "Needs fixes")]},
                 {"created_at": "2026-12-09T00:00:00Z", "verdicts": [(late, "Ready")]}]
        self.assertEqual(health_backfill.first_pass_as_of(pulls, when), 0.0)


class AgentsTests(unittest.TestCase):
    def test_phase_from_running_jobs(self):
        self.assertEqual(health_agents.phase_for("Claude and Codex (issues)", ["implement / implement"])[0], "coding")
        self.assertEqual(health_agents.phase_for("Claude and Codex (issues)", ["answer"])[0], "answering")
        self.assertEqual(health_agents.phase_for("Claude (architect and reviewer)", ["round1"])[0], "fixing")
        self.assertEqual(health_agents.phase_for("Claude (architect and reviewer)", ["review"])[0], "review")
        self.assertIsNone(health_agents.phase_for("CodeQL weekly", []))

    def rows(self, comments, runs=(), pull=None, issue_extra=None):
        issue = {"number": 7, "title": "Seven", "html_url": "i7", "labels": [], "closed_at": None,
                 **(issue_extra or {})}
        def c(body, at, login="Hoshiko86", app=None, number=7):
            return {**comment(body, at, login, app), "issue_url": f"https://api/issues/{number}"}
        built = [c(*args) for args in comments]
        return health_agents.build_rows([issue], [pull] if pull else [], built, list(runs), NOW)

    def test_not_started_issue_is_skipped(self):
        self.assertEqual(self.rows([]), [])

    def test_running_codex_and_question_counts(self):
        runs = [{"name": "Claude and Codex (issues)", "display_title": "Seven", "pull_requests": [],
                 "job_names": ["implement / implement"], "html_url": "run1",
                 "run_started_at": "2026-12-18T11:00:00Z"}]
        rows = self.rows([("/codex-implement codex/7-x", "2026-12-18T10:00:00Z"),
                          ("❓ **Codex** stopped with a scope question", "2026-12-18T10:30:00Z",
                           "github-actions[bot]"),
                          ("**Architect: approved.**", "2026-12-18T10:31:00Z", "github-actions[bot]")],
                         runs)
        row = rows[0]
        self.assertEqual((row["phase"], row["questions"], row["answers"], row["link"]),
                         ("coding", 1, 1, "run1"))
        self.assertTrue(row["agent"])
        self.assertEqual(row["started"], "2026-12-18T10:00:00+00:00")

    def test_unanswered_question_without_a_run(self):
        rows = self.rows([("/codex-implement", "2026-12-18T10:00:00Z"),
                          ("May I add a file?", "2026-12-18T10:30:00Z", "Hoshiko86", health.CONNECTOR)])
        self.assertEqual(rows[0]["phase"], "question")

    def test_pr_fix_rounds_and_merge(self):
        pull = {"number": 9, "title": "PR", "html_url": "p9", "labels": [],
                "head": {"ref": "codex/7-x"}, "created_at": "2026-12-18T09:00:00Z",
                "merged_at": "2026-12-18T11:00:00Z"}
        comments = [("**Verdict:** Needs fixes", "2026-12-18T10:00:00Z", "github-actions[bot]", None, 9),
                    ("**Verdict:** Ready", "2026-12-18T10:30:00Z", "github-actions[bot]", None, 9)]
        row = self.rows(comments, pull=pull)[0]
        self.assertEqual((row["phase"], row["fix_rounds"], row["pr"]), ("merged", 1, 9))
        self.assertEqual(row["finished"], "2026-12-18T11:00:00+00:00")

    def test_manual_fix_after_audit_counts_and_audit_summary(self):
        pull = {"number": 9, "title": "PR", "html_url": "p9", "labels": [],
                "head": {"ref": "codex/7-x"}, "created_at": "2026-12-18T09:30:00Z", "merged_at": None}
        audit = ('<!-- second-opinion-audit {"provider":"openai"} -->\n**Independent audit (advisory)**\n'
                 "**F1 (high)** a\n**F2 (medium)** b\n**F3 (medium)** c\n")
        disp = '<!-- second-opinion-dispositions {"accepted":2,"resolved":0,"declined":0,"deferred":1} -->'
        comments = [("/codex-implement", "2026-12-18T09:00:00Z"),
                    ("**Verdict:** Ready", "2026-12-18T09:40:00Z", "github-actions[bot]", None, 9),
                    (audit, "2026-12-18T09:41:00Z", "github-actions[bot]", None, 9),
                    (disp, "2026-12-18T09:42:00Z", "github-actions[bot]", None, 9),
                    ("/codex-fix Fix the two accepted findings", "2026-12-18T11:00:00Z", "Hoshiko86", None, 9),
                    ("✅ **Codex** pushed abc; CI started.", "2026-12-18T11:20:00Z", "github-actions[bot]", None, 9)]
        history = [  # overlapping runs count once; unrelated runs don't count
            {"name": "Claude and Codex (issues)", "display_title": "Seven", "pull_requests": [],
             "status": "completed", "run_started_at": "2026-12-18T09:00:00Z", "updated_at": "2026-12-18T09:30:00Z"},
            {"name": "Desktop canvas and core", "display_title": "PR", "pull_requests": [{"number": 9}],
             "status": "completed", "run_started_at": "2026-12-18T09:20:00Z", "updated_at": "2026-12-18T09:50:00Z"},
            {"name": "Codex (PR fixes)", "display_title": "x", "pull_requests": [{"number": 9}],
             "status": "completed", "run_started_at": "2026-12-18T11:00:00Z", "updated_at": "2026-12-18T11:20:00Z"},
            {"name": "Desktop canvas and core", "display_title": "Other", "pull_requests": [{"number": 99}],
             "status": "completed", "run_started_at": "2026-12-18T10:00:00Z", "updated_at": "2026-12-18T11:00:00Z"},
        ]
        issue = {"number": 7, "title": "Seven", "html_url": "i7", "labels": [], "closed_at": None}
        built = [{**comment(b, at, *rest[:2]), "issue_url": f"https://api/issues/{rest[2] if len(rest) > 2 else 7}"}
                 for b, at, *rest in comments]
        row = health_agents.build_rows([issue], [pull], built, [], NOW, history)[0]
        self.assertEqual((row["fix_rounds"], row["questions"]), (1, 0))
        self.assertEqual({k: v for k, v in row["audit"].items() if k != "answered_at"},
                         {"audits": 1, "findings": 3, "accepted": 2, "resolved": 0,
                          "declined": 0, "deferred": 1})
        self.assertEqual(row["phase"], "review")  # the fix ran after the answers
        pending = health_agents.build_rows([issue], [pull], built[:4], [], NOW, history)[0]
        self.assertEqual(pending["phase"], "auditfix")
        bot = "github-actions[bot]"
        request = ('<!-- audit-fix-request {"commit": "abc", "findings": ["F1"]} -->\nFixing.',
                   "2026-12-18T11:30:00Z", bot, None, 9)
        resolved = ('**Re-check (round 1/3):** Ready\n<!-- audit-fix-resolved {"commit": "def"} -->',
                    "2026-12-18T11:50:00Z", bot, None, 9)
        def mk(b, at, login, _app, num):
            return {**comment(b, at, login), "issue_url": f"https://api/issues/{num}"}
        open_rows = health_agents.build_rows([issue], [pull], built + [mk(*request)], [], NOW, history)
        self.assertEqual(open_rows[0]["phase"], "auditfix")  # a fix ran, but no resolved marker yet
        done = health_agents.build_rows([issue], [pull], built + [mk(*request), mk(*resolved)],
                                        [], NOW, history)
        self.assertNotEqual(done[0]["phase"], "auditfix")
        self.assertEqual(row["active_seconds"], 70 * 60)  # 09:00-09:50 and 11:00-11:20
        self.assertGreater(row["elapsed_seconds"], row["active_seconds"])

    def test_old_finished_work_drops_off(self):
        rows = self.rows([("/codex-implement", "2026-12-10T10:00:00Z")],
                         issue_extra={"closed_at": "2026-12-11T10:00:00Z"})
        self.assertEqual(rows, [])


if __name__ == "__main__":
    unittest.main()


class ThroughputTests(unittest.TestCase):
    def pull(self, branch, merged):
        return {"head": {"ref": branch}, "merged_at": merged}

    def test_author_by_branch(self):
        self.assertEqual(health.pr_author("codex/12-x"), "codex")
        self.assertEqual(health.pr_author("claude/project-thread"), "claude")
        self.assertEqual(health.pr_author("fix-readme"), "owner")

    def test_weeks_days_and_rankings(self):
        merged = [
            self.pull("codex/1-a", "2026-11-02T10:00:00Z"),   # Monday, week 11-02
            self.pull("codex/2-b", "2026-11-03T10:00:00Z"),
            self.pull("claude/x", "2026-11-04T10:00:00Z"),
            self.pull("main-fix", "2026-11-10T10:00:00Z"),    # week 11-09
            self.pull("codex/3-c", "2026-11-17T10:00:00Z"),   # current, partial
        ]
        stories = [
            {"closed": "2026-11-03T12:00:00Z", "cycle_hours": 4.0, "questions": 1},
            {"closed": "2026-11-04T12:00:00Z", "cycle_hours": 8.0, "questions": 0},
            {"closed": "2026-11-05T12:00:00Z", "cycle_hours": None, "questions": 3},
        ]
        out = health.summarize_throughput(merged, stories, dt.date(2026, 11, 18))
        weeks = {w["week"]: w for w in out["weeks"]}
        self.assertEqual(list(weeks), ["2026-11-02", "2026-11-09", "2026-11-16"])
        first = weeks["2026-11-02"]
        self.assertEqual((first["codex"], first["claude"], first["owner"], first["merged"]), (2, 1, 0, 3))
        self.assertEqual((first["issues_closed"], first["median_cycle_hours"], first["questions"]), (2, 6.0, 1))
        self.assertIsNone(weeks["2026-11-09"]["median_cycle_hours"])
        self.assertTrue(weeks["2026-11-16"]["partial"])
        self.assertEqual(out["best_weeks"], ["2026-11-02", "2026-11-09"])
        self.assertEqual(out["slowest_weeks"], ["2026-11-09", "2026-11-02"])
        self.assertEqual(len(out["days"]), 17)
        self.assertEqual(out["days"][0], {"date": "2026-11-02", "merged": 1})
        self.assertEqual(out["totals"]["active_days"], 5)
        self.assertEqual(out["totals"]["per_active_day"], 1.0)

    def test_empty(self):
        out = health.summarize_throughput([], [], dt.date(2026, 11, 18))
        self.assertEqual(out["totals"]["merged"], 0)
        self.assertEqual(out["best_weeks"], [])


class SpendTests(unittest.TestCase):
    def bot(self, body, on_pr=False, login="github-actions[bot]"):
        return {"user": {"login": login}, "body": body, "_on_pr": on_pr}

    def test_classify(self):
        c = health.classify_agent_comment
        self.assertEqual(c(self.bot("**Verdict:** Ready", True)), ("anthropic", "review"))
        self.assertEqual(c(self.bot("**Re-check (round 1/3):** Ready", True)), ("anthropic", "recheck"))
        self.assertEqual(c(self.bot("**Architect: answered.**")), ("anthropic", "scope"))
        owner = {"user": {"login": "Hoshiko86"}, "author_association": "OWNER"}
        self.assertEqual(c({**owner, "body": "@claude draft an ADR"}), ("anthropic", "architect"))
        self.assertIsNone(c({**owner, "body": "@claude review"}))
        self.assertEqual(c(self.bot("✅ **Codex** opened #701.")), ("openai", "implement"))
        self.assertEqual(c(self.bot("❓ **Codex** stopped with a scope question")), ("openai", "implement"))
        self.assertEqual(c(self.bot("✅ **Codex** pushed 450f0fb; CI started.", True)), ("openai", "fix"))
        self.assertEqual(c(self.bot("✅ **Gemini (fallback: Codex failed)** pushed abc", True)), ("google", "fix"))
        self.assertIsNone(c(self.bot("✅ Auto-merged: Claude marked it ready")))
        self.assertIsNone(c(self.bot("**Verdict:** Ready", login="Hoshiko86")))
        audit = '<!-- second-opinion-audit {"provider": "%s", "result": "evaluated"} -->\n**Independent audit'
        self.assertEqual(c(self.bot(audit % "openai", True)), ("openai", "audit"))
        self.assertEqual(c(self.bot(audit % "gemini", True)), ("google", "audit"))
        self.assertIsNone(c(self.bot(audit % "other", True)))
        self.assertIsNone(c(self.bot('<!-- second-opinion-dispositions {"findings": []} -->', True)))

    def test_build_spend_shares_openai_dollars_by_tokens(self):
        comments = [
            self.bot("✅ **Codex** opened #1.\n<sub>Codex tokens used: 30,000</sub>"),
            self.bot("✅ **Codex** pushed abc; CI\n<sub>Codex tokens used: 10,000</sub>", True),
            self.bot("✅ **Gemini (fallback: Codex failed)** pushed d\n<sub>Codex tokens used: 0</sub>", True),
            self.bot("**Verdict:** Ready", True),
            # The audit's own tokens come from its marker, never from the audit text.
            self.bot('<!-- second-opinion-audit {"provider": "openai", "tokens": 40000} -->\n'
                     "**Independent audit (advisory)**\nCodex tokens used: 999", True),
            self.bot('<!-- second-opinion-audit {"provider": "openai", "tokens": "x"} -->', True),
        ]
        roles = health.summarize_agent_runs(comments)
        buckets = [{"start_time": 1766275200, "results": [
            {"line_item": "gpt-6.3-astra, input", "amount": {"value": 6.0}},
            {"line_item": "gpt-6.3-astra, output", "amount": {"value": 2.0}}]}]
        out = health.build_spend(roles, buckets, 4, 100.0, None)
        by = {(r["provider"], r["role"]): r for r in out["roles"]}
        self.assertEqual(by[("openai", "implement")]["usd"], 3.0)
        self.assertEqual(by[("openai", "fix")]["usd"], 1.0)
        self.assertEqual(by[("openai", "audit")]["usd"], 4.0)
        self.assertEqual(by[("openai", "audit")]["runs"], 2)
        self.assertEqual(by[("google", "fix")]["runs"], 1)
        self.assertIsNone(by[("anthropic", "review")]["usd"])
        self.assertEqual(out["providers"]["openai"]["usd"], 8.0)
        self.assertEqual(out["providers"]["openai"]["line_items"][0], {"item": "gpt-6.3-astra, input", "usd": 6.0})
        self.assertEqual(out["providers"]["google"]["usd"], 0.0)
        self.assertEqual(out["usd_30d"], 108.0)
        self.assertTrue(out["complete"])
        self.assertEqual(out["usd_per_issue"], 27.0)

    def test_audit_issue_tokens_count(self):
        class FakeGitHub:
            def pages(self, path, limit=None):
                return [{"user": {"login": "github-actions[bot]"}, "created_at": "2026-12-25T10:00:00Z",
                         "body": '<!-- second-opinion-audit {"provider": "openai", "tokens": 500} -->'},
                        {"pull_request": {}, "created_at": "2026-12-25T10:00:00Z", "body": ""},
                        {"created_at": "2026-11-01T10:00:00Z", "body": ""}]
        since = dt.datetime(2026, 12, 1, tzinfo=dt.timezone.utc)
        issues = health.fetch_audit_issues(FakeGitHub(), since)
        self.assertEqual(len(issues), 1)
        self.assertEqual(health.summarize_agent_runs(issues), {("openai", "audit"): {"runs": 1, "tokens": 500}})

    def test_build_spend_without_keys(self):
        out = health.build_spend({}, None, 0, None, None)
        self.assertFalse(out["configured"])
        self.assertFalse(out["complete"])
        self.assertIsNone(out["usd_30d"])
        self.assertIsNone(out["usd_per_issue"])


class PriceTrackingTests(unittest.TestCase):
    def test_first_seen_date_survives_and_resets_on_change(self):
        day1, day2 = dt.date(2026, 12, 21), dt.date(2027, 7, 1)
        tracked = health.track_prices({}, {"anthropic": 100.0, "google": None}, day1)
        self.assertEqual(tracked, {"anthropic": {"usd": 100.0, "since": "2026-12-21"}})
        same = health.track_prices(tracked, {"anthropic": 100.0}, day2)
        self.assertEqual(same["anthropic"]["since"], "2026-12-21")
        status = health.price_status(same, "anthropic", day2)
        self.assertEqual(status["price_age_days"], 192)
        self.assertTrue(status["price_stale"])
        changed = health.track_prices(same, {"anthropic": 200.0}, day2)
        self.assertEqual(changed["anthropic"], {"usd": 200.0, "since": "2027-07-01"})
        self.assertFalse(health.price_status(changed, "anthropic", day2)["price_stale"])
        self.assertEqual(health.price_status({}, "anthropic", day2), {})


class TopupTests(unittest.TestCase):
    def test_parse_and_window(self):
        text = "# Title\n\nFormat: `- YYYY-MM-DD $amount`\n\n- 2026-11 $40 (exact day unknown)\n- 2026-12-20 $100\n* 2026-12-21 12.50 extra\n- soon $5\n- 2026-02-30 $5\n"
        parsed = health.parse_topups(text)
        self.assertEqual([i["date"] for i in parsed["items"]], ["2026-11-01", "2026-12-20", "2026-12-21"])
        self.assertTrue(parsed["items"][0]["approximate"])
        self.assertEqual(parsed["items"][2], {"date": "2026-12-21", "usd": 12.5, "approximate": False, "note": "extra"})
        self.assertEqual(parsed["bad"], ["soon $5", "2026-02-30 $5"])
        summary = health.topup_summary(parsed, dt.date(2026, 11, 21))
        self.assertEqual((summary["usd_30d"], summary["usd_all"], summary["count_all"]), (112.5, 152.5, 3))

    def test_credits_add_to_anthropic(self):
        topups = {"usd_30d": 100.0, "usd_all": 140.0, "count_all": 2, "recent": [], "bad": []}
        out = health.build_spend({}, None, 0, 21.52, None, topups)
        self.assertEqual(out["providers"]["anthropic"]["usd"], 121.52)
        self.assertEqual(out["providers"]["anthropic"]["credits_usd"], 100.0)
        self.assertEqual(out["usd_30d"], 121.52)

    def test_repo_file_parses(self):
        text = health.COSTS_FILE.read_text(encoding="utf-8")
        parsed = health.parse_topups(text)
        self.assertEqual(parsed["bad"], [])
        self.assertEqual(len(parsed["items"]), 2)
        self.assertEqual(health.plan_price(text), 21.52)

    def test_plan_price(self):
        self.assertEqual(health.plan_price("## Claude plan\n\n- Monthly: $20\n"), 20.0)
        self.assertEqual(health.plan_price("* Monthly: 21.52 (with tax)"), 21.52)
        self.assertIsNone(health.plan_price("Monthly price goes here"))


class UsageTests(unittest.TestCase):
    def test_credits_used(self):
        text = "- Monthly: $21.52\n- Credits used: $63.36 as of 2026-12-21\n- 2026-12-20 $100\n"
        usage = health.credits_used(text, dt.date(2026, 12, 23))
        self.assertEqual(usage, {"usd": 63.36, "as_of": "2026-12-21", "age_days": 2, "stale": False})
        self.assertTrue(health.credits_used(text, dt.date(2027, 1, 2))["stale"])   # new month
        self.assertTrue(health.credits_used(text, dt.date(2026, 12, 31))["stale"])  # over a week
        self.assertEqual(health.parse_topups(text)["bad"], [])
        self.assertIsNone(health.credits_used("- Monthly: $20", dt.date(2026, 12, 21)))

    def test_used_beats_bought(self):
        topups = {"usd_30d": 100.0, "usd_all": 140.0, "count_all": 2, "recent": [], "bad": []}
        usage = {"usd": 63.36, "as_of": "2026-12-21", "age_days": 0, "stale": False}
        out = health.build_spend({}, None, 0, 21.52, None, topups, usage)
        self.assertEqual(out["providers"]["anthropic"]["usd"], 84.88)
        self.assertEqual(out["providers"]["anthropic"]["credits_basis"], "used this month")
        self.assertEqual(health.build_spend({}, None, 0, 21.52, None, topups)["providers"]["anthropic"]["usd"], 121.52)

    def test_repo_file_has_usage(self):
        usage = health.credits_used(health.COSTS_FILE.read_text(encoding="utf-8"), dt.date(2026, 12, 21))
        self.assertEqual(usage["usd"], 63.36)


class ParityFreshnessTests(unittest.TestCase):
    class FakeGitHub:
        repo = "o/r"
        def __init__(self, commits, total=0, fail=False):
            self.commits, self.total, self.fail = commits, total, fail
        def get(self, path, raw=False):
            if self.fail:
                raise RuntimeError("boom")
            if path.startswith("repos/"):
                return self.commits
            return {"total_count": self.total}

    def test_freshness(self):
        gh = self.FakeGitHub([{"commit": {"committer": {"date": "2026-12-18T10:00:00Z"}}}], 42)
        self.assertEqual(health.parity_freshness(gh), {"doc_changed": "2026-12-18T10:00:00Z", "merged_since": 42})
        self.assertEqual(health.parity_freshness(self.FakeGitHub([])), {})

    def test_score_survives_api_failure(self):
        result = health.collect_parity(self.FakeGitHub([], fail=True))
        self.assertIn("percent", result)
        self.assertNotIn("doc_changed", result)


class PipelineTests(unittest.TestCase):
    @staticmethod
    def issue(number, labels, files=("crates/a.rs",)):
        body = "## Files\n" + "".join(f"- `{f}`\n" for f in files) if files is not None else "No files."
        return {"number": number, "title": f"T{number}", "html_url": f"i{number}", "body": body,
                "labels": [{"name": n} for n in labels]}

    def test_queue_follows_dispatcher_order_and_reasons(self):
        issues = [
            self.issue(10, ["codex-task", "codex-running"], ["crates/busy.rs"]),
            self.issue(20, ["codex-task", "codex-queue"], ["crates/busy.rs"]),
            self.issue(30, ["codex-task", "codex-queue"], ["crates/free.rs"]),
            self.issue(25, ["codex-task", "codex-queue", "codex-queue-first"], ["crates/pr.rs"]),
            self.issue(40, ["codex-task", "codex-queue"], ["crates/free.rs"]),
            self.issue(50, ["codex-task", "codex-queue"], ["crates/other.rs"]),
            self.issue(60, ["codex-task", "codex-queue", "blocked"]),
            self.issue(70, ["codex-task", "codex-queue"], None),
        ]
        plan = health_pipeline.plan_queue(issues, {99: {"crates/pr.rs"}}, set(), answer_runs=1, max_runs=3)
        self.assertEqual((plan["slots_used"], plan["slots"]), (2, 3))  # one run + #10 reserved
        got = [(r["issue"], r["state"]) for r in plan["up_next"]]
        self.assertEqual(got, [(25, "files"), (20, "files"), (30, "next"), (40, "files"), (50, "slot"), (70, "stuck")])
        reasons = {r["issue"]: r["waits"] for r in plan["up_next"]}
        self.assertEqual(reasons[25], "crates/pr.rs in use by PR 99")
        self.assertEqual(reasons[20], "crates/busy.rs in use by #10")
        self.assertEqual(reasons[40], "crates/free.rs in use by #30")
        self.assertEqual([h["issue"] for h in plan["held"]], [60])

    def pr(self, number, ref="codex/1-x", **extra):
        return {"number": number, "title": "P", "html_url": f"p{number}", "head": {"ref": ref},
                "labels": [], "created_at": f"2026-12-22T0{number % 10}:00:00Z", **extra}

    def test_merge_waits(self):
        ok = {"state": "success"}
        done = [{"name": "core", "status": "completed", "conclusion": "success"}]
        wait = health_pipeline.merge_wait
        self.assertEqual(wait(self.pr(1), {"a.rs"}, ok, done), ("merging", "Ready: merges automatically"))
        self.assertEqual(wait(self.pr(1, "claude/x"), {"a.rs"}, ok, done)[0], "owner_merge")
        self.assertEqual(wait(self.pr(1), {".github/workflows/x.yml"}, ok, done)[0], "owner_merge")
        self.assertEqual(wait(self.pr(1), {"a.rs"}, None, done), ("review", "Waiting for Claude's review"))
        self.assertEqual(wait(self.pr(1), {"a.rs"}, {"state": "failure", "description": "Fix it"}, done),
                         ("fixes", "Fix it"))
        self.assertEqual(wait(self.pr(1), {"a.rs"}, ok,
                              [{"name": "core (macos)", "status": "in_progress", "conclusion": None}])[0], "ci")
        self.assertEqual(wait(self.pr(1), {"a.rs"}, ok,
                              [{"name": "core (macos)", "status": "completed", "conclusion": "cancelled"},
                               {"name": "ci-ok", "status": "completed", "conclusion": "failure"}]),
                         ("ci_failed", "CI cancelled, needs a re-run: core (macos)"))
        self.assertEqual(wait(self.pr(1, mergeable_state="dirty"), {"a.rs"}, ok, done)[1], "Merge conflict")
        line = health_pipeline.merge_line([
            {"pr": self.pr(2), "files": {"a.rs"}, "review": None, "checks": done},
            {"pr": self.pr(3), "files": {"a.rs"}, "review": ok, "checks": done},
        ])
        self.assertEqual([r["pr"] for r in line], [3, 2])


class CodeScanningTests(unittest.TestCase):
    def test_only_counts_are_published(self):
        alerts = [
            {"number": 3, "rule": {"severity": "warning", "id": "rule/a", "description": "Rule A"},
             "most_recent_instance": {"location": {"path": "a.py", "start_line": 4}}, "html_url": "u3"},
            {"number": 7, "rule": {"security_severity_level": "high", "id": "rule/b", "description": "Rule B"},
             "most_recent_instance": {"location": {"path": "b.yml", "start_line": 9}}, "html_url": "u7"},
        ]
        got = health.summarize_scan_alerts(alerts)
        self.assertEqual(got, {"open": 2, "by_severity": {"warning": 1, "high": 1}})
        self.assertNotIn("Rule", json.dumps(got))


class StallTests(unittest.TestCase):
    def test_running_issue_with_pr_is_named_by_pr_and_pr_lists_what_it_blocks(self):
        issue = PipelineTests.issue
        issues = [issue(797, ["codex-task", "codex-running"], ["apps/desktop/src/workspace.rs"]),
                  issue(794, ["codex-task", "codex-queue"], ["apps/desktop/src/workspace.rs"]),
                  issue(807, ["codex-task", "codex-queue"], ["apps/desktop/src/workspace.rs", "crates/x.rs"])]
        prs = health_pipeline.pr_for_issue([(805, "codex/797-open"), (811, "claude/x")])
        self.assertEqual(prs, {797: 805})
        plan = health_pipeline.plan_queue(issues, {805: {"apps/desktop/src/workspace.rs"}}, {797}, 0, 4, prs)
        self.assertEqual([r["held_by"] for r in plan["up_next"]], [["PR 805"], ["PR 805"]])
        line = [{"pr": 805}, {"pr": 811}]
        health_pipeline.add_blocks(line, plan["up_next"])
        self.assertEqual([r["blocks"] for r in line], [[794, 807], []])

    def test_step_since(self):
        since = health_pipeline.step_since
        checks = [{"status": "completed", "conclusion": "success", "started_at": "2026-12-22T13:30:00Z"},
                  {"status": "queued", "conclusion": None, "started_at": "2026-12-22T21:13:00Z"}]
        self.assertEqual(since("ci", {}, None, checks), ("2026-12-22T21:13:00Z", "2026-12-22T21:13:00Z"))
        review = {"state": "success", "updated_at": "2026-12-22T16:47:00Z"}
        self.assertEqual(since("merging", {}, review, []), ("2026-12-22T16:47:00Z", None))
        self.assertEqual(since("review", {"updated_at": "u"}, None, []), ("u", None))


class MergeLineGapTests(unittest.TestCase):
    def test_newest_attempt_wins_over_a_cancelled_one(self):
        checks = [
            {"id": 1, "name": "core (macos-latest)", "status": "completed", "conclusion": "cancelled",
             "started_at": "2026-12-22T21:40:16Z"},
            {"id": 2, "name": "ci-ok", "status": "completed", "conclusion": "failure", "started_at": "2026-12-22T21:40:37Z"},
            {"id": 3, "name": "core (macos-latest)", "status": "queued", "conclusion": None,
             "started_at": "2026-12-22T22:12:00Z"},
        ]
        pr = PipelineTests.pr(None, 805)
        stage, waits = health_pipeline.merge_wait(pr, {"a.rs"}, {"state": "success"}, checks)
        self.assertEqual((stage, waits), ("ci", "CI running: core (macos-latest)"))

    def test_refused_merge_names_the_rule(self):
        done = [{"id": 1, "name": "ci-ok", "status": "completed", "conclusion": "success", "started_at": "t"}]
        pr = PipelineTests.pr(None, 818, mergeable_state="blocked")
        got = health_pipeline.merge_wait(pr, {"a.rs"}, {"state": "success"}, done, ["ci-ok"], True)
        self.assertEqual(got, ("refused", "GitHub refuses the merge: required check ci-ok not met; "
                                          "the PR's own CI run is waiting for approval"))
        clean = PipelineTests.pr(None, 818, mergeable_state="clean")
        self.assertEqual(health_pipeline.merge_wait(clean, {"a.rs"}, {"state": "success"}, done)[0], "merging")


class ScheduleTests(unittest.TestCase):
    def test_github_crons_match_the_workflow_files(self):
        import re
        for job in health_schedule.JOBS:
            if job["kind"] != "github":
                continue
            text = (health.ROOT / ".github/workflows" / job["workflow"]).read_text()
            crons = re.findall(r"cron:\s*[\"']([^\"']+)[\"']", text)
            self.assertIn(job["cron"], crons, job["id"])

    def test_every_workflow_cron_is_on_the_page(self):
        import re
        listed = {(j["workflow"], j["cron"]) for j in health_schedule.JOBS if j["kind"] == "github"}
        for path in (health.ROOT / ".github/workflows").glob("*.yml"):
            for cron in re.findall(r"cron:\s*[\"']([^\"']+)[\"']", path.read_text()):
                self.assertIn((path.name, cron), listed, f"{path.name} {cron} is missing from health_schedule.JOBS")

    def test_next_runs_follow_central_time_across_dst(self):
        # 5:37 PM Central is 23:37 UTC in winter and 22:37 UTC in summer.
        winter = health_schedule.next_runs("37 17 * * *", "America/Chicago", NOW, 2)
        self.assertEqual(winter, ["2026-12-18T23:37+00:00", "2026-12-19T23:37+00:00"])
        summer = dt.datetime(2027, 3, 13, 12, tzinfo=dt.timezone.utc)
        self.assertEqual(health_schedule.next_runs("37 17 * * *", "America/Chicago", summer, 2),
                         ["2027-03-13T23:37+00:00", "2027-03-14T22:37+00:00"])

    def test_next_runs_steps_and_weekdays(self):
        at = dt.datetime(2026, 12, 18, 12, 7, tzinfo=dt.timezone.utc)
        self.assertEqual(health_schedule.next_runs("*/15 * * * *", "UTC", at, 3),
                         ["2026-12-18T12:15+00:00", "2026-12-18T12:30+00:00", "2026-12-18T12:45+00:00"])
        # 2026-12-18 is a Friday; the next Sunday 02:00 UTC is 12-20.
        self.assertEqual(health_schedule.next_runs("0 2 * * 0", "UTC", at, 1), ["2026-12-20T02:00+00:00"])
        with self.assertRaises(ValueError):
            health_schedule.next_runs("0 2 1 * *", "UTC", at)

    def test_plain_schedules_are_in_central_time(self):
        d = lambda cron, tz: health_schedule.describe(cron, tz, NOW)  # noqa: E731
        self.assertEqual(d("*/15 * * * *", "UTC"), "Every 15 minutes")
        self.assertEqual(d("40 * * * *", "UTC"), "Hourly at :40")
        self.assertEqual(d("0 2 * * 0", "UTC"), "Saturdays at 8:00 PM")
        self.assertEqual(d("17 6 * * 1", "UTC"), "Mondays at 12:17 AM")
        self.assertEqual(d("37 17 * * *", "America/Chicago"), "Daily at 5:37 PM")
        # In summer a UTC cron lands an hour later in Central; a Central one doesn't move.
        july = dt.datetime(2027, 7, 1, tzinfo=dt.timezone.utc)
        self.assertEqual(health_schedule.describe("0 2 * * 0", "UTC", july), "Saturdays at 9:00 PM")
        self.assertEqual(health_schedule.describe("17 6 * * 1", "UTC", july), "Mondays at 1:17 AM")
        self.assertEqual(health_schedule.describe("37 17 * * *", "America/Chicago", july), "Daily at 5:37 PM")

    def test_collect_reads_last_runs_and_skips_skipped(self):
        import base64
        gh = Mock()

        def get(path, raw=False):
            if "mutants.json" in path:
                body = json.dumps({"date": "2026-12-19", "score": 83.1,
                                   "shards": 19, "expected_shards": 20}).encode()
                return {"content": base64.b64encode(body).decode()}
            return {"workflow_runs": [
                {"conclusion": None, "status": "in_progress", "created_at": "2026-12-18T12:00:00Z"},
                {"conclusion": "skipped", "status": "completed", "created_at": "2026-12-18T11:59:00Z"},
                {"conclusion": "success", "status": "completed", "run_started_at": "2026-12-18T11:40:00Z",
                 "event": "schedule", "html_url": "https://example.test/run"}]}

        gh.get.side_effect = get
        page = health_schedule.collect_schedule(gh, NOW)
        jobs = {j["id"]: j for j in page["jobs"]}
        self.assertEqual(jobs["health"]["last"]["at"], "2026-12-18T11:40:00Z")
        self.assertEqual(jobs["mutants"]["last"]["note"], "Score 83.1% from 19 of 20 shards")
        self.assertEqual(jobs["mutants"]["last"]["conclusion"], "partial")
        self.assertIsNone(jobs["parity"]["last"])
        self.assertEqual(jobs["parity"]["next"][0], "2026-12-18T23:37+00:00")
        text = json.dumps(page)
        self.assertNotIn("risk", text.lower())
        self.assertEqual(page["roles"][0]["who"], "Owner")

    def test_workflow_files_parse(self):
        try:
            import yaml  # noqa: PLC0415 - in the runner image; skip where it isn't
        except ImportError:
            self.skipTest("PyYAML not installed")
        for path in (health.ROOT / ".github/workflows").glob("*.yml"):
            yaml.safe_load(path.read_text())
