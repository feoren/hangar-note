//! Sticky notes pinned to a program (ADR 0052): they show only while that program is in front.
//!
//! - **What is kept:** with the note the program file's name, lowercase ([`ProgramName`]); beside
//!   it the name the program calls itself ([`Names`]), for as long as some note uses the program.
//!   Never a path or a window title, and nothing of it is written to a log (the `Debug` form of
//!   [`ProgramName`] is blank).
//! - **The states** are those of "only with its project" (ADR 0028): [`ProgramGate`] is the same
//!   gate with another rule and context ([`Front`]).
//! - **Hangar Note's own windows** and passing surfaces of the shell (task switcher, task bar,
//!   start menu) say nothing ([`Front::Keep`]): what shows stays, what is hidden stays hidden.
//! - **Fail-open:** a window whose program cannot be read makes the front [`Front::Unknown`], and
//!   every note shows. So does a watch that ends by itself.
//! - **Gone:** a program without a window left to see hides its notes even when only Hangar Note
//!   is in front ([`Follow`]); what the person brought forward stays.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Serialize, Serializer};

use crate::fsio::{lock_path_beside, read_capped, take_lock, write_atomic, HeldLock};
use crate::meta::META_LOCK_WAIT;
use crate::naming::without_invisible;
use crate::project_sticky::{Gate, Rule, Step, Verdict};

/// The longest program file name that can be pinned to, in bytes of UTF-8.
pub const MAX_PROGRAM_BYTES: usize = 96;
/// The most programs offered at once.
pub const MAX_PROGRAMS: usize = 30;

/// A program file name such as `excel.exe`: lowercase, no path, ending in `.exe`. Of a fixed
/// size, so a note's look stays `Copy`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProgramName {
    len: u8,
    bytes: [u8; MAX_PROGRAM_BYTES],
}

impl ProgramName {
    /// `None` for anything that is no plain program file name.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        // No invisible or direction marks, which could make one name look like another.
        if without_invisible(&name) != name {
            return None;
        }
        let plain = !name.chars().any(|c| {
            c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        });
        if !plain || name.len() <= ".exe".len() || !name.ends_with(".exe") {
            return None;
        }
        let mut bytes = [0; MAX_PROGRAM_BYTES];
        bytes
            .get_mut(..name.len())?
            .copy_from_slice(name.as_bytes());
        Some(Self {
            len: u8::try_from(name.len()).ok()?,
            bytes,
        })
    }

    pub fn as_str(&self) -> &str {
        // Only `parse` fills the bytes, from a whole `str`.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }

    /// The name without `.exe`, as the person reads it.
    pub fn label(&self) -> &str {
        let name = self.as_str();
        name.strip_suffix(".exe").unwrap_or(name)
    }
}

impl fmt::Debug for ProgramName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProgramName(..)")
    }
}

impl Serialize for ProgramName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// What is in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Front {
    /// Not known: every note shows.
    #[default]
    Unknown,
    /// A window of Hangar Note or a passing surface of the shell: nothing changes.
    Keep,
    /// The desktop: no program is in front.
    Desktop,
    /// The program last in front has no window left to see, and no other one came.
    Gone,
    Program(ProgramName),
}

impl Rule for ProgramName {
    type Context = Front;

    fn verdict(&self, front: &Front) -> Verdict {
        match front {
            Front::Unknown => Verdict::Show,
            Front::Keep => Verdict::Keep,
            Front::Desktop | Front::Gone => Verdict::Hide,
            Front::Program(program) if program == self => Verdict::Show,
            Front::Program(_) => Verdict::Hide,
        }
    }

    fn keeps_holds(front: &Front) -> bool {
        *front == Front::Gone
    }
}

/// The notes pinned to a program.
pub type ProgramGate = Gate<ProgramName>;

/// Starts the watch by `start`. Where that fails, no event will ever come, so nothing is known:
/// the steps show what the seeded front had hidden.
pub fn start_watch<W>(
    gate: &ProgramGate,
    start: impl FnOnce() -> Option<W>,
) -> (Option<W>, Vec<Step>) {
    let watch = start();
    let steps = match watch {
        Some(_) => Vec::new(),
        None => gate
            .propose(Front::Unknown)
            .map_or_else(Vec::new, |token| gate.settle(token)),
    };
    (watch, steps)
}

