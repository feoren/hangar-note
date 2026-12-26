//! Shows a note's file or a notes folder in the system's file manager. Modeled on Hangar's
//! `desktop.rs` (MIT, same owner): the paths come from the notes store only, never from the
//! window, and the programs start as an argv array without a shell.
//!
//! Windows: `explorer.exe` parses its command line itself and does not understand the C runtime
//! quoting of a whole argument, so its one argument is passed raw: `/select,"<file>"` or
//! `"<folder>"`. A Windows path cannot contain `"`, so the quotes cannot be broken out of.
//! (Hangar opens folders through `ShellExecuteExW`; for its own notes folders the raw argument is
//! enough.)
//!
//! Web pages: only the fixed product pages of the Hangar family (`family::PRODUCT_PAGES`, ADR
//! 0013) open, in the default browser. On Windows through `ShellExecuteW`, not explorer.exe, which
//! parses its own command line (Hangar's `desktop.rs` found it opening a folder window for some
//! addresses); elsewhere through the platform's opener with the address as its one argument.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Program and arguments that show `file` selected (Linux: its folder opens).
pub fn reveal_command(file: &Path) -> (PathBuf, Vec<OsString>) {
    #[cfg(windows)]
    {
        let mut arg = OsString::from("/select,\"");
        arg.push(file.as_os_str());
        arg.push("\"");
        (explorer(), vec![arg])
    }
    #[cfg(target_os = "macos")]
    {
        (
            PathBuf::from("/usr/bin/open"),
            vec!["-R".into(), file.as_os_str().to_owned()],
        )
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        folder_command(file.parent().unwrap_or(file))
    }
}

/// Program and arguments that open `folder`.
pub fn folder_command(folder: &Path) -> (PathBuf, Vec<OsString>) {
    #[cfg(windows)]
    {
        let mut arg = OsString::from("\"");
        arg.push(folder.as_os_str());
        arg.push("\"");
        (explorer(), vec![arg])
    }
    #[cfg(target_os = "macos")]
    {
        (
            PathBuf::from("/usr/bin/open"),
            vec![folder.as_os_str().to_owned()],
        )
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        (
            PathBuf::from("xdg-open"),
            vec![folder.as_os_str().to_owned()],
        )
    }
}

#[cfg(windows)]
fn explorer() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("explorer.exe")
}

fn spawn((program, args): (PathBuf, Vec<OsString>)) -> io::Result<()> {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for arg in &args {
            command.raw_arg(arg);
        }
    }
    #[cfg(not(windows))]
    command.args(args);
    crate::linux_session::scrub_child(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

/// Program and arguments that open the web page `url` (not on Windows, see [`open_web_page`]).
#[cfg(not(windows))]
pub fn web_page_command(url: &str) -> (PathBuf, Vec<OsString>) {
    #[cfg(target_os = "macos")]
    let program = PathBuf::from("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let program = PathBuf::from("xdg-open");
    (program, vec![OsString::from(url)])
}

/// Opens `url` in the default browser, when it is one of the family's product pages; any other
/// address is refused before anything starts.
pub fn open_web_page(url: &str) -> io::Result<()> {
    if !crate::family::PRODUCT_PAGES.contains(&url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a product page of the Hangar family",
        ));
    }
    #[cfg(windows)]
    {
        shell_open(url.as_ref())
    }
    #[cfg(not(windows))]
    {
        let (program, args) = web_page_command(url);
        let mut command = Command::new(program);
        command.args(args);
        crate::linux_session::scrub_child(&mut command);
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // The opener ends at once; reaped so no zombie remains.
        std::thread::Builder::new()
            .name("open-page-wait".into())
            .spawn(move || {
                let _ = child.wait();
            })?;
        Ok(())
    }
}

/// "open" of `address` through the shell, which hands a web address to the default browser.
#[cfg(windows)]
fn shell_open(address: &std::ffi::OsStr) -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    use std::os::windows::ffi::OsStrExt as _;
    let wide = |text: &std::ffi::OsStr| -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    };
    let verb = wide("open".as_ref());
    let file = wide(address);
    // ShellExecute may hand the address to shell extensions activated through COM, some of which
    // need a single-threaded apartment; Microsoft asks for this initialization first.
    let _apartment = ComApartment::enter();
    // SAFETY: both buffers are zero-terminated UTF-16 that live until the call returns; the
    // window handle, the parameters and the directory may be null (ShellExecuteW, Microsoft
    // Learn).
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success; smaller ones are error codes.
    let code = result as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "nothing opened (ShellExecute {code})"
        )))
    }
}

