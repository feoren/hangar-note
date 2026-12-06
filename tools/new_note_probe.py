"""Measures how fast `hangar-note new` shows its sticky note (Windows), fully isolated (ADR 0012).

Two cases, each run several times:
  cold  no Hangar Note runs: the started process becomes the app and opens the sticky note
  warm  the app runs already: a second `hangar-note new` hands the command over through the
        single-instance plugin and exits; the running app opens the sticky note

The time runs from just before the process is started to the moment a new window of the app
whose title ends in " · Hangar Note" (a sticky note) is visible. Polled every 2 ms through
EnumWindows and IsWindowVisible. Afterwards the probe reads, without any input, whether that
window is the foreground window and which element has the keyboard focus (UI Automation).

Each cold run and the warm series get their own notes root (`HANGAR_NOTE_NOTES_ROOT`) and data
folder (`HANGAR_NOTE_DATA_DIR`, with the WebView2 profile) under `tests/.tmp/new-note/`, removed
afterwards unless `--keep`. Nothing of the person's own data is read or written, and no mouse or
keyboard input is sent; each data folder's `settings.json` switches the key combination for a
new note off, so the runs never hold Win+Alt+N. The debug app still writes its jump list for
`com.feoren.hangar-note.dev` into the user profile (`%APPDATA%/Microsoft/Windows/Recent/
CustomDestinations`). Use a debug build with the frontend inside
(`pnpm tauri build --debug --no-bundle`). Refuses to start while another hangar-note.exe runs:
the single instance lock would hand the start over to that one. The sticky notes appear on the
desktop and take the focus, so keep the runs few.

Run: py -3 tools/new_note_probe.py --exe src-tauri/target/debug/hangar-note.exe
"""
from __future__ import annotations

import argparse
import ctypes
import datetime
import json
import os
import shutil
import statistics
import subprocess
import sys
import time
from ctypes import wintypes
from pathlib import Path

import memory_probe

ROOT = Path(__file__).resolve().parent.parent
WORK = ROOT / "tests" / ".tmp" / "new-note"
STICKY_SUFFIX = " · Hangar Note"
POLL_SECONDS = 0.002
TIMEOUT_SECONDS = 30.0
# How long after the window shows the probe looks at the foreground and the focus.
FOCUS_DELAY_SECONDS = 0.5
# The isolated app's settings: no global key combination taken while it runs.
SETTINGS = {"version": 1, "newNoteShortcut": "off"}


def isolated_env(base: dict[str, str], work: Path) -> dict[str, str]:
    """The environment of an isolated start under `work` (inside tests/.tmp/new-note)."""
    work = work.resolve()
    if WORK.resolve() not in work.parents:
        raise ValueError(f"not under {WORK}: {work}")
    env = dict(base)
    env["HANGAR_NOTE_NOTES_ROOT"] = str(work / "notes")
    env["HANGAR_NOTE_DATA_DIR"] = str(work / "data")
    env.pop("HANGAR_NOTE_HUB_CLOSE_AFTER_SECS", None)
    return env


def prepare(work: Path) -> dict[str, str]:
    """An empty notes root and a data folder marked as test data, with the key combination for a
    new note switched off; the environment for both."""
    env = isolated_env(dict(os.environ), work)
    (work / "notes").mkdir(parents=True)
    (work / "data").mkdir(parents=True)
    (work / "data" / memory_probe.TEST_DATA_MARKER).touch()
    (work / "data" / "settings.json").write_text(json.dumps(SETTINGS), "utf-8")
    return env


def running_pids(tasklist_csv: str) -> list[int]:
    """The process IDs of hangar-note.exe in the CSV of `tasklist /FO CSV /NH`. A line without a
    quote is tasklist's notice that nothing matched (in the system language). A quoted line that
    is no row of the expected shape raises `ValueError`: the list guards the person's own app, so
    what cannot be read is a refusal, never "nothing runs"."""
    pids = []
    for line in tasklist_csv.splitlines():
        line = line.strip()
        if not line.startswith('"'):
            continue
        fields = [field.strip('"') for field in line.split('","')]
        if len(fields) < 2 or not fields[1].isdigit():
            raise ValueError(f"tasklist row unreadable: {line!r}")
        if fields[0].lower() == memory_probe.EXE_NAME:
            pids.append(int(fields[1]))
    return pids


