"""Runs the check suite for all three platforms on one Windows machine, before a push.

  Windows  the checks CI runs there, in this folder, with the node_modules and tools that are here
  Linux    the checks CI runs there, after a fresh install, in a Docker container (tools/check/)
  macOS    the lints only, cross-checked in the same container: no macOS test runs, since that
           needs a Mac. CI stays the proof for macOS.

Not covered: the Linux bundles of CI's linux-bundle job, a stale node_modules on Windows, and
differences between this machine and the runners (Windows 11 here, Windows Server there; the
versions of Rust, LLVM and Python).

The container sees the files git knows or would add, never an ignored one, as a stream; no folder
of this machine is mounted. A secret that git does not ignore would go in as well. Its build cache
is the Docker volume "hangar-note-check", so only the first run is slow. Remove the volume after
checking a stranger's branch, whose build scripts could have changed it, or to get the space back:
  docker volume rm hangar-note-check && docker image rm hangar-note-check

One run at a time: a second one stops while the container of the first is there. Before that, while
the image is built, and with --only windows nothing stops it; the two then share the logs.

The logs are in tests/.tmp/check-all/, one per step. The exit code is 0 only when every step ran
and passed.

Run: py -3 tools/check_all.py [--only windows|linux]
"""
from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tarfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOGS = ROOT / "tests" / ".tmp" / "check-all"
DOCKER_FOLDER = ROOT / "tools" / "check"
LINUX_SCRIPT = DOCKER_FOLDER / "linux.sh"
# The image, the volume, and the label of the containers.
DOCKER_NAME = "hangar-note-check"
# Each run has a container name of its own, so none can remove the container of another.
CONTAINER_NAME = "%s-%d" % (DOCKER_NAME, os.getpid())
# Both platforms compile at the same time; together they leave the machine room to work.
JOBS = str(max(2, (os.cpu_count() or 4) // 3))
CORE = "crates/hangar-note-core/Cargo.toml"
APP = "src-tauri/Cargo.toml"

# The container as a whole: it got every file and ran to its end.
CONTAINER = "container"

RESULT = re.compile(r"^@@ ([a-z0-9-]+) (\d+) (\d+)$")

_print_lock = threading.Lock()


def say(text):
    with _print_lock:
        print(text, flush=True)


def windows_steps():
    """The steps on Windows as groups: the steps of one group run at the same time, the groups one
    after another, because the app's Rust build needs dist/ and one Rust build fills the disk."""
    py = sys.executable
    return [
        [
            ("windows-format", ["pnpm", "format:check"]),
            ("windows-lint", ["pnpm", "lint"]),
            ("windows-test", ["pnpm", "test"]),
            ("windows-python", [py, "-m", "unittest", "discover", "tools"]),
            ("windows-notices", [py, "tools/third_party_notices.py", "--check-locks"]),
            ("windows-core-fmt", ["cargo", "fmt", "--manifest-path", CORE, "--check"]),
            ("windows-app-fmt", ["cargo", "fmt", "--manifest-path", APP, "--check"]),
        ],
        [("windows-build", ["pnpm", "build"])],
        [("windows-core-clippy", clippy(CORE))],
        [("windows-core-test", cargo_test(CORE))],
        [("windows-app-clippy", clippy(APP))],
        [("windows-app-test", cargo_test(APP))],
    ]


def clippy(manifest):
    return ["cargo", "clippy", "--manifest-path", manifest, "--all-targets", "--locked",
            "--", "-D", "warnings"]


def cargo_test(manifest):
    return ["cargo", "test", "--manifest-path", manifest, "--locked", "--no-fail-fast"]


def container_steps():
    """The names of the steps linux.sh reports, read from the script itself."""
    return re.findall(r"^step (\S+)", LINUX_SCRIPT.read_text(encoding="utf-8"), re.MULTILINE)


def parse_result(line):
    """(name, exit code, seconds) of a line linux.sh reports, else None."""
    found = RESULT.match(line.rstrip("\r\n"))
    return (found[1], int(found[2]), int(found[3])) if found else None


def problems(expected, results):
    """The steps that failed or never reported, in the order they were expected."""
    return [name for name in expected if results.get(name) != 0]


def find_cmake():
    """The folder of cmake: from PATH, else the one that comes with Visual Studio."""
    found = shutil.which("cmake")
    if found:
        return str(Path(found).parent)
    vswhere = Path(os.environ.get("ProgramFiles(x86)", "")) / (
        "Microsoft Visual Studio/Installer/vswhere.exe")
    if not vswhere.is_file():
        return None
    lines = subprocess.run(
        [str(vswhere), "-latest", "-products", "*", "-find", "**/CMake/bin/cmake.exe"],
        capture_output=True, text=True, check=False).stdout.splitlines()
    return str(Path(lines[0]).parent) if lines else None


def windows_env():
    """The environment for the Rust steps: cmake and libclang build whisper.cpp (ADR 0049)."""
    env = dict(os.environ, CARGO_BUILD_JOBS=JOBS)
    cmake = find_cmake()
    if cmake:
        env["PATH"] = env.get("PATH", "") + os.pathsep + cmake
    llvm = Path(os.environ.get("ProgramFiles", "")) / "LLVM" / "bin"
    if "LIBCLANG_PATH" not in env and (llvm / "libclang.dll").is_file():
        env["LIBCLANG_PATH"] = str(llvm)
    return env


def report(name, code, seconds, log):
    say("%s %-20s %4d s" % ("ok  " if code == 0 else "FAIL", name, seconds))
    if code != 0:
        say("     %s" % log)


def run_step(name, command, env):
    log = LOGS / (name + ".log")
    program = shutil.which(command[0], path=env.get("PATH"))
    start = time.monotonic()
    if program is None:
        log.write_text("%s not found\n" % command[0], encoding="utf-8")
        code = 127
    else:
        with log.open("wb") as out:
            code = subprocess.run([program, *command[1:]], cwd=ROOT, env=env, stdout=out,
                                  stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                                  check=False).returncode
    report(name, code, time.monotonic() - start, log)
    return code


def run_windows(results):
    env = windows_env()
    for group in windows_steps():
        with ThreadPoolExecutor(len(group)) as pool:
            running = {name: pool.submit(run_step, name, command, env) for name, command in group}
        for name, step in running.items():
            results[name] = step.result()


def git_files(*which):
    listed = subprocess.run(["git", "ls-files", "-z", "--exclude-standard", *which],
                            cwd=ROOT, capture_output=True, check=True).stdout.decode("utf-8")
    return sorted({name for name in listed.split("\0") if name})


def project_files():
    """The files git tracks or would add, as they are on disk; ignored ones never leave."""
    return [name for name in git_files("--cached", "--others")
            if (ROOT / name).is_file() and not (ROOT / name).is_symlink()]


def send_files(stream):
    with tarfile.open(fileobj=stream, mode="w|") as tar:
        for name in project_files():
            tar.add(ROOT / name, arcname=name, recursive=False)


def build_image(log):
    """Builds the image, with the newest stable Rust as in CI; without a network the one that is
    there still does."""
    build = ["docker", "build", "-t", DOCKER_NAME]
    with log.open("wb") as out:
        for pull in (["--pull"], []):
            if not pull:
                say("note: no newer base image could be fetched, trying the one that is here; "
                    "its Rust may be older than CI's")
            if subprocess.run([*build, *pull, str(DOCKER_FOLDER)], stdout=out,
                              stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                              check=False).returncode == 0:
                return True
    return False


def other_containers():
    """The names of the containers of other runs."""
    if shutil.which("docker") is None:
        return []
    return subprocess.run(
        ["docker", "ps", "--all", "--filter", "label=" + DOCKER_NAME, "--format", "{{.Names}}"],
        capture_output=True, text=True, check=False).stdout.split()


def remove_container():
    subprocess.run(["docker", "rm", "-f", CONTAINER_NAME], capture_output=True, check=False)


def read_steps(stream, results):
    """Reads what the container prints and files each step it reports. The container decides
    neither where a log goes nor which steps there are: any other name is plain output. Answers
    the lines after the last step."""
    expected = set(container_steps())
    lines = []
    for raw in stream:
        line = raw.decode("utf-8", "replace")
        lines.append(line)
        result = parse_result(line)
        if result is None or result[0] not in expected:
            continue
        name, code, seconds = result
        if name in results:
            # One of the two is not from linux.sh, and nothing says which.
            code = 1
        log = LOGS / (name + ".log")
        log.write_text("".join(lines), encoding="utf-8")
        lines = []
        results[name] = code
        report(name, code, seconds, log)
    return lines


def run_container(results):
    if shutil.which("docker") is None:
        say("FAIL Linux and macOS: Docker is not installed")
        return
    log = LOGS / "image.log"
    if not build_image(log):
        say("FAIL Linux and macOS: no image (is Docker running?)\n     %s" % log)
        return
    # -m: the files count as new at each run. With their own times, a file changed while a run was
    # going would look older than that run's build, and the next run would pass on the old code.
    command = ["docker", "run", "--rm", "-i", "--name", CONTAINER_NAME,
               "--label", DOCKER_NAME,
               "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
               "-v", DOCKER_NAME + ":/cache", "-e", "CARGO_BUILD_JOBS=" + JOBS, DOCKER_NAME,
               "bash", "-c", "tar xmf - && exec bash tools/check/linux.sh"]
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
    try:
        follow(process, results)
    finally:
        remove_container()


def follow(process, results):
    """Hands the project to the started container and reads its steps. It counts as passed only
    when every file arrived and the container ended well."""
    try:
        with process.stdin as stream:
            send_files(stream)
    except (OSError, tarfile.TarError) as error:
        # What arrived is not the project, so nothing the container says about it counts.
        say("FAIL the project did not reach the container: %s" % error)
        results[CONTAINER] = 1
        process.kill()
        remove_container()
        process.wait()
        return
    rest = read_steps(process.stdout, results)
    results[CONTAINER] = process.wait()
    if results[CONTAINER] != 0:
        log = LOGS / (CONTAINER + ".log")
        log.write_text("".join(rest), encoding="utf-8")
        say("FAIL the container stopped early\n     %s" % log)


def summary(only):
    """What a passed run stands for."""
    return {
        "windows": "Windows only; Linux and macOS were left out.",
        "linux": "Linux, and the lints for macOS (no macOS test ran); Windows was left out.",
        None: "Windows, Linux, and the lints for macOS (no macOS test ran).",
    }[only]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--only", choices=("windows", "linux"),
                        help="one part only; linux includes the lints for macOS")
    only = parser.parse_args().only
    others = other_containers() if only != "windows" else []
    if others:
        say("Another run is going, or one was cut off. If none is going, remove its container: "
            "docker rm -f %s" % " ".join(others))
        return 1
    shutil.rmtree(LOGS, ignore_errors=True)
    LOGS.mkdir(parents=True)

    expected = []
    parts = []
    if only != "linux":
        expected += [name for group in windows_steps() for name, _ in group]
        parts.append(run_windows)
    if only != "windows":
        expected += [*container_steps(), CONTAINER]
        parts.append(run_container)
    results = {}
    start = time.monotonic()
    with ThreadPoolExecutor(len(parts)) as pool:
        running = [pool.submit(part, results) for part in parts]
    for part in running:
        part.result()

    unknown = git_files("--others")
    if unknown:
        say("\nnote: checked, but not in git yet, so CI would not see them:\n  "
            + "\n  ".join(unknown))
    failed = problems(expected, results)
    seconds = time.monotonic() - start
    if failed:
        say("\n%d of %d steps failed or did not run, after %d s: %s"
            % (len(failed), len(expected), seconds, ", ".join(failed)))
        return 1
    say("\nAll %d steps passed in %d s: %s" % (len(expected), seconds, summary(only)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
