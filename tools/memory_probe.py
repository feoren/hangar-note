"""Measures the memory of Hangar Note's Tauri app (Windows) in a fully isolated environment.

Each scenario starts a debug build (`pnpm tauri build --debug --no-bundle`) with its own notes
root (`HANGAR_NOTE_NOTES_ROOT`) and its own data folder (`HANGAR_NOTE_DATA_DIR`, which also holds
the WebView2 profile), all under `tests/.tmp/memory/`. Nothing of the person's own data is read or
written. Windows are opened only through the command line and the notes on the desktop at start;
the notes area is hidden by a WM_CLOSE posted to that window of this process alone. No mouse or
keyboard input is ever sent.

Scenarios:
  S2  notes area and one sticky note
  S3  one sticky note, the notes area hidden (closed)
  S7  tray only: the notes area hidden and its wait run out (`HANGAR_NOTE_HUB_CLOSE_AFTER_SECS`)
  S5  five sticky notes

The figures are sums over hangar-note.exe and all its child processes, each also by process type
(`--type=` of the WebView2 processes): working set, private bytes and private working set.

Refuses to start, and stops before each further scenario, while any other hangar-note.exe runs:
the single instance lock would hand the start (and its command) over to that one. Its windows
appear on the desktop and may take the focus, so run it only while nobody works at the machine.

Run: py -3 tools/memory_probe.py --exe src-tauri/target/debug/hangar-note.exe --label after
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import time
import uuid
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORK = ROOT / "tests" / ".tmp" / "memory"
EXE_NAME = "hangar-note.exe"
HUB_TITLE = "Hangar Note"
# The file that marks a data folder as test data (`access::TEST_DATA_MARKER` in the core).
TEST_DATA_MARKER = ".hangar-note-test-data"
METRICS = ("working_set", "private_bytes", "private_working_set")


def system_program(*parts: str) -> str:
    """A program of Windows itself by its full path under `%SystemRoot%/System32`, never looked
    up through PATH or the working folder, where a file of the same name could stand."""
    root = os.environ.get("SystemRoot") or r"C:\Windows"
    return str(Path(root, "System32", *parts))


POWERSHELL_EXE = ("WindowsPowerShell", "v1.0", "powershell.exe")


@dataclass
class Process:
    pid: int
    parent: int
    name: str
    command: str
    working_set: int
    private_bytes: int
    private_working_set: int


def process_type(process: Process) -> str:
    """`app` for hangar-note.exe itself, the `--type=` of a WebView2 process, `browser` without."""
    if process.name.lower() == EXE_NAME:
        return "app"
    found = re.search(r"--type=([\w-]+)", process.command)
    return found.group(1) if found else "browser"


def tree(processes: list[Process], root_pid: int) -> list[Process]:
    """The process `root_pid` and every descendant of it."""
    children: dict[int, list[Process]] = {}
    for process in processes:
        children.setdefault(process.parent, []).append(process)
    by_pid = {process.pid: process for process in processes}
    if root_pid not in by_pid:
        return []
    found, todo = [], [by_pid[root_pid]]
    while todo:
        current = todo.pop()
        found.append(current)
        todo.extend(child for child in children.get(current.pid, []) if child.pid != current.pid)
    return found


def summarize(processes: list[Process]) -> dict:
    """Totals and per type, in bytes, with the number of processes."""
    total = {metric: 0 for metric in METRICS}
    by_type: dict[str, dict[str, int]] = {}
    for process in processes:
        kind = by_type.setdefault(process_type(process), {"count": 0, **{m: 0 for m in METRICS}})
        kind["count"] += 1
        for metric in METRICS:
            value = getattr(process, metric)
            kind[metric] += value
            total[metric] += value
    return {"processes": len(processes), "total": total, "by_type": by_type}


def isolated_env(base: dict[str, str], work: Path, close_after: int | None) -> dict[str, str]:
    """The environment of an isolated start under `work` (inside tests/.tmp)."""
    work = work.resolve()
    if WORK.resolve() not in work.parents:
        raise ValueError(f"not under {WORK}: {work}")
    env = dict(base)
    env["HANGAR_NOTE_NOTES_ROOT"] = str(work / "notes")
    env["HANGAR_NOTE_DATA_DIR"] = str(work / "data")
    env.pop("HANGAR_NOTE_HUB_CLOSE_AFTER_SECS", None)
    if close_after is not None:
        env["HANGAR_NOTE_HUB_CLOSE_AFTER_SECS"] = str(close_after)
    return env


def write_notes(root: Path, count: int, on_desktop: int) -> list[str]:
    """`count` notes in General, the first `on_desktop` of them on the desktop at the next start."""
    general = root / "general"
    general.mkdir(parents=True, exist_ok=True)
    ids, entries, looks = [], [], {}
    for index in range(count):
        note_id = str(uuid.uuid4())
        name = f"Probe {index + 1}"
        (general / f"{name}.md").write_text(f"{name}\n\n- [ ] one\n- [x] two\n", "utf-8")
        entries.append({"id": note_id, "title": name, "file": f"{name}.md", "order": index})
        if index < on_desktop:
            looks[note_id] = {
                "color": "lemon",
                "bounds": {"x": 80.0 + 40 * index, "y": 80.0 + 40 * index,
                           "width": 300.0, "height": 280.0},
                "open": True,
                "onTop": False,
            }
        ids.append(note_id)
    folder = {"version": 1, "path": None, "notes": entries}
    (general / "folder.json").write_text(json.dumps(folder, indent=2), "utf-8")
    meta = {"version": 1, "notes": {"general": looks}}
    (root / ".hangar-note-meta.json").write_text(json.dumps(meta, indent=2), "utf-8")
    return ids


POWERSHELL_SNAPSHOT = r"""
$ErrorActionPreference = 'SilentlyContinue'
# The performance counter class, not Get-Counter: its paths are translated with the system
# language, the class and its properties are not.
$byPid = @{}
foreach ($p in Get-CimInstance Win32_PerfFormattedData_PerfProc_Process) {
  $byPid[[int]$p.IDProcess] = [int64]$p.WorkingSetPrivate
}
Get-CimInstance Win32_Process | ForEach-Object {
  [pscustomobject]@{
    pid = [int]$_.ProcessId; parent = [int]$_.ParentProcessId; name = [string]$_.Name
    command = [string]$_.CommandLine; working_set = [int64]$_.WorkingSetSize
    private_bytes = [int64]$_.PrivatePageCount; private_working_set = [int64]$byPid[[int]$_.ProcessId]
  }
} | ConvertTo-Json -Compress
"""

POWERSHELL_CLOSE_HUB = r"""
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class ProbeWindows {
  public delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc proc, IntPtr lParam);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  public static int CloseByTitle(uint owner, string title) {
    int closed = 0;
    EnumWindows((hwnd, l) => {
      uint pid; GetWindowThreadProcessId(hwnd, out pid);
      var text = new StringBuilder(256); GetWindowText(hwnd, text, 256);
      if (pid == owner && IsWindowVisible(hwnd) && text.ToString() == title) {
        PostMessage(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero); closed++;
      }
      return true;
    }, IntPtr.Zero);
    return closed;
  }
}
'@
[ProbeWindows]::CloseByTitle([uint32]$env:PROBE_PID, [string]$env:PROBE_TITLE)
"""


def decode_output(raw: bytes) -> str:
    """PowerShell's output as text. Asked for UTF-8, but a machine may still answer in its console
    code page; a byte that is not UTF-8 becomes U+FFFD instead of an error. Decoding strictly in
    `subprocess` itself would fail in its reader thread and leave the output empty without raising
    anything here."""
    return raw.decode("utf-8", errors="replace")


def powershell(script: str, values: dict[str, str] | None = None) -> str:
    """Runs `script`. Values reach it as environment variables (`$env:NAME`), never on the command
    line: everything after `-Command` is joined into the script and would run as code."""
    env = dict(os.environ)
    env.update(values or {})
    utf8 = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n"
    return decode_output(subprocess.run(
        [system_program(*POWERSHELL_EXE), "-NoProfile", "-NonInteractive", "-Command",
         utf8 + script],
        check=True, capture_output=True, env=env,
    ).stdout)


def close_hub_values(pid: int, title: str) -> dict[str, str]:
    """What the close script reads: the process whose window it closes and the window's title."""
    return {"PROBE_PID": str(pid), "PROBE_TITLE": title}