/// Window classes of the shell that are in front only in passing.
const PASSING_CLASSES: [&str; 8] = [
    // The overflow area of the task bar's icons (Windows 10, 11).
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "TaskSwitcherWnd",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
];
const PASSING_PROGRAMS: [&str; 5] = [
    "searchapp.exe",
    "searchui.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
];
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];
/// The window that frames a Store app; its program is that of a child window.
pub const FRAME_CLASS: &str = "ApplicationFrameWindow";

/// What the window in front means. `own`: it belongs to Hangar Note. `program`: its program file,
/// for a Store app the framed one, `None` when it cannot be read.
pub fn classify(own: bool, class: &str, program: Option<ProgramName>) -> Front {
    if own || PASSING_CLASSES.contains(&class) {
        return Front::Keep;
    }
    if DESKTOP_CLASSES.contains(&class) {
        return Front::Desktop;
    }
    match program {
        Some(name) if PASSING_PROGRAMS.contains(&name.as_str()) => Front::Keep,
        Some(name) => Front::Program(name),
        None => Front::Unknown,
    }
}

/// What one look at the window in front found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    Front(Front),
    /// The frame of a Store app whose app is not in it yet: looked at again shortly, as no event
    /// will say when it is.
    Pending,
}

/// The most looks at a frame without its app.
const MAX_PENDING: u8 = 10;

/// Turns the looks at the window in front into what the gate is told.
#[derive(Debug, Default)]
pub struct Follow {
    /// The program last in front.
    last: Option<ProgramName>,
    pending: u8,
}

impl Follow {
    /// What to tell for `reading`, if anything, and whether to look again after [`SETTLE`].
    /// `has_window` says whether a program still has a window to see.
    pub fn take(
        &mut self,
        reading: Reading,
        has_window: impl FnOnce(ProgramName) -> bool,
    ) -> (Option<Front>, bool) {
        let front = match reading {
            Reading::Pending if self.pending < MAX_PENDING => {
                self.pending += 1;
                return (None, true);
            }
            Reading::Pending => Front::Unknown,
            Reading::Front(front) => front,
        };
        self.pending = 0;
        match front {
            Front::Program(program) => self.last = Some(program),
            Front::Keep => {
                if self.last.is_some_and(|last| !has_window(last)) {
                    self.last = None;
                    return (Some(Front::Gone), false);
                }
            }
            Front::Desktop | Front::Unknown | Front::Gone => self.last = None,
        }
        (Some(front), false)
    }
}

/// Tells the gate that nothing is known once the watch ends without being asked to, so a dead
/// watch leaves no note hidden. Only Windows has a watch.
#[cfg(any(windows, test))]
struct FailOpen<F: Fn(Front)> {
    tell: F,
    asked: bool,
}

#[cfg(any(windows, test))]
impl<F: Fn(Front)> Drop for FailOpen<F> {
    fn drop(&mut self) {
        if !self.asked {
            (self.tell)(Front::Unknown);
        }
    }
}

const NAMES_FILE: &str = "program-names.json";
const MAX_NAMES: usize = 100;
const MAX_NAME_CHARS: usize = 80;

/// The names programs call themselves ("Microsoft Excel"), for the ones notes were pinned to, so
/// a note says it also while its program is not running. In the app's data folder, never a window
/// title; a program no note is pinned to any more is forgotten ([`Names::retain`]).
#[derive(Debug)]
pub struct Names {
    path: PathBuf,
}

