import re
import unittest

import issue_scope_check as scope

BODY = """Bug: panels close. The cause is `panel_hosts::close_adjustment_panels`,
called from `Documents::prepare`. The modal is `modal-visible` in `main-window.slint`.
Run `cargo xtask test unit`. See `apps/desktop/src/lib.rs` and `ok`.

## Files

- apps/desktop/src/panel_hosts.rs
- apps/desktop/tests/

## Notes

- Keep `HistoryLabel::ALL` in step.
"""


class NamesTests(unittest.TestCase):
    def test_code_names_outside_files_section(self):
        self.assertEqual(scope.names(BODY),
                         ["panel_hosts", "close_adjustment_panels", "modal-visible", "HistoryLabel"])

    def test_skips_paths_commands_short_words_and_fences(self):
        body = "`cargo xtask test smoke` `src/a.rs` `foo.slint` `ok` `Enter`\n```\n`fenced_name`\n```"
        self.assertEqual(scope.names(body), [])


class PatternTests(unittest.TestCase):
    def matches(self, name, text):
        return re.search(scope.pattern(name), text) is not None

    def test_kebab_name_matches_slint_and_rust_accessors(self):
        self.assertTrue(self.matches("modal-visible", "changed modal-visible => {"))
        self.assertTrue(self.matches("modal-visible", "ui.get_modal_visible()"))
        self.assertFalse(self.matches("modal-visible", "modal-visible-extra: true;"))

    def test_snake_name_matches_json_keys_and_slint_properties(self):
        self.assertTrue(self.matches("layer_add", '"layer_add": "Add Layer"'))
        self.assertTrue(self.matches("layer_add", "in-out property <string> layer-add;"))
        self.assertFalse(self.matches("layer_add", "layer_add_all()"))


class CheckTests(unittest.TestCase):
    def fake_grep(self, hits):
        def grep(regex):
            return sorted(f for name, files in hits.items()
                          if re.search(regex, name) for f in files)
        return grep

    def test_reports_unlisted_files_and_honours_listed_folders(self):
        grep = self.fake_grep({
            "close_adjustment_panels": ["apps/desktop/src/panel_hosts.rs", "apps/desktop/src/lib.rs",
                                        "apps/desktop/tests/panels.rs"],
            "modal-visible": ["apps/desktop/ui/main-window.slint"],
        })
        result = scope.check(BODY, grep)
        self.assertEqual(result["unlisted"], {
            "close_adjustment_panels": ["apps/desktop/src/lib.rs"],
            "modal-visible": ["apps/desktop/ui/main-window.slint"],
        })
        self.assertEqual(result["missing"], ["panel_hosts", "HistoryLabel"])
        self.assertTrue(result["parsed"])

    def test_brace_lists_cover_only_their_own_files(self):
        body = "`show-about`\n\n## Files\n\n- `apps/desktop/tests/{main.rs,about.rs}`\n"
        hits = {"show-about": ["apps/desktop/tests/about.rs", "apps/desktop/tests/layers_panel.rs"]}
        result = scope.check(body, self.fake_grep(hits))
        self.assertEqual(result["unlisted"], {"show-about": ["apps/desktop/tests/layers_panel.rs"]})
        self.assertEqual(scope.expand_braces("- `a/{b.rs,` `c.rs}`"), "- `a/b.rs a/c.rs`")

    def test_unparsed_files_section_shows_every_match(self):
        body = "`some_name`\n\n## Files\n\n- ../outside.rs\n"
        result = scope.check(body, self.fake_grep({"some_name": ["crates/x/src/a.rs"]}))
        self.assertFalse(result["parsed"])
        self.assertEqual(result["unlisted"], {"some_name": ["crates/x/src/a.rs"]})
        self.assertIn("didn't parse", scope.report(result))

    def test_report_groups_names_and_caps_common_ones(self):
        many = [f"crates/x/src/f{i}.rs" for i in range(scope.MAX_LISTED + 1)]
        result = {"unlisted": {"alpha_one": ["a.rs"], "beta_two": ["a.rs"], "gamma_three": many},
                  "missing": ["delta_four"], "parsed": True, "wildcard": False}
        text = scope.report(result)
        self.assertIn("- `alpha_one`, `beta_two`:\n  - a.rs", text)
        self.assertIn(f"`gamma_three`: {len(many)} unlisted files (too common to list)", text)
        self.assertIn("New names (no match yet): `delta_four`", text)

    def test_none_found(self):
        result = scope.check("`only_name`\n\n## Files\n\n- crates/x/src/a.rs\n",
                             self.fake_grep({"only_name": ["crates/x/src/a.rs"]}))
        self.assertIn("- None found.", scope.report(result))


if __name__ == "__main__":
    unittest.main()