def debug_build_problem(exe: Path) -> str | None:
    """Why `exe` is not a debug build of this repository, or `None`. Only a debug build honors
    `HANGAR_NOTE_NOTES_ROOT` and `HANGAR_NOTE_DATA_DIR`; a release build (`target/release` or the
    installed app) ignores both and would open the person's own notes and settings."""
    exe = exe.resolve()
    target = (ROOT / "src-tauri" / "target").resolve()
    if exe.name.lower() == EXE_NAME and exe.parent.name.lower() == "debug" and target in exe.parents:
        return None
    return (f"--exe must be a debug build of this repository "
            f"(src-tauri/target/.../debug/{EXE_NAME}); a release build would use the real data")


LABEL = re.compile(r"[A-Za-z0-9_-]{1,40}")


def valid_label(label: str) -> bool:
    """A label names files and folders under tests/.tmp/memory; nothing that could leave it."""
    return LABEL.fullmatch(label) is not None


class SnapshotError(RuntimeError):
    """The process list could not be read; no run may start on it."""


def parse_snapshot(raw: str, own_pid: int) -> list[Process]:
    """The processes in the snapshot's JSON. Anything else is a [`SnapshotError`]: empty output,
    rows of the wrong shape, or a list without `own_pid`, which no complete list can lack. The
    list decides whether a run may start beside the person's own app, so in doubt it refuses."""
    try:
        rows = json.loads(raw)
    except json.JSONDecodeError as error:
        raise SnapshotError(f"process list unreadable: {error}") from None
    if isinstance(rows, dict):
        rows = [rows]
    if not isinstance(rows, list) or not rows:
        raise SnapshotError("no processes listed")
    try:
        processes = [Process(**row) for row in rows]
    except TypeError as error:
        raise SnapshotError(f"process list in an unknown form: {error}") from None
    if own_pid not in {process.pid for process in processes}:
        raise SnapshotError(f"process list incomplete: this process ({own_pid}) is missing")
    return processes