impl Names {
    pub fn open(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(NAMES_FILE),
        }
    }

    /// Empty without a file or with a broken one. A read that fails is an error: nothing may be
    /// written over names that could not be read.
    fn all(&self) -> std::io::Result<BTreeMap<String, String>> {
        let bytes = match read_capped(&self.path, 64 * 1024) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(bytes
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default())
    }

    /// The name of `program`: the one remembered, else its file name without `.exe`.
    pub fn of(&self, program: ProgramName) -> String {
        self.all()
            .unwrap_or_default()
            .get(program.as_str())
            .map(|name| clean(name))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| program.label().to_owned())
    }

    fn lock(&self) -> std::io::Result<HeldLock> {
        take_lock(
            &lock_path_beside(&self.path),
            META_LOCK_WAIT,
            std::time::Duration::from_millis(5),
        )
    }

    fn write(&self, all: &BTreeMap<String, String>) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(all).map_err(std::io::Error::other)?;
        write_atomic(&self.path, &bytes)
    }

    /// Forgets the names of programs not in `used`. `used` is asked under this file's lock, so a
    /// note pinned meanwhile is not missed: its name is written after. `None` when it cannot be
    /// told, then nothing goes.
    pub fn retain(
        &self,
        used: impl FnOnce() -> Option<HashSet<ProgramName>>,
    ) -> std::io::Result<()> {
        if self.all()?.is_empty() {
            return Ok(());
        }
        let _lock = self.lock()?;
        let Some(used) = used() else {
            return Ok(());
        };
        let mut all = self.all()?;
        let before = all.len();
        all.retain(|file, _| ProgramName::parse(file).is_some_and(|file| used.contains(&file)));
        if all.len() == before {
            return Ok(());
        }
        self.write(&all)
    }

    pub fn remember(&self, program: ProgramName, name: &str) -> std::io::Result<()> {
        let _lock = self.lock()?;
        let mut all = self.all()?;
        if all.len() >= MAX_NAMES && !all.contains_key(program.as_str()) {
            all.pop_first();
        }
        all.insert(program.as_str().to_owned(), clean(name));
        self.write(&all)
    }
}

fn clean(name: &str) -> String {
    without_invisible(name)
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect()
}

/// A program with an open window, as the menu offers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenProgram {
    /// The file name kept in `meta.json`.
    pub file: ProgramName,
    /// Its own description ("Microsoft Excel"), else the file name without `.exe`.
    pub name: String,
}

/// One entry per program file, sorted by the shown name, at most [`MAX_PROGRAMS`].
pub fn offer(mut found: Vec<OpenProgram>) -> Vec<OpenProgram> {
    found.sort_by(|a, b| a.file.as_str().cmp(b.file.as_str()));
    found.dedup_by(|a, b| a.file == b.file);
    found.sort_by_key(|program| program.name.to_lowercase());
    found.truncate(MAX_PROGRAMS);
    found
}

#[cfg(windows)]
pub use platform::{front, open_programs, watch, Watch};

