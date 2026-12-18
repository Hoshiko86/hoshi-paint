import datetime as dt
import unittest

import health
import health_backfill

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
             "conclusion": "failure"},
            {"created_at": "2026-12-11T01:00:00Z", "head_branch": "main", "event": "push",
             "conclusion": "failure"},
        ]
        self.assertEqual(health_backfill.ci_as_of(runs, when),
                         {"flaky_percent": 50.0, "main_green": 50.0})
        early = dt.datetime(2026, 12, 10, 1, tzinfo=dt.timezone.utc)
        late = dt.datetime(2026, 12, 12, 1, tzinfo=dt.timezone.utc)
        pulls = [{"created_at": "2026-12-09T00:00:00Z", "verdicts": [(early, "Needs fixes")]},
                 {"created_at": "2026-12-09T00:00:00Z", "verdicts": [(late, "Ready")]}]
        self.assertEqual(health_backfill.first_pass_as_of(pulls, when), 0.0)


if __name__ == "__main__":
    unittest.main()