def snapshot() -> list[Process]:
    try:
        raw = powershell(POWERSHELL_SNAPSHOT)
    except (OSError, subprocess.CalledProcessError) as error:
        raise SnapshotError(f"process list not taken: {error}") from None
    return parse_snapshot(raw, os.getpid())


def running_apps(processes: list[Process]) -> list[Process]:
    return [process for process in processes if process.name.lower() == EXE_NAME]


def refusal(processes: list[Process]) -> str | None:
    """Why no scenario may start now, `None` when no hangar-note.exe runs."""
    others = running_apps(processes)
    if not others:
        return None
    return (f"{EXE_NAME} runs already (pid {', '.join(str(p.pid) for p in others)}); "
            "not starting: the single instance lock would hand the start over.")


@dataclass
class Scenario:
    name: str
    notes: int
    on_desktop: int
    args: list[str] = field(default_factory=list)
    close_hub: bool = False
    close_after: int | None = None
    wait_after_close: int = 0


SCENARIOS = {
    "S2": Scenario("S2", notes=1, on_desktop=1, args=["open"]),
    "S3": Scenario("S3", notes=1, on_desktop=1, args=["open"], close_hub=True,
                   close_after=3600, wait_after_close=20),
    "S7": Scenario("S7", notes=1, on_desktop=0, close_hub=True, close_after=10,
                   wait_after_close=40),
    "S5": Scenario("S5", notes=5, on_desktop=5),
}


def run(exe: Path, scenario: Scenario, label: str, settle: int) -> dict:
    if not valid_label(label):
        raise ValueError(f"label not allowed: {label!r}")
    problem = debug_build_problem(exe)
    if problem is not None:
        raise ValueError(problem)
    stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
    work = WORK / f"{label}-{scenario.name}-{stamp}"
    # Checked before anything is written.
    env = isolated_env(dict(os.environ), work, scenario.close_after)
    write_notes(work / "notes", scenario.notes, scenario.on_desktop)
    (work / "data").mkdir(parents=True)
    # The app takes a data folder only when it is marked as test data (or empty).
    (work / "data" / TEST_DATA_MARKER).touch()
    app = subprocess.Popen([str(exe), *scenario.args], env=env, cwd=work,
                           stdout=subprocess.DEVNULL, stderr=(work / "stderr.txt").open("w"))
    try:
        time.sleep(settle)
        if scenario.close_hub:
            closed = powershell(POWERSHELL_CLOSE_HUB, close_hub_values(app.pid, HUB_TITLE)).strip()
            if closed != "1":
                raise RuntimeError(f"{scenario.name}: notes area windows closed: {closed!r}")
            time.sleep(scenario.wait_after_close)
        measured = summarize(tree(snapshot(), app.pid))
    finally:
        # Forced: the app would otherwise stay in the tray; its data is the isolated test data.
        # Only while it still runs: an ended process's number may belong to another one by now.
        if app.poll() is None:
            subprocess.run([system_program("taskkill.exe"), "/PID", str(app.pid), "/T", "/F"],
                           capture_output=True)
        app.wait(timeout=30)
    return {"scenario": scenario.name, "label": label, "work": str(work.relative_to(ROOT)),
            **measured}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--label", required=True,
                        help="for example before or after; letters, digits, - and _ only")
    parser.add_argument("--scenarios", default="S2,S3,S7,S5")
    parser.add_argument("--settle", type=int, default=25, help="seconds after the start")
    parser.add_argument("--keep", action="store_true", help="keep the isolated folders")
    options = parser.parse_args(argv)
    if not valid_label(options.label):
        print(f"--label must match {LABEL.pattern}: {options.label!r}", file=sys.stderr)
        return 2
    if sys.platform != "win32":
        print("Windows only", file=sys.stderr)
        return 2
    problem = debug_build_problem(options.exe)
    if problem is not None:
        print(problem, file=sys.stderr)
        return 2
    results = []
    for name in options.scenarios.split(","):
        try:
            reason = refusal(snapshot())
        except SnapshotError as error:
            reason = f"not starting: {error}"
        if reason is not None:
            print(reason, file=sys.stderr)
            return 3
        result = run(options.exe.resolve(), SCENARIOS[name.strip()], options.label, options.settle)
        results.append(result)
        if not options.keep:
            shutil.rmtree(ROOT / result["work"], ignore_errors=True)
    out = WORK / f"{options.label}.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(results, indent=2), "utf-8")
    for result in results:
        mb = {k: round(v / 2**20, 1) for k, v in result["total"].items()}
        print(f"{result['scenario']}: {result['processes']} processes, {mb}")
    print(f"written: {out.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