def refusal() -> str | None:
    """Why no run may start now, `None` when no hangar-note.exe runs. Through tasklist, decoded
    leniently (its output is in the console code page); a tasklist that fails or answers in an
    unknown form is a refusal."""
    try:
        listed = memory_probe.decode_output(subprocess.run(
            [memory_probe.system_program("tasklist.exe"), "/FI",
             f"IMAGENAME eq {memory_probe.EXE_NAME}", "/FO", "CSV", "/NH"],
            check=True, capture_output=True,
        ).stdout)
        pids = running_pids(listed)
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        return f"not starting: the process list could not be read ({error})"
    if not pids:
        return None
    return (f"{memory_probe.EXE_NAME} runs already (pid {', '.join(map(str, pids))}); "
            "not starting: the single instance lock would hand the start over.")


def is_sticky_title(title: str) -> bool:
    """A sticky note's window, "<title> · Hangar Note"; the notes area is "Hangar Note" alone."""
    return title.endswith(STICKY_SUFFIX) and len(title) > len(STICKY_SUFFIX)


def summary(values: list[float]) -> dict:
    """Median, minimum and maximum in ms, rounded to whole ms."""
    if not values:
        return {"runs": 0}
    return {
        "runs": len(values),
        "median_ms": round(statistics.median(values)),
        "min_ms": round(min(values)),
        "max_ms": round(max(values)),
    }


if sys.platform == "win32":
    USER32 = ctypes.WinDLL("user32", use_last_error=True)
    ENUM_PROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    USER32.EnumWindows.argtypes = [ENUM_PROC, wintypes.LPARAM]
    USER32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    USER32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    USER32.IsWindowVisible.argtypes = [wintypes.HWND]
    USER32.GetForegroundWindow.restype = wintypes.HWND


def sticky_windows(pid: int) -> dict[int, str]:
    """The visible sticky note windows of process `pid`, handle to title."""
    found: dict[int, str] = {}

    def visit(hwnd, _):
        owner = wintypes.DWORD()
        USER32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and USER32.IsWindowVisible(hwnd):
            text = ctypes.create_unicode_buffer(512)
            USER32.GetWindowTextW(hwnd, text, 512)
            if is_sticky_title(text.value):
                found[int(hwnd)] = text.value
        return True

    USER32.EnumWindows(ENUM_PROC(visit), 0)
    return found


POWERSHELL_FOCUS = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$element = [System.Windows.Automation.AutomationElement]::FocusedElement
$top = $element
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
while ($true) {
  $parent = $walker.GetParent($top)
  if ($null -eq $parent -or $parent -eq [System.Windows.Automation.AutomationElement]::RootElement) { break }
  $top = $parent
}
[pscustomobject]@{
  name = [string]$element.Current.Name
  control = [string]$element.Current.ControlType.ProgrammaticName
  class = [string]$element.Current.ClassName
  window = [int64]$top.Current.NativeWindowHandle
} | ConvertTo-Json -Compress
"""


def focus() -> dict:
    """The element with the keyboard focus and the top-level window it belongs to."""
    try:
        return json.loads(memory_probe.powershell(POWERSHELL_FOCUS) or "{}")
    except (subprocess.CalledProcessError, json.JSONDecodeError) as error:
        return {"error": str(error)}


def wait_for_new_sticky(pid: int, before: set[int], started: float) -> tuple[float, int, str]:
    """Milliseconds from `started` until a sticky window of `pid` not in `before` is visible."""
    while time.perf_counter() - started < TIMEOUT_SECONDS:
        for hwnd, title in sticky_windows(pid).items():
            if hwnd not in before:
                return (time.perf_counter() - started) * 1000, hwnd, title
        time.sleep(POLL_SECONDS)
    raise TimeoutError(f"no new sticky note of process {pid} within {TIMEOUT_SECONDS} s")


def observe(hwnd: int) -> dict:
    """Foreground and focus a moment after the window showed."""
    time.sleep(FOCUS_DELAY_SECONDS)
    focused = focus()
    return {
        "foreground": int(USER32.GetForegroundWindow() or 0) == hwnd,
        "focus_in_window": focused.get("window") == hwnd,
        "focused": focused,
    }


def start(exe: Path, env: dict[str, str], work: Path, name: str) -> subprocess.Popen:
    """`exe new` without a console window, its errors in `work/<name>.txt`. The child keeps its
    own handle of that file; this one is closed at once."""
    with (work / f"{name}.txt").open("w") as errors:
        return subprocess.Popen(
            [str(exe), "new"], env=env, cwd=work, stdout=subprocess.DEVNULL, stderr=errors,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )


def stop(app: subprocess.Popen) -> None:
    """Forced: the app would stay in the tray; its data is the isolated test data. Only while it
    still runs: an ended process's number may belong to another one by now."""
    if app.poll() is None:
        taskkill = memory_probe.system_program("taskkill.exe")
        subprocess.run([taskkill, "/PID", str(app.pid), "/T", "/F"], capture_output=True)
    app.wait(timeout=30)


