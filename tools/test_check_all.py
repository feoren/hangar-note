"""Tests of tools/check_all.py: its rules, and that it runs what CI runs."""

import io
import re
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import check_all

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
CHECK_JOB = WORKFLOW.split("\n  linux-bundle:")[0]
# The real one; the tests of the container replace it.
REMOVE_CONTAINER = check_all.remove_container
SCRIPT = check_all.LINUX_SCRIPT.read_text(encoding="utf-8")


# What the job runs to prepare a runner; check_all.py has it from the machine or the image.
SETUP = [
    "sudo apt-get ",
    "choco install llvm ",
    "echo 'LIBCLANG_PATH=",
    "cmake --version",
    "command -v cmake ",
    "pnpm install --frozen-lockfile",
]


def run_lines():
    """Every command of CI's job "check", from one-line and from block `run:` keys."""
    commands = []
    block = None
    for line in CHECK_JOB.replace("\\\n", " ").splitlines():
        indent = len(line) - len(line.lstrip())
        if block is not None:
            if not line.strip() or indent > block:
                commands += [line.strip()] if line.strip() else []
                continue
            block = None
        key = re.match(r"^\s*(?:- )?run: (.+)$", line)
        if key and key[1] in ("|", "|-", ">", ">-"):
            block = indent
        elif key:
            commands.append(key[1])
    return commands


def ci_commands():
    """The checks among them: whatever is no known setup."""
    return [each for each in run_lines()
            if not each.startswith(tuple(SETUP)) and not each.startswith("python ")]


class SameAsCiTest(unittest.TestCase):
    def test_the_workflow_is_read(self):
        # A new command in CI ends up here or among the checks below, never unnoticed.
        self.assertEqual(len(ci_commands()), 10)
        self.assertEqual(len([each for each in run_lines() if each.startswith("python ")]), 2)
        for setup in SETUP:
            self.assertTrue(any(each.startswith(setup) for each in run_lines()), setup)

    def test_windows_runs_every_check(self):
        here = [" ".join(command) for group in check_all.windows_steps() for _, command in group]
        for command in ci_commands():
            self.assertIn(command, here)
        python = [line for line in here if line.startswith(check_all.sys.executable)]
        for arguments in [each[len("python "):] for each in run_lines()
                          if each.startswith("python ")]:
            self.assertTrue(any(line.endswith(arguments) for line in python), arguments)

    def test_linux_runs_every_check(self):
        script = SCRIPT.replace("$core", check_all.CORE).replace("$app", check_all.APP)
        here = re.findall(r"^step linux-\S+ (.+)$", script, re.MULTILINE)
        for command in ci_commands():
            self.assertIn(command, here)

    def test_the_image_has_the_packages_of_ci(self):
        packages = re.search(r"Linux dependencies.*?apt-get install -y (.+?)\n\n", CHECK_JOB,
                             re.DOTALL)[1].replace("\\", " ").split()
        image = (check_all.DOCKER_FOLDER / "Dockerfile").read_text(encoding="utf-8").split()
        self.assertGreater(len(packages), 10)
        self.assertEqual([each for each in packages if each not in image], [])


class ResultsTest(unittest.TestCase):
    def test_a_reported_step_is_read(self):
        self.assertEqual(check_all.parse_result("@@ linux-test 1 42\r\n"), ("linux-test", 1, 42))
        self.assertIsNone(check_all.parse_result("test @@ linux-test 0 1"))

    def test_a_step_that_never_reported_is_a_problem(self):
        self.assertEqual(check_all.problems(["a", "b", "c"], {"a": 0, "b": 1}), ["b", "c"])
        self.assertEqual(check_all.problems(["a"], {"a": 0}), [])

    def test_every_step_of_the_script_is_expected_once(self):
        names = check_all.container_steps()
        self.assertIn("macos-app-clippy", names)
        self.assertEqual(len(names), len(set(names)))


class FakeProcess:
    """A container that takes the project and prints `output`."""

    def __init__(self, output=b"", code=0):
        self.stdin = io.BytesIO()
        self.stdout = io.BytesIO(output)
        self.code = code
        self.killed = False

    def wait(self):
        return self.code

    def kill(self):
        self.killed = True


class ContainerTest(unittest.TestCase):
    def setUp(self):
        base = ROOT / "tests" / ".tmp"
        base.mkdir(parents=True, exist_ok=True)
        folder = tempfile.TemporaryDirectory(dir=base)
        self.addCleanup(folder.cleanup)
        self.base = Path(folder.name)
        self.logs = self.base / "a" / "logs"
        self.logs.mkdir(parents=True)
        for name, value in (("LOGS", self.logs), ("say", lambda text: None),
                            ("remove_container", lambda: None)):
            patch = mock.patch.object(check_all, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    def follow(self, process, send=lambda stream: None):
        results = {}
        with mock.patch.object(check_all, "send_files", send):
            check_all.follow(process, results)
        return results

    def test_every_step_reported_and_a_good_end_pass(self):
        names = check_all.container_steps()
        output = "".join("out\n@@ %s 0 1\n" % name for name in names).encode()
        results = self.follow(FakeProcess(output))
        self.assertEqual(check_all.problems([*names, check_all.CONTAINER], results), [])

    def test_the_container_cannot_choose_where_a_log_goes(self):
        outside = (self.base / "marker").as_posix()
        for name in ("../../marker", "..\\..\\marker", outside, "unknown-step"):
            results = self.follow(FakeProcess(("@@ %s 0 1\n" % name).encode()))
            self.assertEqual(results, {check_all.CONTAINER: 0}, name)
        self.assertEqual([each for each in self.base.rglob("*") if each.is_file()], [])

    def test_a_step_reported_twice_fails(self):
        for codes in ((0, 1), (1, 0), (0, 0)):
            output = "".join("@@ linux-app-test %d 1\n" % code for code in codes).encode()
            self.assertNotEqual(self.follow(FakeProcess(output))["linux-app-test"], 0, codes)

    def test_a_run_removes_no_container_but_its_own(self):
        self.assertIn(str(check_all.os.getpid()), check_all.CONTAINER_NAME)
        with mock.patch.object(check_all.subprocess, "run") as run:
            REMOVE_CONTAINER()
        self.assertEqual(run.call_args[0][0], ["docker", "rm", "-f", check_all.CONTAINER_NAME])

    def test_a_project_that_did_not_arrive_fails(self):
        def broken(stream):
            raise PermissionError("locked")

        process = FakeProcess(b"@@ linux-test 0 1\n")
        results = self.follow(process, broken)
        self.assertEqual(results, {check_all.CONTAINER: 1})
        self.assertTrue(process.killed)

    def test_a_container_that_ends_badly_fails(self):
        results = self.follow(FakeProcess(b"", code=137))
        self.assertEqual(check_all.problems([check_all.CONTAINER], results), ["container"])


class ProjectFilesTest(unittest.TestCase):
    def test_no_ignored_file_goes_to_the_container(self):
        names = check_all.project_files()
        self.assertIn("package.json", names)
        for name in names:
            self.assertFalse(name.startswith(("node_modules/", "tests/.tmp/")), name)
            self.assertNotEqual(Path(name).name, ".env")


if __name__ == "__main__":
    unittest.main()
