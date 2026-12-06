"""Tests for the pure parts of tools/memory_probe.py: the process tree, the sums, the isolated
environment and the test notes. Nothing is started.

Run: py -3 -m unittest discover tools
"""
import contextlib
import io
import json
import os
import shutil
import sys
import unittest
from pathlib import Path

import memory_probe as probe


# Where a debug build lies; the path checks need no file there.
DEBUG_EXE = probe.ROOT / "src-tauri" / "target" / "debug" / "hangar-note.exe"


def proc(pid, parent, name="msedgewebview2.exe", command="", ws=0, private=0, pws=0):
    return probe.Process(pid, parent, name, command, ws, private, pws)


class TreeTest(unittest.TestCase):
    def test_takes_the_app_and_all_its_descendants_only(self):
        processes = [
            proc(1, 0, "explorer.exe"),
            proc(10, 1, "hangar-note.exe"),
            proc(11, 10),
            proc(12, 11, command="x --type=renderer"),
            proc(13, 11, command="x --type=gpu-process"),
            proc(20, 1, "hangar-note.exe"),
            proc(21, 20),
        ]
        self.assertEqual(sorted(p.pid for p in probe.tree(processes, 10)), [10, 11, 12, 13])
        self.assertEqual(probe.tree(processes, 99), [])

    def test_a_process_that_names_itself_as_parent_ends_the_walk(self):
        processes = [proc(5, 5, "hangar-note.exe"), proc(6, 5)]
        self.assertEqual(sorted(p.pid for p in probe.tree(processes, 5)), [5, 6])


class SummaryTest(unittest.TestCase):
    def test_sums_in_total_and_per_process_type(self):
        processes = [
            proc(10, 0, "hangar-note.exe", ws=10, private=5, pws=4),
            proc(11, 10, command="msedgewebview2.exe --embedded-browser-webview=1", ws=100,
                 private=50, pws=40),
            proc(12, 11, command="msedgewebview2.exe --type=renderer --x", ws=200, private=80,
                 pws=70),
            proc(13, 11, command="msedgewebview2.exe --type=renderer", ws=20, private=8, pws=7),
            proc(14, 11, command="--type=utility --utility-sub-type=network", ws=1, private=1,
                 pws=1),
        ]
        summary = probe.summarize(processes)
        self.assertEqual(summary["processes"], 5)
        self.assertEqual(summary["total"],
                         {"working_set": 331, "private_bytes": 144, "private_working_set": 122})
        self.assertEqual(summary["by_type"]["renderer"],
                         {"count": 2, "working_set": 220, "private_bytes": 88,
                          "private_working_set": 77})
        self.assertEqual(set(summary["by_type"]), {"app", "browser", "renderer", "utility"})


class IsolationTest(unittest.TestCase):
    def setUp(self):
        self.work = probe.WORK / "unit-isolation"
        shutil.rmtree(self.work, ignore_errors=True)

    def tearDown(self):
        shutil.rmtree(self.work, ignore_errors=True)

    def test_every_folder_lies_in_the_test_folder(self):
        env = probe.isolated_env({"PATH": "x", "HANGAR_NOTE_HUB_CLOSE_AFTER_SECS": "1"},
                                 self.work, None)
        self.assertEqual(Path(env["HANGAR_NOTE_NOTES_ROOT"]), self.work.resolve() / "notes")
        self.assertEqual(Path(env["HANGAR_NOTE_DATA_DIR"]), self.work.resolve() / "data")
        self.assertNotIn("HANGAR_NOTE_HUB_CLOSE_AFTER_SECS", env)
        self.assertEqual(env["PATH"], "x")
        env = probe.isolated_env({}, self.work, 10)
        self.assertEqual(env["HANGAR_NOTE_HUB_CLOSE_AFTER_SECS"], "10")

    def test_refuses_a_folder_outside_the_test_folder(self):
        with self.assertRaises(ValueError):
            probe.isolated_env({}, probe.ROOT / "elsewhere", None)
        with self.assertRaises(ValueError):
            probe.isolated_env({}, probe.WORK / ".." / ".." / "x", None)

    def test_writes_notes_with_the_first_ones_on_the_desktop(self):
        ids = probe.write_notes(self.work / "notes", 3, 2)
        folder = json.loads((self.work / "notes" / "general" / "folder.json").read_text("utf-8"))
        self.assertEqual([entry["id"] for entry in folder["notes"]], ids)
        for entry in folder["notes"]:
            self.assertTrue((self.work / "notes" / "general" / entry["file"]).is_file())
        meta = json.loads((self.work / "notes" / ".hangar-note-meta.json").read_text("utf-8"))
        self.assertEqual(sorted(meta["notes"]["general"]), sorted(ids[:2]))
        self.assertTrue(all(look["open"] for look in meta["notes"]["general"].values()))


