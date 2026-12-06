"""Tests for the pure parts of tools/new_note_probe.py: the isolated environment, the window
titles it counts and the summary. Nothing is started.

Run: py -3 -m unittest discover tools
"""
import contextlib
import io
import json
import os
import shutil
import unittest
from pathlib import Path

import new_note_probe as probe


class IsolationTest(unittest.TestCase):
    def setUp(self):
        self.work = probe.WORK / "unit-isolation"
        shutil.rmtree(self.work, ignore_errors=True)

    def tearDown(self):
        shutil.rmtree(self.work, ignore_errors=True)

    def test_every_folder_lies_in_the_test_folder(self):
        env = probe.isolated_env({"PATH": "x", "HANGAR_NOTE_HUB_CLOSE_AFTER_SECS": "1"}, self.work)
        self.assertEqual(Path(env["HANGAR_NOTE_NOTES_ROOT"]), self.work.resolve() / "notes")
        self.assertEqual(Path(env["HANGAR_NOTE_DATA_DIR"]), self.work.resolve() / "data")
        self.assertNotIn("HANGAR_NOTE_HUB_CLOSE_AFTER_SECS", env)
        self.assertEqual(env["PATH"], "x")

    def test_refuses_a_folder_outside_the_test_folder(self):
        for outside in [probe.ROOT / "tests" / ".tmp" / "memory" / "x", probe.WORK, Path.home()]:
            with self.assertRaises(ValueError):
                probe.isolated_env({}, outside)

    def test_prepares_an_empty_root_and_a_marked_data_folder(self):
        probe.prepare(self.work)
        self.assertEqual(list((self.work / "notes").iterdir()), [])
        self.assertTrue((self.work / "data" / probe.memory_probe.TEST_DATA_MARKER).is_file())
        settings = json.loads((self.work / "data" / "settings.json").read_text("utf-8"))
        self.assertEqual(settings, {"version": 1, "newNoteShortcut": "off"})


class TitleTest(unittest.TestCase):
    def test_counts_sticky_notes_only(self):
        self.assertTrue(probe.is_sticky_title("Notiz · Hangar Note"))
        self.assertTrue(probe.is_sticky_title("Einkaufen · Hangar Note"))
        self.assertFalse(probe.is_sticky_title("Hangar Note"))
        self.assertFalse(probe.is_sticky_title(" · Hangar Note"))
        self.assertFalse(probe.is_sticky_title("Notiz - Hangar Note"))


class RunningTest(unittest.TestCase):
    def test_finds_the_app_in_the_tasklist_csv(self):
        listed = ('"hangar-note.exe","4242","Console","1","45.120 K"\r\n'
                  '"Hangar-Note.EXE","17","Console","1","1 K"\r\n'
                  '"other.exe","5","Console","1","1 K"\r\n')
        self.assertEqual(probe.running_pids(listed), [4242, 17])
        none = "INFO: No tasks are running which match the specified criteria."
        self.assertEqual(probe.running_pids(none), [])
        self.assertEqual(probe.running_pids(""), [])
        notice = "INFORMATION: Es werden keine Tasks mit den angegebenen Kriterien ausgef�hrt."
        self.assertEqual(probe.running_pids(notice), [])

    def test_a_row_it_cannot_read_is_an_error_not_nothing(self):
        for listed in ['"hangar-note.exe"', '"hangar-note.exe","x","Console"',
                       '"other.exe","4242","Console"\r\n"hangar-note.exe",""']:
            with self.assertRaises(ValueError, msg=listed):
                probe.running_pids(listed)

    def test_refuses_when_tasklist_fails_or_answers_oddly(self):
        original = probe.subprocess.run
        answers = [
            probe.subprocess.CalledProcessError(1, "tasklist"),
            FileNotFoundError("tasklist"),
            probe.subprocess.CompletedProcess([], 0, stdout=b'"hangar-note.exe","x"'),
        ]
        try:
            for answer in answers:
                def fake(*_args, answer=answer, **_kwargs):
                    if isinstance(answer, BaseException):
                        raise answer
                    return answer

                probe.subprocess.run = fake
                reason = probe.refusal()
                self.assertIsNotNone(reason, answer)
                self.assertIn("not starting", reason)
            probe.subprocess.run = lambda *_a, **_k: probe.subprocess.CompletedProcess(
                [], 0, stdout=b'"hangar-note.exe","4242","Console","1","45\xff K"\r\n')
            self.assertIn("4242", probe.refusal() or "")
        finally:
            probe.subprocess.run = original


class SystemProgramTest(unittest.TestCase):
    def test_windows_programs_are_named_by_their_full_path(self):
        root = os.environ.get("SystemRoot") or r"C:\Windows"
        system32 = Path(root, "System32")
        for name in ["tasklist.exe", "taskkill.exe"]:
            path = Path(probe.memory_probe.system_program(name))
            self.assertTrue(path.is_absolute())
            self.assertEqual(path.parent, system32)
        powershell = Path(probe.memory_probe.system_program(*probe.memory_probe.POWERSHELL_EXE))
        self.assertEqual(powershell, system32 / "WindowsPowerShell" / "v1.0" / "powershell.exe")


class DebugBuildTest(unittest.TestCase):
    def test_main_refuses_a_release_build_before_anything_starts(self):
        original = probe.refusal

        def never():
            raise AssertionError("nothing may be looked up or started")

        probe.refusal = never
        stderr = io.StringIO()
        try:
            with contextlib.redirect_stderr(stderr):
                code = probe.main(["--exe", str(probe.ROOT / "src-tauri" / "target" / "release" /
                                                "hangar-note.exe"), "--runs", "1"])
        finally:
            probe.refusal = original
        self.assertEqual(code, 2)
        self.assertIn("debug build", stderr.getvalue())


class SummaryTest(unittest.TestCase):
    def test_median_minimum_and_maximum_in_whole_ms(self):
        self.assertEqual(probe.summary([310.4, 280.6, 905.2]),
                         {"runs": 3, "median_ms": 310, "min_ms": 281, "max_ms": 905})
        self.assertEqual(probe.summary([100.0, 200.0]),
                         {"runs": 2, "median_ms": 150, "min_ms": 100, "max_ms": 200})
        self.assertEqual(probe.summary([]), {"runs": 0})


if __name__ == "__main__":
    unittest.main()
