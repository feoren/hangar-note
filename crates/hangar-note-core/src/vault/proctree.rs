//! The process tree of one git call, so a timeout ends git and everything it started (security
//! review N2): Git for Windows' `cmd\git.exe` starts `mingw64\bin\git.exe` (or `ucrt64`), which
//! a plain kill of the first process leaves running.
//!
//! - Windows: the process starts suspended, joins a Job Object with
//!   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, and only then runs, so nothing it starts escapes the
//!   job. Ending the tree is `TerminateJobObject`; closing the job's handle ends whatever is left.
//!   A call whose job cannot be made or joined is not run at all.
//! - Unix: git leads its own process group (`process_group(0)`, set by the caller); ending the
//!   tree signals the group.

use std::io;
use std::process::{Child, Command};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The tree of one started process.
pub(crate) struct Tree {
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
}

// SAFETY: the job handle is a kernel handle owned by this value alone; the Win32 calls made on it
// (`TerminateJobObject`, `CloseHandle`) may come from any thread.
#[cfg(windows)]
unsafe impl Send for Tree {}

impl Tree {
    /// Starts `command` inside a tree of its own.
    #[cfg(windows)]
    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {
        Self::start(command, None)
    }

    /// [`Self::spawn`] whose processes may each use `memory` bytes at most, and that end without
    /// a dialog when they break. Elsewhere than on Windows the limit does nothing.
    #[cfg(windows)]
    pub(crate) fn spawn_within(command: &mut Command, memory: usize) -> io::Result<(Child, Tree)> {
        Self::start(command, Some(memory))
    }

    #[cfg(windows)]
    fn start(command: &mut Command, memory: Option<usize>) -> io::Result<(Child, Tree)> {
        use std::os::windows::io::AsRawHandle as _;
        use std::os::windows::process::CommandExt as _;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        };
        use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;

        // SAFETY: no security attributes and no name: an unnamed job with default security.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let tree = Tree { job };
        // SAFETY: a plain C struct of integers, for which all zero bytes are a valid value.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if let Some(memory) = memory {
            info.BasicLimitInformation.LimitFlags |=
                JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            info.ProcessMemoryLimit = memory;
        }
        let size = u32::try_from(std::mem::size_of_val(&info))
            .map_err(|_| io::Error::other("job information too large"))?;
        // SAFETY: `job` is the valid handle made above, `info` lives for the call and `size` is
        // its size, as the information class asks.
        let set = unsafe {
            SetInformationJobObject(
                tree.job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size,
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
        let mut child = command.spawn()?;
        // SAFETY: both handles are valid: the job above and the process handle `child` owns.
        let assigned = unsafe { AssignProcessToJobObject(tree.job, child.as_raw_handle()) };
        if assigned == 0 {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        if let Err(error) = resume(child.id()) {
            tree.terminate(&mut child);
            return Err(error);
        }
        Ok((child, tree))
    }

    #[cfg(not(windows))]
    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {
        Ok((command.spawn()?, Tree {}))
    }

    #[cfg(not(windows))]
    pub(crate) fn spawn_within(command: &mut Command, _memory: usize) -> io::Result<(Child, Tree)> {
        Self::spawn(command)
    }

    /// Ends the whole tree and reaps the first process.
    pub(crate) fn terminate(&self, child: &mut Child) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            // SAFETY: `job` stays valid until `drop`.
            unsafe {
                TerminateJobObject(self.job, 1);
            }
        }
        #[cfg(unix)]
        {
            // Only while the child is not reaped: once its status is collected its pid, and so
            // the group id, may belong to another process (security review P1). An exited child
            // that is not reaped yet keeps the pid reserved as a zombie.
            let reaped = !matches!(child.try_wait(), Ok(None));
            if let Some(group) = i32::try_from(child.id()).ok().filter(|_| !reaped) {
                // SAFETY: `kill` with a negative pid signals the process group the child leads
                // (`process_group(0)`); it touches no memory of this process.
                unsafe {
                    libc::kill(-group, libc::SIGKILL);
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: closed once; with KILL_ON_JOB_CLOSE this also ends whatever is left in it.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.job);
        }
    }
}

/// Resumes the one thread of a process started suspended.
#[cfg(windows)]
fn resume(pid: u32) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessIdOfThread, OpenThread, ResumeThread, THREAD_QUERY_LIMITED_INFORMATION,
        THREAD_SUSPEND_RESUME,
    };

    // SAFETY: a snapshot of all threads; the process id is ignored for this flag.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut entry = THREADENTRY32 {
        dwSize: u32::try_from(std::mem::size_of::<THREADENTRY32>()).unwrap_or(u32::MAX),
        ..THREADENTRY32::default()
    };
    let mut resumed = 0;
    // SAFETY: `snapshot` is valid and `entry` is a writable THREADENTRY32 with `dwSize` set.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: plain call with a thread id; a null handle is checked.
            let thread = unsafe {
                OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                    0,
                    entry.th32ThreadID,
                )
            };
            if !thread.is_null() {
                // The thread id may have been reused since the snapshot: the opened thread must
                // belong to the started process, or nothing is resumed (security review P2).
                // SAFETY: `thread` is the valid handle opened above.
                let owner = unsafe { GetProcessIdOfThread(thread) };
                // SAFETY: `thread` is valid; resumed only when it is the process's own, and the
                // handle is closed once after its last use.
                let foreign = unsafe {
                    let foreign = owner != pid;
                    if !foreign && ResumeThread(thread) != u32::MAX {
                        resumed += 1;
                    }
                    CloseHandle(thread);
                    foreign
                };
                if foreign {
                    // SAFETY: closed once, after its last use.
                    unsafe { CloseHandle(snapshot) };
                    return Err(io::Error::other("a thread of another process"));
                }
            }
        }
        // SAFETY: as for `Thread32First`.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    // SAFETY: closed once, after its last use.
    unsafe { CloseHandle(snapshot) };
    if resumed == 0 {
        return Err(io::Error::other("the started process could not be resumed"));
    }
    Ok(())
}
