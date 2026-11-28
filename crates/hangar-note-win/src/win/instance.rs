//! One instance per user session: a named mutex marks the running instance, and a second start
//! hands its arguments to it through `WM_COPYDATA` to a hidden message-only window, then ends.
//! The names are in `crate::instance`.

use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::core::{Error, Result, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HANDLE, LPARAM, LRESULT,
    WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowExW, GetWindowThreadProcessId, SendMessageTimeoutW,
    HWND_MESSAGE, SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA,
};

use super::wide;
use super::window::{create, Window, WindowClass, WindowHandler, WindowSpec};
use crate::instance::{
    decode_args, encode_args, COPYDATA_KIND, MAX_FORWARD_UNITS, MUTEX_NAME, RECEIVER_CLASS,
};

/// Held by the running instance; the mutex goes away with it.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// `Some` if this is the first instance in the session, `None` if another one runs.
pub fn acquire() -> Result<Option<InstanceGuard>> {
    let name = wide(MUTEX_NAME);
    // SAFETY: default security, not owned (only its existence matters), a NUL-terminated name
    // that outlives the call.
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }?;
    // SAFETY: no arguments; read right after the call it belongs to.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let guard = InstanceGuard(handle);
    Ok((!existed).then_some(guard))
}

/// Hands `args` to the running instance. Waits up to two seconds for its receiver, which a
/// first instance that is still starting may not have created yet.
pub fn forward(args: &[String]) -> Result<()> {
    let class = wide(RECEIVER_CLASS);
    let deadline = Instant::now() + Duration::from_secs(2);
    let target = loop {
        // SAFETY: searches message-only windows by a NUL-terminated class name.
        let found =
            unsafe { FindWindowExW(Some(HWND_MESSAGE), None, PCWSTR(class.as_ptr()), None) };
        match found {
            Ok(hwnd) if !hwnd.is_invalid() => break hwnd,
            _ if Instant::now() >= deadline => {
                return Err(Error::from(HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0)))
            }
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let mut pid = 0u32;
    // SAFETY: `pid` is a local the call fills.
    unsafe { GetWindowThreadProcessId(target, Some(&mut pid)) };
    if pid != 0 {
        // This start came from the user, so it may hand the foreground to the running instance,
        // which then brings its window to the front.
        // SAFETY: plain value.
        let _ = unsafe { AllowSetForegroundWindow(pid) };
    }
    let payload = encode_args(args);
    let data = COPYDATASTRUCT {
        dwData: COPYDATA_KIND,
        cbData: (payload.len() * 2) as u32,
        lpData: payload.as_ptr() as *mut _,
    };
    let mut result = 0usize;
    // SAFETY: `data` and `payload` live through the call; Windows copies them into the receiving
    // process before it is delivered, so a timeout leaves nothing dangling.
    let sent = unsafe {
        SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&data as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut result),
        )
    };
    if sent.0 == 0 || result != 1 {
        return Err(Error::from_thread());
    }
    Ok(())
}

type OnArgs = Box<dyn Fn(Vec<String>)>;

struct Receiver {
    on_args: OnArgs,
}

impl WindowHandler for Receiver {
    fn on_message(&self, _: Window, msg: u32, _: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        if msg != WM_COPYDATA || lparam.0 == 0 {
            return None;
        }
        // SAFETY: for WM_COPYDATA, lParam points to a COPYDATASTRUCT that Windows keeps valid
        // while this message is handled.
        let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        let units = data.cbData as usize / 2;
        if data.dwData != COPYDATA_KIND
            || data.cbData % 2 != 0
            || units > MAX_FORWARD_UNITS
            || (units > 0 && data.lpData.is_null())
        {
            return Some(LRESULT(0));
        }
        let slice: &[u16] = if units == 0 {
            &[]
        } else {
            // SAFETY: Windows copied `cbData` bytes to `lpData` for this message; the length was
            // checked above, and the alignment of a copied block suits u16.
            unsafe { std::slice::from_raw_parts(data.lpData as *const u16, units) }
        };
        match decode_args(slice) {
            Some(args) => {
                (self.on_args)(args);
                Some(LRESULT(1))
            }
            None => Some(LRESULT(0)),
        }
    }
}

/// The hidden window a second start talks to. Keep `class` alive as long as the window.
pub fn create_receiver(on_args: OnArgs) -> Result<(WindowClass, Window)> {
    let class = WindowClass::register(RECEIVER_CLASS)?;
    let window = create(
        &class,
        &WindowSpec {
            title: "",
            style: WINDOW_STYLE(0),
            ex_style: WINDOW_EX_STYLE(0),
            parent: Some(HWND_MESSAGE),
            bounds: None,
        },
        Rc::new(Receiver { on_args }),
    )?;
    Ok((class, window))
}