class ScenarioTest(unittest.TestCase):
    def test_the_four_scenarios_of_the_measurement(self):
        self.assertEqual(list(probe.SCENARIOS), ["S2", "S3", "S7", "S5"])
        self.assertEqual(probe.SCENARIOS["S5"].on_desktop, 5)
        self.assertTrue(probe.SCENARIOS["S7"].close_hub)
        self.assertGreater(probe.SCENARIOS["S7"].wait_after_close,
                           probe.SCENARIOS["S7"].close_after)
        # S3 measures the hidden notes area before its wait runs out.
        self.assertGreater(probe.SCENARIOS["S3"].close_after, probe.SCENARIOS["S3"].wait_after_close)


class RefusalTest(unittest.TestCase):
    def test_refuses_while_any_hangar_note_runs(self):
        self.assertIsNone(probe.refusal([proc(1, 0, "hangar.exe"), proc(2, 1)]))
        reason = probe.refusal([proc(1, 0), proc(42, 0, "Hangar-Note.EXE")])
        self.assertIsNotNone(reason)
        self.assertIn("42", reason)


class SnapshotTest(unittest.TestCase):
    """The snapshot is the safety net for the person's own data: whatever it cannot read is a
    refusal, never an empty list that lets a run start beside a running app."""

    def row(self, pid, name="hangar-note.exe", command=""):
        return {"pid": pid, "parent": 0, "name": name, "command": command, "working_set": 1,
                "private_bytes": 1, "private_working_set": 1}

    def test_output_in_another_code_page_is_read_leniently(self):
        # A user folder with "ü" as code page 850 writes it (0x81): not UTF-8.
        raw = json.dumps([self.row(7, "python.exe", "C:/Users/Jrgen"), self.row(42)])
        raw = raw.encode("ascii").replace(b"Jrgen", b"J\x81rgen")
        with self.assertRaises(UnicodeDecodeError):
            raw.decode("utf-8")
        processes = probe.parse_snapshot(probe.decode_output(raw), own_pid=7)
        self.assertEqual([p.pid for p in processes], [7, 42])
        self.assertIn("rgen", processes[0].command)
        self.assertIsNotNone(probe.refusal(processes))

    def test_a_single_process_arrives_as_a_list(self):
        raw = json.dumps(self.row(7, "python.exe"))
        self.assertEqual([p.pid for p in probe.parse_snapshot(raw, own_pid=7)], [7])

    def test_what_cannot_be_read_is_an_error_not_an_empty_list(self):
        for raw in ["", "   ", "[]", "null", "not json", '{"pid": 1}', '"text"', "[1]",
                    json.dumps([self.row(8, "python.exe")])]:
            with self.assertRaises(probe.SnapshotError, msg=raw):
                probe.parse_snapshot(raw, own_pid=7)

    def test_main_refuses_when_the_snapshot_fails(self):
        def failing():
            raise probe.SnapshotError("no processes listed")

        stderr = io.StringIO()
        original = probe.snapshot
        probe.snapshot = failing
        try:
            with contextlib.redirect_stderr(stderr):
                code = probe.main(["--exe", str(DEBUG_EXE), "--label", "x", "--scenarios", "S2"])
        finally:
            probe.snapshot = original
        self.assertEqual(code, 3)
        self.assertIn("no processes listed", stderr.getvalue())

    @unittest.skipUnless(sys.platform == "win32", "PowerShell on Windows")
    def test_the_real_snapshot_lists_this_process(self):
        self.assertIn(os.getpid(), [p.pid for p in probe.snapshot()])