#[cfg(windows)]
mod platform {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::sync::mpsc;

    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW,
        GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongW, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, KillTimer, PeekMessageW,
        PostThreadMessageW, SetTimer, EVENT_SYSTEM_FOREGROUND, GA_ROOTOWNER, GWL_EXSTYLE, GW_OWNER,
        MSG, PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_TIMER, WS_EX_APPWINDOW,
        WS_EX_TOOLWINDOW,
    };

    use super::{
        classify, offer, FailOpen, Follow, Front, OpenProgram, ProgramName, Reading, FRAME_CLASS,
    };
    use crate::project_sticky::SETTLE;

    fn pid_of(window: HWND) -> u32 {
        let mut pid = 0u32;
        // SAFETY: the handle is passed by value (a window gone meanwhile gives 0); `pid` lives on
        // this frame for the call.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        pid
    }

    fn class_of(window: HWND) -> String {
        let mut buffer = [0u16; 128];
        // SAFETY: `buffer` holds the number of units passed and outlives the call.
        let read = unsafe { GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
        String::from_utf16_lossy(&buffer[..usize::try_from(read).unwrap_or(0)])
    }

    /// The path of the process `pid`'s program.
    fn exe_of(pid: u32) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt as _;
        if pid == 0 {
            return None;
        }
        // SAFETY: plain call with a process ID; a null handle means it failed.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let mut buffer = vec![0u16; 32_768];
        let mut size = buffer.len() as u32;
        // SAFETY: `buffer` holds `size` units and outlives the call, which writes at most that
        // many; `process` is the handle opened above.
        let read = unsafe {
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut size)
        };
        // SAFETY: `process` was opened above and is closed exactly once.
        unsafe { CloseHandle(process) };
        if read == 0 {
            return None;
        }
        let path = buffer.get(..size as usize)?;
        Some(std::ffi::OsString::from_wide(path).into())
    }

    struct Framed {
        frame: u32,
        found: u32,
    }

    /// The first child of a frame that another process owns: the Store app inside.
    unsafe extern "system" fn framed_child(child: HWND, data: LPARAM) -> i32 {
        // SAFETY: `data` is the `Framed` that `program_pid` lends for the whole enumeration.
        let framed = unsafe { &mut *(data as *mut Framed) };
        let pid = pid_of(child);
        if pid != 0 && pid != framed.frame {
            framed.found = pid;
            return 0;
        }
        1
    }

    /// The process whose program the window shows; `None` for a frame whose app is not there.
    fn program_pid(window: HWND, class: &str) -> Option<u32> {
        let pid = pid_of(window);
        if class != FRAME_CLASS {
            return Some(pid);
        }
        let mut framed = Framed {
            frame: pid,
            found: 0,
        };
        // SAFETY: the callback gets a pointer to `framed`, which outlives the call; the call
        // returns only after the last callback.
        unsafe {
            EnumChildWindows(
                window,
                Some(framed_child),
                std::ptr::addr_of_mut!(framed) as LPARAM,
            )
        };
        (framed.found != 0).then_some(framed.found)
    }

    fn name_of(exe: &std::path::Path) -> Option<ProgramName> {
        ProgramName::parse(exe.file_name()?.to_str()?)
    }

    fn own(window: HWND) -> bool {
        // SAFETY: the current process ID takes nothing; `GetAncestor` takes the handle by value.
        let (me, root) = unsafe { (GetCurrentProcessId(), GetAncestor(window, GA_ROOTOWNER)) };
        pid_of(window) == me || (!root.is_null() && pid_of(root) == me)
    }

    /// What is in front now.
    pub fn front() -> Front {
        match look() {
            Reading::Front(front) => front,
            Reading::Pending => Front::Keep,
        }
    }

    fn look() -> Reading {
        // SAFETY: takes nothing and returns a handle or null.
        let window = unsafe { GetForegroundWindow() };
        // Between two windows none is in front.
        if window.is_null() {
            return Reading::Front(Front::Keep);
        }
        let class = class_of(window);
        let pid = program_pid(window, &class);
        if pid.is_none() && !own(window) {
            return Reading::Pending;
        }
        let program = pid.and_then(exe_of).and_then(|exe| name_of(&exe));
        Reading::Front(classify(own(window), &class, program))
    }

    /// Whether `program` has a window the person can see now.
    fn has_window(program: ProgramName) -> bool {
        windows_now()
            .into_iter()
            // SAFETY: takes the handle by value; a window gone meanwhile answers 0.
            .filter(|&window| listed(window) && unsafe { IsIconic(window) } == 0)
            .any(|window| {
                let class = class_of(window);
                program_pid(window, &class)
                    .and_then(exe_of)
                    .and_then(|exe| name_of(&exe))
                    == Some(program)
            })
    }

    /// Whether the window is one the task bar would show. Its title is only asked for its length.
    fn listed(window: HWND) -> bool {
        // SAFETY: all take the handle by value; `cloaked` lives for the call and its size is
        // passed with it.
        unsafe {
            if IsWindowVisible(window) == 0 || GetWindowTextLengthW(window) == 0 {
                return false;
            }
            let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            if style & WS_EX_TOOLWINDOW != 0 {
                return false;
            }
            if !GetWindow(window, GW_OWNER).is_null() && style & WS_EX_APPWINDOW == 0 {
                return false;
            }
            let mut cloaked = 0u32;
            let read = DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                std::ptr::addr_of_mut!(cloaked).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            );
            read != 0 || cloaked == 0
        }
    }

    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> i32 {
        // SAFETY: `data` is the vector `open_programs` lends for the whole enumeration.
        let windows = unsafe { &mut *(data as *mut Vec<HWND>) };
        windows.push(window);
        i32::from(windows.len() < 2_000)
    }

    fn windows_now() -> Vec<HWND> {
        let mut windows: Vec<HWND> = Vec::new();
        // SAFETY: the callback gets a pointer to `windows`, which outlives the call.
        unsafe { EnumWindows(Some(collect), std::ptr::addr_of_mut!(windows) as LPARAM) };
        windows
    }

    /// The programs with an open window, without Hangar Note and the shell's surfaces.
    pub fn open_programs() -> Vec<OpenProgram> {
        let found = windows_now()
            .into_iter()
            .filter(|window| listed(*window))
            .filter_map(|window| {
                let class = class_of(window);
                let exe = exe_of(program_pid(window, &class)?)?;
                let file = name_of(&exe)?;
                if classify(own(window), &class, Some(file)) != Front::Program(file) {
                    return None;
                }
                let description = crate::foreground::description_of(&exe);
                let name = crate::foreground::display_name(description.as_deref(), &exe)
                    .unwrap_or_else(|| file.label().to_owned());
                Some(OpenProgram { file, name })
            })
            .collect();
        offer(found)
    }

    thread_local! {
        /// The running settle timer of the watching thread.
        static TIMER: Cell<usize> = const { Cell::new(0) };
    }

    /// (Re)starts the thread's settle timer.
    fn arm() {
        TIMER.with(|timer| {
            // SAFETY: a timer of this thread without window or callback; an existing ID is
            // replaced by it.
            let id = unsafe {
                SetTimer(
                    std::ptr::null_mut(),
                    timer.get(),
                    SETTLE.as_millis() as u32,
                    None,
                )
            };
            timer.set(id);
        });
    }

    /// Restarts the settle timer: the window in front is read once it stayed for [`SETTLE`].
    unsafe extern "system" fn changed(
        _hook: HWINEVENTHOOK,
        _event: u32,
        _window: HWND,
        _object: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        arm();
    }

    fn follow_up<F: Fn(Front)>(follow: &mut Follow, watched: &FailOpen<F>) {
        let (front, again) = follow.take(look(), has_window);
        if let Some(front) = front {
            (watched.tell)(front);
        }
        if again {
            arm();
        }
    }

    /// The running watch; dropping it ends the hook and its thread.
    #[derive(Debug)]
    pub struct Watch {
        thread: u32,
        running: std::thread::JoinHandle<()>,
    }

    impl Watch {
        /// Whether the thread still watches.
        pub fn alive(&self) -> bool {
            !self.running.is_finished()
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            // An ended thread's ID can belong to a new thread, which must not be told to quit.
            if self.alive() {
                // SAFETY: posts a message by the ID of a thread seen running just now.
                unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
            }
        }
    }

    /// Tells `on_front` what is in front, now and after every change that held for [`SETTLE`],
    /// from a thread of its own that sleeps between the system's events. `None` when the hook is
    /// refused.
    pub fn watch(on_front: impl Fn(Front) + Send + 'static) -> Option<Watch> {
        let (ready, started) = mpsc::channel();
        let running = std::thread::Builder::new()
            .name("program-watch".into())
            .spawn(move || {
                // SAFETY: zero is a valid `MSG`.
                let mut message: MSG = unsafe { std::mem::zeroed() };
                // SAFETY: creates this thread's message queue, so a quit posted at once arrives.
                unsafe {
                    PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                }
                // SAFETY: an out of context hook: no DLL is injected, the callback runs on this
                // thread while it waits for messages.
                let hook = unsafe {
                    SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        std::ptr::null_mut(),
                        Some(changed),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    )
                };
                // SAFETY: takes nothing.
                let thread = (!hook.is_null()).then(|| unsafe { GetCurrentThreadId() });
                if ready.send(thread).is_err() || hook.is_null() {
                    return;
                }
                let mut watched = FailOpen {
                    tell: on_front,
                    asked: false,
                };
                let mut follow = Follow::default();
                follow_up(&mut follow, &watched);
                loop {
                    // SAFETY: `message` lives on this frame; 0 is a quit, -1 an error.
                    let got = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
                    if got <= 0 {
                        watched.asked = got == 0;
                        break;
                    }
                    if message.message == WM_TIMER && message.hwnd.is_null() {
                        // SAFETY: ends the timer this thread set.
                        unsafe { KillTimer(std::ptr::null_mut(), message.wParam) };
                        TIMER.set(0);
                        follow_up(&mut follow, &watched);
                    } else {
                        // SAFETY: a message just read.
                        unsafe { DispatchMessageW(&message) };
                    }
                }
                // SAFETY: the hook set above, on the thread that set it.
                unsafe { UnhookWinEvent(hook) };
            })
            .ok()?;
        started.recv().ok()?.map(|thread| Watch { thread, running })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::NoteKey;

    fn name(file: &str) -> ProgramName {
        ProgramName::parse(file).unwrap()
    }

    fn key() -> NoteKey {
        NoteKey {
            scope: "general".to_owned(),
            id: "n".to_owned(),
        }
    }

    fn settle(gate: &ProgramGate, front: Front) -> Vec<Step> {
        gate.propose(front)
            .map_or_else(Vec::new, |token| gate.settle(token))
    }

    #[test]
    fn only_a_plain_program_file_name_is_kept() {
        assert_eq!(name("Excel.EXE").as_str(), "excel.exe");
        assert_eq!(name("excel.exe").label(), "excel");
        for bad in [
            "",
            ".exe",
            "excel",
            r"c:\x\excel.exe",
            "a/b.exe",
            "a\n.exe",
            "exc\u{200b}el.exe",
            "\u{202e}lecxe.exe",
            &format!("{}.exe", "a".repeat(MAX_PROGRAM_BYTES)),
        ] {
            assert_eq!(ProgramName::parse(bad), None, "{bad}");
        }
        assert_eq!(format!("{:?}", name("excel.exe")), "ProgramName(..)");
    }

    #[test]
    fn the_window_in_front_is_read_by_owner_class_and_program() {
        let excel = Some(name("excel.exe"));
        assert_eq!(classify(true, "Window", excel), Front::Keep);
        assert_eq!(classify(false, "Shell_TrayWnd", excel), Front::Keep);
        assert_eq!(
            classify(false, "Window", Some(name("SearchHost.exe"))),
            Front::Keep
        );
        for class in [
            "NotifyIconOverflowWindow",
            "TopLevelWindowForOverflowXamlIsland",
        ] {
            assert_eq!(classify(false, class, excel), Front::Keep);
        }
        for passing in ["searchapp.exe", "searchui.exe"] {
            assert_eq!(classify(false, "Window", Some(name(passing))), Front::Keep);
        }
        assert_eq!(classify(false, "Progman", excel), Front::Desktop);
        assert_eq!(classify(false, "XLMAIN", None), Front::Unknown);
        assert_eq!(
            classify(false, "XLMAIN", excel),
            Front::Program(name("excel.exe"))
        );
    }

    #[test]
    fn a_pinned_note_shows_with_its_program_and_own_windows_change_nothing() {
        let gate = ProgramGate::default();
        assert!(gate
            .track("note", key(), name("excel.exe"), false)
            .is_none());
        let steps = settle(&gate, Front::Program(name("firefox.exe")));
        assert!(matches!(steps.as_slice(), [Step::Hide { .. }]));
        // The notes area in front: hidden stays hidden.
        assert!(settle(&gate, Front::Keep).is_empty());
        assert!(gate.is_hidden("note"));
        let steps = settle(&gate, Front::Program(name("excel.exe")));
        assert!(matches!(steps.as_slice(), [Step::Show { .. }]));
        // The note itself clicked: shown stays shown.
        gate.focused("note");
        assert!(settle(&gate, Front::Keep).is_empty());
        assert!(!gate.is_hidden("note"));
        // The desktop right after the note had the focus: it hides once the focus left.
        let loss = gate.blurred("note").unwrap();
        assert!(settle(&gate, Front::Desktop).is_empty());
        assert!(matches!(
            gate.left("note", loss.token),
            Some(Step::Hide { .. })
        ));
    }

    /// The other order: the focus left first, then the desktop comes.
    #[test]
    fn a_note_left_before_the_desktop_comes_hides_with_it() {
        let gate = ProgramGate::default();
        gate.focused("note");
        assert!(gate
            .track("note", key(), name("excel.exe"), false)
            .is_none());
        let loss = gate.blurred("note").unwrap();
        assert!(gate.left("note", loss.token).is_none());
        assert!(matches!(
            settle(&gate, Front::Desktop).as_slice(),
            [Step::Hide { .. }]
        ));
    }

    #[test]
    fn a_program_without_a_window_hides_its_notes_but_not_the_one_brought_forward() {
        let excel = name("excel.exe");
        let mut follow = Follow::default();
        let front = |front| Reading::Front(front);
        let tell = |follow: &mut Follow, reading, there: bool| follow.take(reading, |_| there).0;
        assert_eq!(
            tell(&mut follow, front(Front::Program(excel)), true),
            Some(Front::Program(excel))
        );
        assert_eq!(
            tell(&mut follow, front(Front::Keep), true),
            Some(Front::Keep)
        );
        assert_eq!(
            tell(&mut follow, front(Front::Keep), false),
            Some(Front::Gone)
        );
        assert_eq!(
            tell(&mut follow, front(Front::Keep), false),
            Some(Front::Keep)
        );

        let gate = ProgramGate::default();
        gate.seed(Front::Program(excel));
        assert!(gate.track("shown", key(), excel, false).is_none());
        assert!(gate.track("held", key(), excel, true).is_none());
        let steps = settle(&gate, Front::Gone);
        assert!(matches!(steps.as_slice(), [Step::Hide { label, .. }] if label == "shown"));
    }

    #[test]
    fn a_store_frame_without_its_app_is_looked_at_again_a_limited_number_of_times() {
        let mut follow = Follow::default();
        for _ in 0..MAX_PENDING {
            assert_eq!(follow.take(Reading::Pending, |_| true), (None, true));
        }
        assert_eq!(
            follow.take(Reading::Pending, |_| true),
            (Some(Front::Unknown), false)
        );
    }

    #[test]
    fn a_watch_that_ends_by_itself_says_that_nothing_is_known() {
        let told = std::cell::RefCell::new(Vec::new());
        for asked in [true, false] {
            drop(FailOpen {
                tell: |front| told.borrow_mut().push(front),
                asked,
            });
        }
        assert_eq!(*told.borrow(), [Front::Unknown]);
    }

    #[test]
    fn remembered_names_outlast_the_program() {
        let dir = crate::test_support::TempDir::new("program-names");
        let names = Names::open(dir.path());
        assert_eq!(names.of(name("excel.exe")), "excel");
        names
            .remember(name("excel.exe"), "Microsoft\u{202e} Excel")
            .unwrap();
        assert_eq!(
            Names::open(dir.path()).of(name("excel.exe")),
            "Microsoft Excel"
        );
    }

    #[test]
    fn names_of_programs_no_note_uses_any_more_are_forgotten() {
        let dir = crate::test_support::TempDir::new("program-names-retain");
        let names = Names::open(dir.path());
        names
            .remember(name("excel.exe"), "Microsoft Excel")
            .unwrap();
        names.remember(name("code.exe"), "Editor").unwrap();
        // Not known which are used: nothing goes.
        names.retain(|| None).unwrap();
        assert_eq!(names.of(name("code.exe")), "Editor");
        // Another process adds one while this one has not seen it: the file counts, not memory.
        Names::open(dir.path())
            .remember(name("word.exe"), "Writer")
            .unwrap();
        names
            .retain(|| Some(HashSet::from([name("excel.exe"), name("word.exe")])))
            .unwrap();
        assert_eq!(names.of(name("excel.exe")), "Microsoft Excel");
        assert_eq!(names.of(name("word.exe")), "Writer");
        assert_eq!(names.of(name("code.exe")), "code");
        let text = std::fs::read_to_string(dir.path().join(NAMES_FILE)).unwrap();
        assert!(!text.contains("code.exe"));
    }

    /// ADR 0052: a dead watch hides nothing, also one that never started.
    #[test]
    fn a_watch_that_cannot_start_shows_what_the_seeded_front_hid() {
        let gate = ProgramGate::default();
        gate.seed(Front::Desktop);
        let step = gate.track("note", key(), name("excel.exe"), false);
        assert!(matches!(step, Some(Step::Hide { .. })));
        let (watch, steps) = start_watch(&gate, || Some(()));
        assert!(watch.is_some() && steps.is_empty() && gate.is_hidden("note"));
        let (watch, steps) = start_watch(&gate, || None::<()>);
        assert!(watch.is_none());
        assert!(matches!(steps.as_slice(), [Step::Show { .. }]));
        assert!(!gate.is_hidden("note"));
        // Asked again with a further note: nothing is left to show.
        assert!(start_watch(&gate, || None::<()>).1.is_empty());
    }

    /// The hiding waits for the focus to leave; a front that says nothing comes meanwhile.
    #[test]
    fn a_deferred_hiding_is_not_lost_to_a_front_that_says_nothing() {
        for keep_first in [true, false] {
            let gate = ProgramGate::default();
            gate.seed(Front::Program(name("excel.exe")));
            gate.focused("note");
            assert!(gate
                .track("note", key(), name("excel.exe"), false)
                .is_none());
            assert!(settle(&gate, Front::Gone).is_empty());
            if keep_first {
                assert!(settle(&gate, Front::Keep).is_empty());
            }
            let loss = gate.blurred("note").unwrap();
            assert!(
                matches!(gate.left("note", loss.token), Some(Step::Hide { .. })),
                "keep first: {keep_first}"
            );
            assert!(settle(&gate, Front::Keep).is_empty());
            assert!(gate.is_hidden("note"));
        }
        // What the person brought forward stays.
        let gate = ProgramGate::default();
        gate.seed(Front::Program(name("excel.exe")));
        gate.focused("note");
        gate.track("note", key(), name("excel.exe"), true);
        assert!(settle(&gate, Front::Gone).is_empty());
        assert!(settle(&gate, Front::Keep).is_empty());
        let loss = gate.blurred("note").unwrap();
        assert!(gate.left("note", loss.token).is_none());
        assert!(!gate.is_hidden("note"));
    }

    /// Another program holding the file for a moment must not cost the names.
    #[cfg(windows)]
    #[test]
    fn a_names_file_that_cannot_be_read_is_not_written_over() {
        let dir = crate::test_support::TempDir::new("program-names-locked");
        let names = Names::open(dir.path());
        names
            .remember(name("excel.exe"), "Microsoft Excel")
            .unwrap();
        let file = std::fs::File::open(dir.path().join(NAMES_FILE)).unwrap();
        file.lock().unwrap();
        assert!(names.remember(name("code.exe"), "Editor").is_err());
        assert!(names.retain(|| Some(HashSet::new())).is_err());
        drop(file);
        assert_eq!(names.of(name("excel.exe")), "Microsoft Excel");
    }

    /// Chosen in the note's menu, so Hangar Note is in front: the note shows until another
    /// program comes, also the one that was in front before.
    #[test]
    fn a_hold_taken_in_an_own_window_ends_with_the_next_program() {
        let gate = ProgramGate::default();
        gate.seed(Front::Keep);
        assert!(gate.track("note", key(), name("excel.exe"), true).is_none());
        let steps = settle(&gate, Front::Program(name("firefox.exe")));
        assert!(matches!(steps.as_slice(), [Step::Hide { .. }]));
        assert!(settle(&gate, Front::Keep).is_empty());
        assert!(gate.summon("note"));
        assert!(!gate.is_hidden("note"));
        let steps = settle(&gate, Front::Program(name("firefox.exe")));
        assert!(matches!(steps.as_slice(), [Step::Hide { .. }]));
    }

    #[test]
    fn at_the_start_a_note_follows_the_seeded_front() {
        let gate = ProgramGate::default();
        gate.seed(Front::Desktop);
        let step = gate.track("note", key(), name("excel.exe"), false);
        assert!(matches!(step, Some(Step::Hide { .. })));
        // Without knowledge of the front every note shows.
        assert!(matches!(
            settle(&gate, Front::Unknown).as_slice(),
            [Step::Show { .. }]
        ));
    }

    #[test]
    fn each_program_is_offered_once_by_name() {
        let program = |file: &str, shown: &str| OpenProgram {
            file: name(file),
            name: shown.to_owned(),
        };
        let offered = offer(vec![
            program("b.exe", "zeta"),
            program("a.exe", "Alpha"),
            program("b.exe", "zeta"),
        ]);
        assert_eq!(
            offered,
            [program("a.exe", "Alpha"), program("b.exe", "zeta")]
        );
    }
}
