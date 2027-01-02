"""Offline tests for the Paint.NET reference driver."""

from io import StringIO
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import Mock, call, patch

import paintnet_export as driver


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "crates/hoshi-core/tests/fixtures/blend"


def fake_window(title, handle=None, kind="Window", visible=True, enabled=True):
    window = Mock(handle=handle)
    window.element_info.control_type = kind
    window.window_text.return_value = title
    window.is_visible.return_value = visible
    window.is_enabled.return_value = enabled
    window.descendants.return_value = []
    window.children.return_value = []
    window.iface_range_value = None
    return window


def effect_node(auto_id, *children, kind="Pane", name=""):
    node = fake_window(name, kind=kind)
    node.element_info.automation_id = auto_id
    node.element_info.name = name
    node.children.return_value = list(children)
    for child in children:
        child.parent.return_value = node

    def descendants(control_type=None):
        items = [item for child in children for item in [child, *child.descendants()]]
        return [item for item in items
                if not control_type or item.element_info.control_type == control_type]

    node.descendants.side_effect = descendants
    return node


def effect_row(label, top, default):
    header = effect_node("header", name=label)
    header.rectangle.return_value.top = top
    edit = effect_node("", kind="Edit", name=default)
    edit.iface_value.CurrentValue = default
    box = effect_node("numericUpDown", edit, effect_node(""))
    reset = effect_node("resetButton", kind="Button")
    return effect_node("", header, effect_node("slider"), box, reset), edit, reset