class PowerShellValuesTest(unittest.TestCase):
    def test_the_close_script_reads_its_values_from_the_environment_only(self):
        self.assertIn("$env:PROBE_PID", probe.POWERSHELL_CLOSE_HUB)
        self.assertIn("$env:PROBE_TITLE", probe.POWERSHELL_CLOSE_HUB)
        self.assertNotIn("$args", probe.POWERSHELL_CLOSE_HUB)
        self.assertEqual(probe.close_hub_values(42, "Hangar Note"),
                         {"PROBE_PID": "42", "PROBE_TITLE": "Hangar Note"})

    @unittest.skipUnless(sys.platform == "win32", "PowerShell on Windows")
    def test_a_value_with_spaces_arrives_whole_and_never_runs(self):
        for value in ["Hangar Note", "a; Write-Output marker-ran-7c1", "$(Write-Output x) 'q'"]:
            out = probe.powershell("Write-Output $env:PROBE_TITLE", {"PROBE_TITLE": value})
            self.assertEqual(out.strip(), value)


class LabelTest(unittest.TestCase):
    def test_only_plain_labels_name_files(self):
        for good in ["before", "after", "run_2", "a-b", "x" * 40]:
            self.assertTrue(probe.valid_label(good), good)
        for bad in ["", "../x", "..", "a/b", "a\\b", "C:x", "a b", "x" * 41, "é"]:
            self.assertFalse(probe.valid_label(bad), bad)

    def test_a_label_that_leaves_the_test_folder_stops_before_anything_is_written(self):
        outside = probe.WORK.parent / "x"
        before = set(probe.WORK.parent.iterdir()) if probe.WORK.parent.exists() else set()
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            code = probe.main(["--exe", "missing.exe", "--label", "../x"])
        self.assertEqual(code, 2)
        self.assertIn("--label", stderr.getvalue())
        self.assertFalse(outside.exists())
        after = set(probe.WORK.parent.iterdir()) if probe.WORK.parent.exists() else set()
        self.assertEqual(after, before)
        with self.assertRaises(ValueError):
            probe.run(Path("missing.exe"), probe.SCENARIOS["S2"], "../x", 0)
        self.assertFalse(outside.exists())


class DebugBuildTest(unittest.TestCase):
    """Only a debug build honors the isolated folders; any other build would use the real data."""

    def test_only_a_debug_build_of_this_repository_is_started(self):
        target = probe.ROOT / "src-tauri" / "target"
        for good in [DEBUG_EXE, target / "check" / "debug" / "hangar-note.exe",
                     target / "x86_64-pc-windows-msvc" / "debug" / "Hangar-Note.exe"]:
            self.assertIsNone(probe.debug_build_problem(good), good)
        for bad in [target / "release" / "hangar-note.exe",
                    probe.ROOT / "debug" / "hangar-note.exe",
                    target / "debug" / "other.exe",
                    target / "debug" / ".." / "release" / "hangar-note.exe",
                    Path("C:/Program Files/Hangar Note/debug/hangar-note.exe")]:
            self.assertIsNotNone(probe.debug_build_problem(bad), bad)

    def test_main_refuses_a_release_build_before_anything_starts(self):
        def never():
            raise AssertionError("no snapshot may be taken")

        stderr = io.StringIO()
        original = probe.snapshot
        probe.snapshot = never
        try:
            with contextlib.redirect_stderr(stderr):
                code = probe.main(["--exe", str(probe.ROOT / "src-tauri" / "target" / "release" /
                                                "hangar-note.exe"), "--label", "x"])
        finally:
            probe.snapshot = original
        self.assertEqual(code, 2)
        self.assertIn("debug build", stderr.getvalue())


class MarkerTest(unittest.TestCase):
    def test_the_marker_is_the_one_the_core_requires(self):
        access = (probe.ROOT / "crates" / "hangar-note-core" / "src" / "access.rs").read_text(
            "utf-8")
        self.assertIn(f'pub const TEST_DATA_MARKER: &str = "{probe.TEST_DATA_MARKER}";', access)


if __name__ == "__main__":
    unittest.main()