/// COM on the calling thread as a single-threaded apartment without OLE1 DDE, for as long as the
/// value lives. Left again on drop only when this call entered it (`S_OK`) or entered it once more
/// (`S_FALSE`); a thread already in another apartment (`RPC_E_CHANGED_MODE`) stays as it was.
#[cfg(windows)]
struct ComApartment {
    entered: bool,
    /// Not `Send`: COM state belongs to one thread.
    _thread: std::marker::PhantomData<*const ()>,
}

#[cfg(windows)]
impl ComApartment {
    fn enter() -> Self {
        use windows_sys::Win32::Foundation::{S_FALSE, S_OK};
        use windows_sys::Win32::System::Com::{
            CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        // SAFETY: the reserved pointer must be null; the flags are valid COINIT values. The call
        // only changes the calling thread's COM state, which `Drop` balances.
        let result = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).cast_unsigned(),
            )
        };
        Self {
            entered: result == S_OK || result == S_FALSE,
            _thread: std::marker::PhantomData,
        }
    }
}

#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.entered {
            // SAFETY: pairs the successful CoInitializeEx of `enter` on this same thread; the
            // value is not `Send`, so it is dropped where it was made.
            unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// Opens `file` in its default program. Only for a path of the notes store whose type is on the
/// allow list of attachments (`attachments::action_of`): no shell and no command line, the path is
/// the one thing handed over.
pub fn open_file(file: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        shell_open(file.as_os_str())
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        let program = PathBuf::from("/usr/bin/open");
        #[cfg(not(target_os = "macos"))]
        let program = PathBuf::from("xdg-open");
        spawn((program, vec![file.as_os_str().to_owned()]))
    }
}

pub fn reveal(file: &Path) -> io::Result<()> {
    spawn(reveal_command(file))
}

pub fn open_folder(folder: &Path) -> io::Result<()> {
    spawn(folder_command(folder))
}

/// Shows the window `hwnd` without making it the active window (ADR 0017, a note from the
/// clipboard peeks): the person keeps typing where they were. Windows only; `hwnd` is the
/// handle of one of this app's own windows, as a number.
#[cfg(windows)]
pub fn show_without_focus(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
    // SAFETY: `ShowWindow` takes a window handle by value and reads no memory through it; a
    // handle that names no window (any longer) makes the call fail harmlessly. It only changes
    // the window's visibility and returns whether it was visible before; nothing to free.
    unsafe { ShowWindow(hwnd as *mut std::ffi::c_void, SW_SHOWNOACTIVATE) };
}

/// The system's quiet "asterisk" sound (ADR 0017): the clipboard held nothing a note could be
/// made of. No window, no focus taken; a person who turned the system sounds off hears nothing.
pub fn quiet_signal() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;
        // SAFETY: plays a system sound asynchronously; no pointers, nothing to free.
        unsafe { MessageBeep(MB_ICONASTERISK) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh thread enters the apartment, a nested entry counts too, and a thread already in the
    /// multithreaded apartment is left alone (nothing to undo on drop).
    #[cfg(windows)]
    #[test]
    fn com_is_entered_and_left_in_pairs() {
        use windows_sys::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED,
        };
        std::thread::spawn(|| {
            let outer = ComApartment::enter();
            assert!(outer.entered);
            let inner = ComApartment::enter();
            assert!(inner.entered);
        })
        .join()
        .unwrap();
        std::thread::spawn(|| {
            // SAFETY: null reserved pointer and a valid flag; balanced by the CoUninitialize
            // below on the same thread.
            let result =
                unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED.cast_unsigned()) };
            assert!(result >= 0);
            assert!(!ComApartment::enter().entered);
            // SAFETY: pairs the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        })
        .join()
        .unwrap();
    }

    #[test]
    fn only_the_familys_product_pages_open() {
        for url in [
            "https://example.com/",
            "https://hangar.feoren.com",
            "https://hangar.feoren.com/products/drive?x=1",
            "file:///C:/Windows/System32/calc.exe",
            "",
        ] {
            let error = open_web_page(url).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{url}");
        }
        #[cfg(not(windows))]
        {
            let (_, args) = web_page_command(crate::family::HANGAR_DRIVE_PAGE);
            assert_eq!(
                args,
                [OsString::from("https://hangar.feoren.com/products/drive")]
            );
        }
    }

    #[test]
    fn the_file_manager_gets_one_quoted_argument() {
        if cfg!(windows) {
            let (program, args) = reveal_command(Path::new(r"C:\Users\A B\n,1.md"));
            assert!(program.ends_with("explorer.exe"));
            assert_eq!(args, [OsString::from(r#"/select,"C:\Users\A B\n,1.md""#)]);
            let (_, args) = folder_command(Path::new(r"C:\x y"));
            assert_eq!(args, [OsString::from(r#""C:\x y""#)]);
        } else {
            let (_, args) = folder_command(Path::new("/a b"));
            assert_eq!(args, [OsString::from("/a b")]);
        }
    }
}