class DriverTests(unittest.TestCase):
    def setUp(self):
        self.log = StringIO()
        self.stdout = StringIO()
        capture = patch("sys.stdout", self.stdout)
        capture.start()
        self.addCleanup(capture.stop)
        self.ui = driver.PaintNet(None, FIXTURES, self.log)
        self.ui.app = Mock()
        self.ui.app.windows.return_value = []
        self.ui.main = Mock()
        self.ui.main.descendants.return_value = []
        self.ui.main_handle = 1

    def test_access_letter(self):
        for key in ("Y", "Alt+y", " ALT + Y "):
            self.assertEqual(driver.access_letter(key), "y")
        for key in (None, "", "Alt", "Ctrl+Y", "{ENTER}", "%y"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                driver.access_letter(key)

    def test_layer_name_matches(self):
        for name in ("top: Background", "top", "top.png"):
            self.assertTrue(driver.layer_name_matches(name, "top.png"), name)
        for name in ("bottom: Background", "topper: X"):
            self.assertFalse(driver.layer_name_matches(name, "top.png"), name)

    def test_layer_row_centers_from_strip(self):
        rect = Mock()
        rect.width.return_value = 160
        rect.height.return_value = 120
        for count, expected in ((2, [(80, 30), (80, 90)]),
                                (3, [(80, 20), (80, 60), (80, 100)])):
            with self.subTest(count=count):
                self.assertEqual([driver.layer_row_center(rect, i, count)
                                  for i in range(count)], expected)

    def test_reused_document_selects_rows_before_properties_and_after_undo(self):
        panel = fake_window("Layers", 2)
        panel.element_info.automation_id = "LayersForm"
        self.ui.app.windows.return_value = [panel]
        strip = Mock()
        strip.element_info.automation_id = "layersStrip"
        panel.descendants.return_value = [strip]
        strip.rectangle.return_value.width.return_value = 160
        strip.rectangle.return_value.height.return_value = 180
        row = Mock()
        row.rectangle.return_value.height.return_value = 40
        strip.children.return_value = [row]
        actions = Mock()
        strip.click_input = actions.click
        self.ui.properties = actions.properties
        self.ui.save = actions.save
        job = driver.jobs()[-1]
        self.ui.sources = tuple(layer.source for layer in job.layers)
        self.ui.export(job, job.filename)
        self.assertEqual(actions.mock_calls, [
            call.click(coords=(80, 60)), call.properties(job.layers[1]),
            call.click(coords=(80, 20)), call.properties(job.layers[2]),
            call.save(job.filename), call.click(coords=(80, 20)),
        ])

    def blend_dialog(self, count):
        dialog = fake_window("Layer Properties")
        combo = dialog.child_window.return_value
        con = Mock(spec=["CB_GETCOUNT"])
        gui = Mock()
        gui.SendMessage.return_value = count
        modules = patch.dict("sys.modules", {"win32gui": gui, "win32con": con})
        modules.start()
        self.addCleanup(modules.stop)
        return dialog, combo

    def test_blend_mode_stops_at_home(self):
        dialog, combo = self.blend_dialog(4)
        combo.selected_text.return_value = "Normal"
        driver.choose_blend_mode(dialog, "Normal")
        dialog.child_window.assert_called_once_with(control_type="ComboBox")
        combo.type_keys.assert_called_once_with("{HOME}")
        combo.selected_text.assert_called_once()
        combo.select.assert_not_called()

    def test_blend_mode_uses_only_home_and_down_until_match(self):
        dialog, combo = self.blend_dialog(4)
        combo.selected_text.side_effect = ["Normal", "Multiply", "Additive"]
        driver.choose_blend_mode(dialog, "Additive", self.ui.write)
        self.assertEqual(combo.method_calls, [
            call.set_focus(),
            call.type_keys("{HOME}"), call.selected_text(),
            call.type_keys("{DOWN}"), call.selected_text(),
            call.type_keys("{DOWN}"), call.selected_text(),
        ])
        dialog.type_keys.assert_not_called()
        self.assertEqual(dialog.exists.call_args_list, [call(timeout=0)] * 3)
        self.assertEqual(self.log.getvalue().splitlines(), [
            "blend mode read-back 'Normal'",
            "blend mode read-back 'Multiply'",
            "blend mode read-back 'Additive'",
        ])

    def test_blend_mode_retries_selected_text_once(self):
        dialog, combo = self.blend_dialog(4)
        combo.selected_text.side_effect = [type("COMError", (Exception,), {}), "Normal"]
        driver.choose_blend_mode(dialog, "Normal")
        self.assertEqual(combo.selected_text.call_count, 2)
        combo.type_keys.assert_called_once_with("{HOME}")

    def test_blend_mode_stops_when_dialog_closes(self):
        dialog, combo = self.blend_dialog(4)
        dialog.exists.side_effect = [True, False]
        combo.selected_text.return_value = "Normal"
        with self.assertRaisesRegex(RuntimeError, "dialog closed while choosing Additive"):
            driver.choose_blend_mode(dialog, "Additive")
        self.assertEqual(combo.type_keys.call_args_list, [call("{HOME}"), call("{DOWN}")])
        combo.selected_text.assert_called_once()

    def test_blend_mode_does_not_retry_a_closed_dialog(self):
        dialog, combo = self.blend_dialog(4)
        dialog.exists.side_effect = [True, False]
        combo.selected_text.side_effect = type("COMError", (Exception,), {})
        with self.assertRaisesRegex(RuntimeError, "dialog closed while choosing Additive"):
            driver.choose_blend_mode(dialog, "Additive")
        combo.type_keys.assert_called_once_with("{HOME}")
        combo.selected_text.assert_called_once()

    def test_blend_mode_count_error_sends_no_keys(self):
        dialog, combo = self.blend_dialog(-1)
        with self.assertRaisesRegex(RuntimeError, "cannot count blend modes"):
            driver.choose_blend_mode(dialog, "Normal")
        combo.type_keys.assert_not_called()

    def test_blend_mode_search_stops_and_reports_names(self):
        dialog, combo = self.blend_dialog(2)
        combo.selected_text.side_effect = ["Normal", "Multiply", "Multiply"]
        with self.assertRaisesRegex(RuntimeError, "Additive.*Normal.*Multiply.*Multiply"):
            driver.choose_blend_mode(dialog, "Additive")
        self.assertEqual(combo.type_keys.call_args_list, [
            call("{HOME}"), call("{DOWN}"), call("{DOWN}"),
        ])

    def test_wrong_layer_is_logged_and_dismissed_without_editing(self):
        dialog = fake_window("Layer Properties")
        name = Mock()
        name.get_value.return_value = "Background"
        dialog.descendants.return_value = [name]
        with patch.object(self.ui, "wait_dialog", return_value=dialog), \
                self.assertRaisesRegex(RuntimeError, "expected top.png, found"):
            self.ui.properties(driver.Layer("top.png"))
        dialog.type_keys.assert_called_once_with("{ESC}")
        dialog.child_window.assert_not_called()
        self.assertIn("Background", self.log.getvalue())

    def test_step_timing_in_both_logs(self):
        with patch.object(driver.time, "monotonic", side_effect=[1, 2.5, 3, 5]):
            with self.ui.action("open"):
                pass
            with self.assertRaises(TimeoutError), self.ui.action("wait"):
                raise TimeoutError
        self.assertEqual(self.stdout.getvalue(), self.log.getvalue())
        self.assertEqual(self.log.getvalue().splitlines(), [
            "001 start open", "001 done open (1.50s)",
            "002 start wait", "002 failed wait (2.00s)",
        ])

    def test_diagnostics_only_expands_effect_form(self):
        main, effect, other = [fake_window("Sharpen", handle) for handle in (1, 2, 3)]
        effect.element_info.automation_id = "EffectConfigForm"
        self.ui.app.windows.return_value = [main, effect, other]
        self.ui.app.window.side_effect = [main, effect, other]
        self.ui.diagnostics()
        main.print_control_identifiers.assert_called_once_with(depth=3)
        effect.print_control_identifiers.assert_called_once_with(depth=None)
        other.print_control_identifiers.assert_called_once_with(depth=3)

    def test_diagnostics_continue_after_tree_error(self):
        windows = []
        for handle, visible in ((1, False), (2, True), (3, False)):
            window = Mock(handle=handle)
            window.is_visible.return_value = visible
            window.window_text.return_value = f"title {handle}"
            window.class_name.return_value = "Dialog"
            window.element_info.control_type = "Window"
            windows.append(window)
        self.ui.app.windows.return_value = windows
        main, dialog = Mock(), Mock()
        self.ui.app.window.side_effect = [main, dialog]
        main.print_control_identifiers.side_effect = RuntimeError("tree unavailable")
        dialog.print_control_identifiers.side_effect = lambda depth: print(f"tree depth {depth}")
        self.ui.diagnostics()
        self.ui.app.windows.assert_called_once_with(visible_only=False)
        self.assertEqual(self.ui.app.window.call_args_list, [
            call(handle=1, visible_only=False), call(handle=2, visible_only=False),
        ])
        self.assertEqual(self.stdout.getvalue(), self.log.getvalue())
        self.assertIn("title='title 3' class='Dialog' type='Window' visible=False", self.log.getvalue())
        self.assertIn("tree unavailable", self.log.getvalue())
        self.assertIn("tree depth 3", self.log.getvalue())

    def test_layer_properties_matches_ready_child_by_title_and_parent(self):
        dialog = fake_window("Layer Properties", kind="Dialog")
        others = [
            fake_window("Layer Properties", visible=False),
            fake_window("Layer Properties", enabled=False),
            fake_window("Layer Properties", kind="MenuItem"),
            fake_window("Unrelated"),
        ]
        self.ui.main.descendants.return_value = [*others, dialog, fake_window("Tools")]
        self.assertIs(self.ui.find_dialog("Layer Properties.*"), self.ui.main.child_window.return_value)
        self.ui.main.child_window.assert_called_once_with(
            title="Layer Properties", control_type="Dialog", visible_only=True, enabled_only=True,
        )

    def test_layer_properties_can_vanish_on_click(self):
        dialog, combo = self.blend_dialog(4)
        name, opacity = Mock(), Mock()
        name.get_value.return_value = "top: Background"
        opacity.get_value.return_value = "255"
        dialog.descendants.return_value = [name, opacity]

        def dismiss():
            dialog.window_text.side_effect = AssertionError("stale dialog")
            self.ui.main.descendants.side_effect = type("COMError", (Exception,), {})

        combo.selected_text.return_value = "Normal"
        dialog.child_window.return_value.click_input.side_effect = dismiss
        with patch.object(self.ui, "wait_dialog", return_value=dialog):
            self.ui.properties(driver.Layer("top.png"))
        dialog.child_window.return_value.click_input.assert_called_once()
        self.ui.main.descendants.assert_called_once()

    def test_wait_closed_polls_until_exact_title_disappears(self):
        prompt = fake_window("Save layers?")
        other = fake_window("Save layers? Copy")
        self.ui.main.descendants.side_effect = [[prompt], [other]]
        with patch.object(driver.time, "sleep") as sleep:
            self.ui.wait_closed("Save layers?")
        sleep.assert_called_once()

    def test_wait_closed_accepts_vanished_elements_only(self):
        for name in ("COMError", "ElementNotAvailable", "ElementNotFoundError"):
            with self.subTest(name=name):
                self.ui.main.descendants.side_effect = type(name, (Exception,), {})
                self.ui.wait_closed("Layer Properties")
        self.ui.main.descendants.side_effect = RuntimeError("unexpected")
        with self.assertRaisesRegex(RuntimeError, "unexpected"):
            self.ui.wait_closed("Layer Properties")

    def test_wait_closed_times_out_while_visible_even_if_disabled(self):
        self.ui.main.descendants.return_value = [fake_window("Save As", enabled=False)]
        with patch.object(driver.time, "monotonic", side_effect=[0, 1, driver.TIMEOUT]), \
                patch.object(driver.time, "sleep"), \
                self.assertRaisesRegex(TimeoutError, "Save As"):
            self.ui.wait_closed("Save As")
        self.assertEqual(self.ui.main.descendants.call_count, 2)

    def test_save_options_title(self):
        for title in ("Save Options", "Save Configuration"):
            self.assertRegex(title, driver.SAVE_OPTIONS_TITLE)
        self.assertNotRegex("Save As", driver.SAVE_OPTIONS_TITLE)

    def test_save_configuration_matches_ready_top_level_window(self):
        self.ui.app.windows.return_value = [
            fake_window("Save Configuration", 2, enabled=False),
            fake_window("Save Configuration", 3, visible=False),
            fake_window("Save Configuration - PNG", 4),
        ]
        self.assertIs(self.ui.find_dialog(driver.SAVE_OPTIONS_TITLE), self.ui.app.window.return_value)
        self.ui.app.window.assert_called_once_with(handle=4)

    def test_wildcard_skips_main_and_floating_tools(self):
        self.ui.main.descendants.return_value = [fake_window("Colors"), fake_window("Layers")]
        self.ui.app.windows.return_value = [
            fake_window("Paint.NET", 1), fake_window("History", 2), fake_window("Tools", 3),
        ]
        self.assertIsNone(self.ui.find_dialog(".*"))

    def test_confirmation_logs_all_new_children_once_and_scopes_click(self):
        old = fake_window("Existing")
        children = [old]
        self.ui.main.descendants.return_value = children
        previous = self.ui.dialog_snapshot()
        prompt = fake_window("Save", kind="Dialog")
        prompt.descendants.return_value = [fake_window("Cancel", kind="Button")]
        button = fake_window("Flatten", kind="Button")
        children.extend([prompt, fake_window("Another dialog", enabled=False)])
        timings = Mock()

        def poll(timeout, interval, find, op):
            self.assertIsNone(find())
            prompt.descendants.return_value.append(button)
            for label in ("Flatten selection", "flatten"):
                button.window_text.return_value = label
                self.assertIsNone(find())
            button.window_text.return_value = "Flatten"
            button.is_visible.return_value = False
            self.assertIsNone(find())
            button.is_visible.return_value = True
            button.is_enabled.return_value = False
            self.assertIsNone(find())
            button.is_enabled.return_value = True
            return find()

        timings.wait_until.side_effect = poll
        dialog = self.ui.main.child_window.return_value
        dialog.window_text.return_value = "Save"
        with patch.dict("sys.modules", {"pywinauto.timings": timings}), \
                patch.object(self.ui, "wait_closed") as closed:
            self.ui.confirm("Flatten", previous)
        self.assertNotIn("Existing", self.log.getvalue())
        for title in ("Save", "Another dialog"):
            self.assertEqual(self.log.getvalue().count(f"new child dialog title={title!r}"), 1)
        prompt.descendants.assert_called_with(control_type="Button")
        closed.assert_called_once_with("Save")
        dialog.child_window.return_value.click_input.assert_called_once()

    def test_has_filename_requires_visible_matching_type_and_id(self):
        for kind, auto_id, matches in (
            ("ComboBox", "1148", True),
            ("ComboBox", "FileNameControlHost", True),
            ("Edit", "1001", True),
            ("Edit", "1148", False),
            ("ComboBox", "1001", False),
            ("ComboBox", "FileTypeControlHost", False),
            ("Edit", "other", False),
        ):
            with self.subTest(kind=kind, auto_id=auto_id):
                dialog = fake_window("Save As")
                control = fake_window("", kind=kind)
                control.element_info.automation_id = auto_id
                dialog.descendants.side_effect = lambda control_type: (
                    [control] if control_type == kind else []
                )
                self.assertEqual(self.ui.has_filename(dialog), matches)
                control.is_visible.return_value = False
                self.assertFalse(self.ui.has_filename(dialog))

    def test_file_dialog_timeout_prints_new_dialog_at_full_depth(self):
        old = fake_window("Existing")
        self.ui.main.descendants.return_value = [old]
        previous = self.ui.dialog_snapshot()
        self.ui.main.descendants.return_value = [old, fake_window("Save As", kind="Dialog")]
        spec = self.ui.main.child_window.return_value
        spec.print_control_identifiers.side_effect = lambda: print("deep control")
        timings = Mock(TimeoutError=TimeoutError)
        timings.wait_until.side_effect = TimeoutError("lookup failed")
        with patch.dict("sys.modules", {"pywinauto.timings": timings}), \
                self.assertRaisesRegex(TimeoutError, "lookup failed"):
            self.ui.wait_file_dialog(previous)
        self.ui.main.child_window.assert_called_once_with(
            title="Save As", control_type="Dialog", visible_only=True, enabled_only=False,
        )
        spec.print_control_identifiers.assert_called_once_with()
        self.assertIn("deep control", self.stdout.getvalue())

    def test_child_file_dialog_without_top_level_window(self):
        popup, dialog = fake_window("Popup"), fake_window("Open")
        filename = Mock()
        filename.element_info.automation_id = "1148"
        dialog.descendants.return_value = [filename]
        previous = self.ui.dialog_snapshot()
        self.ui.main.descendants.return_value = [popup, dialog]
        self.ui.app.windows.return_value = [Mock(handle=1)]
        found = self.ui.find_dialog(".*", self.ui.has_filename, previous)
        self.assertIs(found, self.ui.main.child_window.return_value)
        self.assertEqual(self.ui.main.descendants.call_args_list, [call(), call()])
        dialog.descendants.assert_called_once_with(control_type="ComboBox")
        self.ui.main.child_window.assert_called_once_with(
            title="Open", control_type="Window", visible_only=True, enabled_only=True,
        )

    def test_top_level_file_dialog_requires_new_window_with_visible_filename_combo(self):
        old, popup, dialog = [fake_window("Open", n) for n in (4, 2, 3)]
        self.ui.app.windows.return_value = [old]
        previous = self.ui.dialog_snapshot()
        old.window_text.return_value = "Renamed"
        self.ui.app.windows.return_value = [old, popup, dialog]
        search, filename = Mock(), Mock()
        search.element_info.automation_id = "1149"
        filename.element_info.automation_id = "1148"
        popup.descendants.return_value = [search]
        dialog.descendants.return_value = [filename]
        filename.is_visible.return_value = False
        self.assertIsNone(self.ui.find_dialog(".*", self.ui.has_filename, previous))
        filename.is_visible.return_value = True
        found = self.ui.find_dialog(".*", self.ui.has_filename, previous)
        self.assertIs(found, self.ui.app.window.return_value)
        old.descendants.assert_not_called()
        dialog.descendants.assert_called_with(control_type="ComboBox")
        self.ui.app.window.assert_called_once_with(handle=3)

    def test_file_dialog_types_in_filename_edit_and_confirms_with_enter(self):
        path = Path("test folder/image (1)+2.png")
        for action, auto_id in (("Open", "1148"), ("Save", "FileNameControlHost")):
            with self.subTest(action=action):
                dialog = fake_window(action)
                combo = fake_window("", kind="ComboBox")
                combo.element_info.automation_id = auto_id
                dialog.descendants.return_value = [combo]
                edit = fake_window("", kind="Edit")
                edit.element_info.automation_id = "1001"
                combo.descendants.return_value = [edit]
                if action == "Save":
                    combo.descendants.return_value.insert(0, fake_window("", kind="Edit"))
                edit.get_value.return_value = str(path)
                with patch.object(self.ui, "wait_closed") as closed:
                    self.ui.file_dialog(dialog, path, action)
                dialog.child_window.assert_not_called()
                combo.descendants.assert_called_once_with(control_type="Edit")
                edit.set_edit_text.assert_not_called()
                keys = str(path.with_name("image {(}1{)}{+}2.png"))
                self.assertEqual(edit.method_calls, [
                    call.is_visible(), call.click_input(), call.type_keys("^a"),
                    call.type_keys("{DELETE}"), call.type_keys(keys, with_spaces=True),
                    call.get_value(), call.type_keys("{ENTER}"),
                ])
                expected_name = path.name if action == "Save" else None
                closed.assert_called_once_with(action, expected_name=expected_name)
                self.assertIn(f"file name before {action}: {str(path)!r}", self.log.getvalue())

    def test_file_dialog_checks_full_path_before_enter(self):
        path = Path("/test folder/image (1)+2.png")
        for action in ("Save", "Open"):
            for final in (str(path), path.name):
                with self.subTest(action=action, final=final):
                    dialog = fake_window(action)
                    edit = fake_window("", kind="Edit")
                    edit.element_info.automation_id = "1001"
                    dialog.descendants.side_effect = [[], [edit]]
                    edit.get_value.return_value = final
                    keys = str(path.with_name("image {(}1{)}{+}2.png"))
                    expected = [
                        call.is_visible(), call.click_input(), call.type_keys("^a"),
                        call.type_keys("{DELETE}"), call.type_keys(keys, with_spaces=True),
                        call.get_value(),
                    ]
                    if final == str(path):
                        self.ui.file_dialog(dialog, path, action)
                        expected.append(call.type_keys("{ENTER}"))
                    else:
                        with self.assertRaisesRegex(RuntimeError, "file name is .*expected"):
                            self.ui.file_dialog(dialog, path, action)
                    dialog.child_window.assert_not_called()
                    self.assertEqual(edit.method_calls, expected)

    def test_file_dialog_enters_path_in_standalone_edit(self):
        dialog = fake_window("Save As")
        edit = fake_window("", kind="Edit")
        edit.element_info.automation_id = "1001"
        dialog.descendants.side_effect = [[], [edit]]
        path = Path("test folder/image (1)+2.png")
        edit.get_value.return_value = str(path)
        self.ui.file_dialog(dialog, path, "Save")
        keys = str(path.with_name("image {(}1{)}{+}2.png"))
        edit.type_keys.assert_any_call(keys, with_spaces=True)

    def test_save_removes_and_logs_existing_target_before_save_as(self):
        with tempfile.TemporaryDirectory() as folder, \
                patch.dict("sys.modules", {"pywinauto.timings": Mock()}):
            path = Path(folder) / "pdn-normal.png"
            path.write_bytes(b"previous export")
            self.ui.main.type_keys.side_effect = TimeoutError("opening Save As")
            with self.assertRaisesRegex(TimeoutError, "opening Save As"):
                self.ui.save(path)
            self.ui.main.type_keys.assert_called_once_with("^+s")
            self.assertFalse(path.exists())
            self.assertIn(f"removed existing export {path}", self.log.getvalue())

    def test_save_confirms_delayed_overwrite_then_waits_for_save_as_to_close(self):
        for location in ("nested", "main", "top-level"):
            with self.subTest(location=location), patch.object(driver.time, "sleep") as sleep:
                save = fake_window("Save As", 2, enabled=False)
                prompt = fake_window("Confirm Save As", 3, kind="Dialog")
                no = fake_window("No", kind="Button")
                yes = fake_window("Yes", kind="Button")
                message = fake_window("pdn-normal.png already exists.\r\nDo you want to replace it?")
                prompt.descendants.side_effect = lambda control_type: (
                    [no, yes] if control_type == "Button" else [message]
                )
                # The prompt appears on the second poll. Save As lingers after Yes.
                top = [save, prompt] if location == "top-level" else [save]
                children = [prompt] if location == "main" else []
                self.ui.app.windows.side_effect = [[save], top, [save], []]
                self.ui.main.descendants.side_effect = [[], children, [], []]
                if location == "nested":
                    save.descendants.side_effect = [[], [prompt]]
                self.ui.wait_closed("Save As", expected_name="pdn-normal.png")
                self.assertEqual(sleep.call_count, 3)
                yes.click_input.assert_called_once()
                no.click_input.assert_not_called()
                self.assertIn("done click Yes on Confirm Save As", self.log.getvalue())

    def test_save_refuses_wrong_or_missing_overwrite_name(self):
        for text in ("bottom.png already exists.", "old-pdn-normal.png already exists.",
                     "pdn-normal.png already exists.txt already exists.", ""):
            with self.subTest(text=text):
                save = fake_window("Save As", 2, enabled=False)
                prompt = fake_window("Confirm Save As", 3, kind="Dialog")
                no = fake_window("&No", kind="Button")
                yes = fake_window("&Yes", kind="Button")
                prompt.descendants.side_effect = lambda control_type: (
                    [yes, no] if control_type == "Button" else [fake_window(text)]
                )
                self.ui.app.windows.return_value = [save, prompt]
                with self.assertRaisesRegex(RuntimeError, "refused unexpected overwrite"):
                    self.ui.wait_closed("Save As", expected_name="pdn-normal.png")
                no.click_input.assert_called_once()
                yes.click_input.assert_not_called()
                self.assertIn(f"Confirm Save As: {[text]!r}", self.log.getvalue())

    def test_single_layer_save_skips_flatten_and_undo(self):
        with patch.dict("sys.modules", {"pywinauto.timings": Mock()}), \
                patch.object(self.ui, "wait_file_dialog"), \
                patch.object(self.ui, "file_dialog"), \
                patch.object(self.ui, "wait_dialog") as config, \
                patch.object(self.ui, "wait_closed"), \
                patch.object(self.ui, "click"), \
                patch.object(self.ui, "confirm") as confirm, tempfile.TemporaryDirectory() as folder:
            self.ui.save(Path(folder) / "output.png", flatten=False)
        config.assert_called_once_with(driver.SAVE_OPTIONS_TITLE)
        config.return_value.child_window.return_value.click_input.assert_called_once()
        confirm.assert_not_called()
        self.assertEqual(self.ui.main.type_keys.call_args_list, [call("^+s")])

    def test_clean_identity_document_exits_without_discard_prompt(self):
        app = self.ui.app
        app.is_process_running.return_value = False
        self.ui.sources = ("edge.png",)
        with patch.object(self.ui, "confirm") as confirm:
            self.ui.close()
        confirm.assert_not_called()
        app.wait_for_process_exit.assert_called_once()

    def test_effect_close_waits_for_exit_after_window_closes(self):
        gui = Mock()
        gui.IsWindow.return_value = False
        self.ui.app.is_process_running.side_effect = [True, True, True, False]
        with patch.dict("sys.modules", {"win32gui": gui}), \
                patch.object(self.ui, "dialog_snapshot", side_effect=RuntimeError) as snapshot, \
                patch.object(driver.time, "sleep") as sleep:
            self.assertIs(self.ui.effect_close_prompt(set()), False)
        gui.IsWindow.assert_called_once_with(self.ui.main_handle)
        snapshot.assert_called_once()
        self.assertEqual(sleep.call_args_list, [call(0.2), call(0.2)])
        self.assertEqual(self.log.getvalue().splitlines(), ["main window closed; waiting for exit"])

    def test_effect_close_propagates_snapshot_error_with_live_window(self):
        gui = Mock()
        gui.IsWindow.return_value = True
        self.ui.app.is_process_running.return_value = True
        error = RuntimeError("snapshot failed")
        with patch.dict("sys.modules", {"win32gui": gui}), \
                patch.object(self.ui, "dialog_snapshot", side_effect=error), \
                self.assertRaises(RuntimeError) as raised:
            self.ui.effect_close_prompt(set())
        self.assertIs(raised.exception, error)

    def test_effect_close_times_out_if_process_outlives_window(self):
        gui = Mock()
        gui.IsWindow.return_value = False
        self.ui.app.is_process_running.return_value = True
        with patch.dict("sys.modules", {"win32gui": gui}), \
                patch.object(self.ui, "dialog_snapshot", side_effect=RuntimeError), \
                patch.object(driver.time, "monotonic", side_effect=[0, 0, driver.TIMEOUT]), \
                patch.object(driver.time, "sleep"), \
                self.assertRaisesRegex(TimeoutError, "waiting for Paint.NET exit or discard prompt"):
            self.ui.effect_close_prompt(set())

    def test_effect_source_reopens_only_on_change(self):
        with patch.object(self.ui, "open") as opened, patch.object(self.ui, "close") as closed:
            for name in ("edge.png", "edge.png", "ramp.png", "ramp.png"):
                self.ui.open_source(FIXTURES.parent / "effects" / name)
        self.assertEqual([Path(c.args[0].source).name for c in opened.call_args_list],
                         ["edge.png", "ramp.png"])
        self.assertEqual(closed.call_count, 2)

    def test_effect_menu_matches_whole_normalized_name_and_logs_missing_items(self):
        popup = fake_window("Adjustments")
        self.ui.app.windows.return_value = [popup]
        items = [fake_window(name, kind="MenuItem") for name in
                 ("Exposure...", "Highlights/Shadows Extra", "HIGHlights Shadows…")]
        popup.descendants.return_value = items
        with patch.object(driver, "TIMEOUT", 0):
            self.ui.click_menu("Highlights / Shadows")
            self.ui.click_menu("exposure")
            with self.assertRaises(LookupError):
                self.ui.click_menu("Tint")
        items[0].click_input.assert_called_once()
        items[1].click_input.assert_not_called()
        items[2].click_input.assert_called_once()
        for item in items:
            self.assertIn(item.window_text(), self.log.getvalue())

    def test_effect_controls_follow_headers_in_display_order(self):
        amount, first, reset = effect_row(" Amount ", 10, "2")
        threshold, second, other = effect_row("Threshold", 50, "0.00")
        panel = effect_node("configUIControl", threshold, amount)
        dialog = effect_node("configUIPanel", panel)
        self.assertEqual(driver.effect_controls(dialog),
                         [("Amount", first, reset), ("Threshold", second, other)])

    def test_effect_controls_require_edit_in_same_rows_number_box(self):
        header = effect_node("header", name="Mode")
        row = effect_node("", header, effect_node("dropdown", effect_node("", kind="Edit")))
        panel = effect_node("", row, effect_node("header", name="  "),
                            effect_node("numericUpDown", effect_node("", kind="Edit")))
        self.assertEqual(driver.effect_controls(panel, self.ui.write), [])
        self.assertEqual(self.log.getvalue().splitlines(), ["skipped non-numeric control Mode"])

    def test_effect_value_uses_value_pattern_then_window_text(self):
        edit = fake_window("1,5", kind="Edit")
        for text, expected in (("0.00", 0), ("1,5", 1.5), ("1,000.5", 1000.5),
                               ("1,000", 1000), ("-1.000,5", -1000.5)):
            with self.subTest(text=text):
                edit.iface_value.CurrentValue = text
                self.assertEqual(driver._effect_value(edit), expected)
        del edit.iface_value
        self.assertEqual(driver._effect_value(edit), 1.5)

    def test_effect_unknown_key_lists_labels(self):
        amount, edit, _ = effect_row("Amount", 0, "2")
        threshold, _, _ = effect_row("Threshold", 1, "0.00")
        job = driver.effect_jobs()[1]._replace(settings={"Radius": "max"})
        with self.assertRaisesRegex(LookupError, "Radius.*Amount.*Threshold"):
            driver.configure_effect(effect_node("", amount, threshold), job, StringIO())
        edit.click_input.assert_not_called()

    def test_dump_effect_dialog_logs_both_trees_and_tabs_until_focus_repeats(self):
        dialog = fake_window("Sharpen", 10)
        parent = dialog
        for kind in ("Pane", "Pane", "Pane", "Slider"):
            child = fake_window("", kind=kind)
            parent.children.return_value = [child]
            parent = child
        child.element_info.automation_id = "amount"
        child.element_info.element.CurrentIsKeyboardFocusable = True
        child.iface_range_value = Mock()
        del child.iface_value
        child.iface_toggle = None
        gui = Mock()
        gui.EnumChildWindows.side_effect = lambda hwnd, visit, arg: visit(11, arg)
        gui.GetClassName.return_value = "TrackBar"
        gui.GetWindowText.return_value = "Amount"
        gui.GetDlgCtrlID.return_value = 42
        gui.GetFocus.return_value = 0
        keyboard, defines = Mock(), Mock()
        automation = defines.IUIA.return_value.iuia
        first = Mock(CurrentControlType=50015, CurrentName="Amount", CurrentAutomationId="amount")
        automation.GetFocusedElement.side_effect = [first, Mock(), first]
        automation.CompareElements.side_effect = lambda a, b: a is b
        modules = {"win32gui": gui, "pywinauto.keyboard": keyboard,
                   "pywinauto.uia_defines": defines}
        with patch.dict("sys.modules", modules), \
                patch.object(driver, "_foreground_focus", return_value=11):
            driver.dump_effect_dialog(dialog, self.ui.write)
        self.assertEqual(self.log.getvalue(), self.stdout.getvalue())
        for fragment in ("Effect dialog: UIA", "depth=4 control_type=Slider", "auto_id='amount'",
                         "is_keyboard_focusable=True", "patterns=['RangeValue', 'Invoke']",
                         "Effect dialog: Win32", "handle=11 class='TrackBar' text='Amount' id=42",
                         "Effect dialog: Tab order", "tab=1 control_type=50015 name='Amount'",
                         "tab=3 GetGUIThreadInfo handle=11 class='TrackBar'"):
            self.assertIn(fragment, self.log.getvalue())
        dialog.set_focus.assert_called_once_with()
        self.assertEqual(keyboard.send_keys.call_args_list, [call("{TAB}")] * 3)
        dialog.type_keys.assert_not_called()

        automation.GetFocusedElement.side_effect = None
        automation.CompareElements.side_effect = None
        automation.CompareElements.return_value = False
        keyboard.reset_mock()
        with patch.dict("sys.modules", modules), \
                patch.object(driver, "_foreground_focus", return_value=11):
            driver.dump_effect_dialog(dialog, self.ui.write)
        self.assertEqual(keyboard.send_keys.call_args_list, [call("{TAB}")] * 20)

    def test_effect_limits_and_numeric_setting_read_back_after_tab(self):
        cases = (("min", "-999999999", -5), ("max", "999999999", 10),
                 (1.25, "1.25", 1.25), (1.25, "1.25", 1.2500005))
        for setting, typed, value in cases:
            with self.subTest(setting=setting):
                first, tint, _ = effect_row("tINT (%)", 0, "0.00")
                second, temp, _ = effect_row("Temperature:", 1, "2")
                dialog = effect_node("configUIControl", first, second)
                job = driver.effect_jobs()[-1]._replace(settings={"Tint": setting})
                report = StringIO()

                def on_key(key):
                    if key == "{TAB}":
                        tint.iface_value.CurrentValue = str(value)
                        temp.iface_value.CurrentValue = "3"

                tint.type_keys.side_effect = on_key
                driver.configure_effect(dialog, job, report, self.ui.write)
                self.assertEqual(report.getvalue().splitlines(), [
                    f"| `{job.filename}` | tINT (%) | 0 | {value} |",
                    f"| `{job.filename}` | Temperature: | 2 |  |",
                ])
                self.assertIn(f"tINT (%): default 0, set {setting} -> {value}", self.log.getvalue())
                temp.type_keys.assert_not_called()
                tint.click_input.assert_called_once_with()
                self.assertEqual(tint.type_keys.call_args_list,
                                 [call("^a"), call(typed), call("{TAB}")])

    def test_effect_lookup_and_read_back_fail_before_ok(self):
        job = driver.effect_jobs()[1]._replace(settings={"Amount": 2})
        for label, error in (("Radius", LookupError), ("Amount", RuntimeError)):
            row, _, _ = effect_row(label, 0, "1")
            dialog = effect_node("EffectConfigForm", row, kind="Window", name="Sharpen")
            dialog.print_control_identifiers.side_effect = lambda: print("dialog tree")
            with patch.object(self.ui, "click_menu") as click, \
                    patch.dict("sys.modules", {"win32gui": None}), \
                    patch.object(self.ui, "wait_dialog", return_value=dialog), \
                    self.assertRaises(error):
                self.ui.apply_effect(job, StringIO())
            self.assertEqual(click.call_args_list, [call("Effects"), call("Photo"), call("Sharpen")])
            dialog.child_window.assert_not_called()
        self.assertEqual(self.log.getvalue().count("dialog tree"), 2)
        self.assertEqual(self.stdout.getvalue().count("Effect dialog: UIA"), 2)

    def test_save_as_uses_same_file_dialog_lookup(self):
        for available in ("host", "title", None):
            with self.subTest(available=available):
                self._check_save_as(available)

    def _check_save_as(self, available):
        self.ui.app.windows.return_value = [Mock(handle=1)]
        with tempfile.TemporaryDirectory() as folder, \
                patch.dict("sys.modules", {"pywinauto.timings": Mock()}), \
                patch.object(self.ui, "wait_dialog") as config, \
                patch.object(self.ui, "wait_file_dialog") as wait, \
                patch.object(self.ui, "file_dialog") as submit, \
                patch.object(self.ui, "wait_closed") as closed, \
                patch.object(self.ui, "confirm"), \
                patch.object(self.ui, "click") as click:
            config.return_value.window_text.return_value = "Save Configuration - PNG"
            path = Path(folder) / "output.png"
            host, title = Mock(), Mock()
            host.exists.return_value = available == "host"
            title.exists.return_value = available == "title"
            dialog = wait.return_value
            dialog.child_window.side_effect = [host, title]
            self.ui.save(path)
            wait.assert_called_once_with(set())
            submit.assert_called_once_with(dialog, path, "Save")
            config.assert_called_once_with(driver.SAVE_OPTIONS_TITLE)
            closed.assert_called_once_with("Save Configuration - PNG")
            lookups = [call(control_type="ComboBox", auto_id="FileTypeControlHost")]
            if available != "host":
                lookups.append(call(control_type="ComboBox", title_re="Save as type.*"))
            self.assertEqual(dialog.child_window.call_args_list, lookups)
            if available:
                (host if available == "host" else title).expand.assert_called_once()
                click.assert_called_once_with("ListItem", r".*\*\.png\b")
            else:
                click.assert_not_called()
                self.assertIn("file type not set", self.log.getvalue())

    def test_import_uses_menu_letters_and_logs_actual_title(self):
        keyboard = Mock()
        self.ui.app.windows.return_value = [Mock(handle=1)]
        layers = self.ui.main.child_window.return_value
        layers.element_info.element.CurrentAccessKey = "Alt+A"
        item = Mock()
        item.element_info.element.CurrentAccessKey = "B"
        dialog = Mock()
        dialog.window_text.return_value = "Choose image"
        combo = fake_window("", kind="ComboBox")
        combo.element_info.automation_id = "1148"
        dialog.descendants.return_value = [combo]
        edit = fake_window("", kind="Edit")
        edit.get_value.return_value = str(FIXTURES / "top.png")
        combo.descendants.return_value = [edit]
        with patch.dict("sys.modules", {"pywinauto.keyboard": keyboard}), \
                patch.object(self.ui, "wait_visible", return_value=item), \
                patch.object(self.ui, "wait_file_dialog", return_value=dialog) as wait:
            self.ui.import_layer(driver.Layer("top.png"))
        self.ui.main.set_focus.assert_called_once()
        self.assertEqual(keyboard.send_keys.call_args_list, [
            call("{VK_MENU}"), call("a", vk_packet=False), call("b", vk_packet=False),
        ])
        wait.assert_called_once_with(set())
        layers.click_input.assert_not_called()
        self.assertIn("import dialog title='Choose image'", self.log.getvalue())

    def test_late_dialog_is_not_dismissed_or_opened_twice(self):
        keyboard = Mock()
        self.ui.app.windows.return_value = []
        layers = self.ui.main.child_window.return_value
        layers.element_info.element.CurrentAccessKey = "L"
        item = Mock()
        item.element_info.element.CurrentAccessKey = "I"
        with patch.dict("sys.modules", {"pywinauto.keyboard": keyboard}), \
                patch.object(self.ui, "wait_visible", return_value=item), \
                patch.object(self.ui, "wait_file_dialog", side_effect=TimeoutError), \
                patch.object(self.ui, "find_dialog") as late:
            self.assertIs(self.ui.open_import(), late.return_value)
        keyboard.send_keys.assert_called_with("i", vk_packet=False)
        layers.click_input.assert_not_called()

    def test_missing_access_key_falls_back_to_clicks(self):
        keyboard = Mock()
        self.ui.app.windows.return_value = []
        layers = self.ui.main.child_window.return_value
        layers.element_info.element.CurrentAccessKey = ""
        with patch.dict("sys.modules", {"pywinauto.keyboard": keyboard}), \
                patch.object(self.ui, "click") as click, \
                patch.object(self.ui, "wait_file_dialog") as wait:
            self.assertIs(self.ui.open_import(), wait.return_value)
        layers.click_input.assert_called_once()
        click.assert_called_once_with("MenuItem", "Import from File")
        self.assertIn("Paint.NET top-level windows", self.log.getvalue())


class ExportTests(unittest.TestCase):
    def cli(self, out, *options):
        argv = ["paintnet_export.py", "--pdn", "pdn", "--fixtures", str(FIXTURES),
                "--out", str(out), *options]
        with patch("sys.argv", argv):
            return driver.main()

    def test_blend_cli_runs_original_jobs(self):
        for options in ([], ["--set", "blend"]):
            with tempfile.TemporaryDirectory() as folder, patch.object(driver, "PaintNet") as ui, \
                    patch.object(driver, "check_png", return_value=(0, 0)):
                self.assertEqual(self.cli(folder, *options), 0)
                self.assertEqual([c.args[0] for c in ui.return_value.export.call_args_list],
                                 driver.jobs())
                ui.return_value.apply_effect.assert_not_called()

    def test_effects_requires_fixture_folder(self):
        with patch("sys.stderr", new_callable=StringIO) as log, self.assertRaises(SystemExit) as error:
            self.cli("unused", "--set", "effects")
        self.assertEqual(error.exception.code, 2)
        self.assertIn("--effect-fixtures", log.getvalue())

    def test_effects_stop_on_blend_failure(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(driver, "PaintNet") as ui, \
                patch.object(driver, "check_png", return_value=(1, 1)):
            self.assertEqual(self.cli(folder, "--set", "effects", "--effect-fixtures", "fx"), 1)
            self.assertEqual(ui.return_value.export.call_count, 18)
            ui.return_value.open_source.assert_not_called()
            ui.return_value.apply_effect.assert_not_called()

    def test_effects_identity_and_export_order(self):
        fixtures = FIXTURES.parent / "effects"
        for pixel in ((1, 2, 3, 128), (1, 2, 3, 0), (1, 2, 4, 128)):
            with self.subTest(pixel=pixel), tempfile.TemporaryDirectory() as folder, \
                    patch.object(driver, "PaintNet") as ui, \
                    patch.object(driver, "check_png", return_value=(0, 0)), \
                    patch.object(driver, "png_pair") as pair:
                original, saved = Mock(), Mock()
                original.getdata.return_value = [(255, 0, 255, 0), (1, 2, 3, 128)]
                saved.getdata.return_value = [(0, 0, 0, 0), pixel]
                pair.return_value = original, saved
                result = self.cli(folder, "--set", "effects", "--effect-fixtures", str(fixtures))
                paint = ui.return_value
                self.assertEqual(paint.export.call_count, 18)
                if pixel != (1, 2, 3, 128):
                    self.assertEqual(result, 1)
                    paint.apply_effect.assert_not_called()
                    continue
                self.assertEqual(result, 0)
                self.assertEqual(pair.call_count, 2)
                self.assertIn("1 alpha-0 pixels", str(paint.step.call_args_list))
                jobs = driver.effect_jobs()
                readme = (fixtures / "paintnet/README.md").read_text(encoding="utf-8")
                self.assertEqual(len(jobs), 11)
                self.assertEqual([job.filename for job in jobs],
                                 re.findall(r"`(fx-[a-z-]+\.png)`", readme))
                fx = Path(folder).resolve() / "fx"
                report = (fx / "effects.md").read_text()
                headings = re.findall(r"^## (.*)$", report, re.M)
                self.assertEqual(report.count("| File | Control | Default | Applied |"),
                                 len(headings))
                self.assertEqual(headings, ["Sharpen", "Highlights / Shadows",
                                            "Exposure", "Temperature / Tint"])
                expected = []
                for job in jobs:
                    expected.extend([call.save(fx / job.filename, flatten=False), call.undo_effect()])
                self.assertEqual([c for c in paint.method_calls if c[0] in ("save", "undo_effect")][2:],
                                 expected)
                self.assertEqual([c.args[0] for c in paint.apply_effect.call_args_list], jobs)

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