def cold(exe: Path, stamp: str, index: int) -> dict:
    work = WORK / f"{stamp}-cold-{index}"
    env = prepare(work)
    started = time.perf_counter()
    app = start(exe, env, work, "stderr")
    try:
        ms, hwnd, title = wait_for_new_sticky(app.pid, set(), started)
        return {"case": "cold", "run": index, "ms": round(ms, 1), "title": title,
                "work": str(work.relative_to(ROOT)), **observe(hwnd)}
    finally:
        stop(app)


def warm(exe: Path, stamp: str, runs: int, settle: float) -> list[dict]:
    work = WORK / f"{stamp}-warm"
    env = prepare(work)
    app = start(exe, env, work, "stderr-app")
    results = []
    try:
        wait_for_new_sticky(app.pid, set(), time.perf_counter())
        time.sleep(settle)
        for index in range(1, runs + 1):
            before = set(sticky_windows(app.pid))
            started = time.perf_counter()
            client = start(exe, env, work, f"stderr-client-{index}")
            try:
                ms, hwnd, title = wait_for_new_sticky(app.pid, before, started)
                client.wait(timeout=30)
            finally:
                stop(client)
            results.append({"case": "warm", "run": index, "ms": round(ms, 1), "title": title,
                            "client_exit": client.returncode,
                            "work": str(work.relative_to(ROOT)), **observe(hwnd)})
            time.sleep(settle)
    finally:
        stop(app)
    return results


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--runs", type=int, default=5, help="runs per case")
    parser.add_argument("--settle", type=float, default=2.0,
                        help="seconds between warm runs and after the app's own start")
    parser.add_argument("--keep", action="store_true", help="keep the isolated folders")
    options = parser.parse_args(argv)
    if sys.platform != "win32":
        print("Windows only", file=sys.stderr)
        return 2
    if not 1 <= options.runs <= 20:
        print("--runs must be 1 to 20", file=sys.stderr)
        return 2
    problem = memory_probe.debug_build_problem(options.exe)
    if problem is not None:
        print(problem, file=sys.stderr)
        return 2
    exe = options.exe.resolve()
    stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
    results = []
    for index in range(1, options.runs + 1):
        reason = refusal()
        if reason is not None:
            print(reason, file=sys.stderr)
            return 3
        results.append(cold(exe, stamp, index))
        time.sleep(options.settle)
    reason = refusal()
    if reason is not None:
        print(reason, file=sys.stderr)
        return 3
    results.extend(warm(exe, stamp, options.runs, options.settle))
    report = {
        "stamp": stamp,
        "exe": str(exe.relative_to(ROOT)) if ROOT in exe.parents else exe.name,
        "cold": summary([r["ms"] for r in results if r["case"] == "cold"]),
        "warm": summary([r["ms"] for r in results if r["case"] == "warm"]),
        "runs": results,
    }
    out = WORK / f"{stamp}.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(report, indent=2, ensure_ascii=False), "utf-8")
    if not options.keep:
        for path in WORK.glob(f"{stamp}-*"):
            shutil.rmtree(path, ignore_errors=True)
    print(json.dumps({"cold": report["cold"], "warm": report["warm"]}))
    print(f"written: {out.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
