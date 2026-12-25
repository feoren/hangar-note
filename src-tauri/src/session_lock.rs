//! When the locked notes have to lock because of Windows (ADR 0053, "Lock state"): the screen is
//! locked, the user is switched, a remote session is cut off, the computer goes to standby, or
//! Windows ends (once that is certain: another program may still call off a shutdown).
//!
//! A hidden window on a thread of its own hears of it, so the app's main thread stays free to
//! take the views' last characters meanwhile. Windows may refuse the registration while its
//! services still start; it is tried again until it works, and until then
//! [`SessionWatch::may_unlock`] is false: without the news the notes would stay open behind a
//! locked screen.

#[cfg(windows)]
use std::sync::atomic::AtomicIsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(any(windows, test))]
use std::time::Duration;

use hangar_note_core::locked::state::LockReason;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Lock(LockReason),
    /// Back from standby: the time limit is checked now, a timer may be late.
    Woke,
}

/// The first wait after a refused registration; doubled each time up to [`LONGEST_WAIT`].
#[cfg(any(windows, test))]
const FIRST_WAIT: Duration = Duration::from_secs(1);
#[cfg(any(windows, test))]
const LONGEST_WAIT: Duration = Duration::from_secs(30);

#[cfg(any(windows, test))]
fn wait_before_retry(first: Duration, refused: u32) -> Duration {
    first
        .saturating_mul(1 << refused.saturating_sub(1).min(16))
        .min(LONGEST_WAIT.max(first))
}

#[derive(Default)]
struct Shared {
    registered: AtomicBool,
    stopping: AtomicBool,
    #[cfg(windows)]
    window: AtomicIsize,
}

/// Listens until it is dropped.
pub struct SessionWatch {
    shared: Arc<Shared>,
}

impl SessionWatch {
    /// `on_event` runs on the watching thread and must not panic. For [`LockReason::Standby`] and
    /// [`LockReason::Ending`] it does everything before it returns, within `handover_ms` for the
    /// views: Windows sleeps or ends the app afterwards. For every other reason it covers the views, starts locking and returns at
    /// once, or news of a standby would have to wait for it.
    pub fn start(on_event: impl Fn(Event) + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        platform::start(shared.clone(), Box::new(on_event));
        Self { shared }
    }

    /// Whether Windows reports a locked screen. Asked before every unlock; no means no unlocking.
    pub fn may_unlock(&self) -> bool {
        self.shared.registered.load(Ordering::SeqCst)
    }
}

impl Drop for SessionWatch {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        platform::stop(&self.shared);
    }
}

type OnEvent = Box<dyn Fn(Event) + Send>;

/// Not built for macOS and Linux yet: nothing registers, so nothing unlocks.
#[cfg(not(windows))]
mod platform {
    use super::*;

    pub fn start(_: Arc<Shared>, _: OnEvent) {}

    pub fn stop(_: &Shared) {}
}

#[cfg(windows)]
mod platform {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::rc::Rc;

    use windows::core::w;
    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Power::{
        RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification, HPOWERNOTIFY,
    };
    use windows::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer, PostMessageW,
        PostQuitMessage, SetTimer, DEVICE_NOTIFY_WINDOW_HANDLE, MSG, PBT_APMRESUMEAUTOMATIC,
        PBT_APMSUSPEND, WINDOW_EX_STYLE, WM_CLOSE, WM_ENDSESSION, WM_NCDESTROY, WM_POWERBROADCAST,
        WM_TIMER, WM_WTSSESSION_CHANGE, WS_POPUP, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT,
        WTS_SESSION_LOCK,
    };

    use super::*;

    const SUBCLASS_ID: usize = 0x484E_534C;
    const RETRY_TIMER: usize = 1;

    /// What a message to the watching window means.
    fn event_of(message: u32, wparam: usize) -> Option<Event> {
        let detail = u32::try_from(wparam).ok()?;
        match (message, detail) {
            (
                WM_WTSSESSION_CHANGE,
                WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT,
            ) => Some(Event::Lock(LockReason::Session)),
            (WM_POWERBROADCAST, PBT_APMSUSPEND) => Some(Event::Lock(LockReason::Standby)),
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC) => Some(Event::Woke),
            // Zero: somebody called it off.
            (WM_ENDSESSION, 1..) => Some(Event::Lock(LockReason::Ending)),
            _ => None,
        }
    }

    /// Registers the window for session changes; replaced in the tests.
    type Register = Box<dyn Fn(HWND) -> bool + Send>;

    struct Watching {
        shared: Arc<Shared>,
        on_event: OnEvent,
        register: Register,
        first_wait: Duration,
        refused: Cell<u32>,
    }

    thread_local! {
        /// This thread's one window and what it reports to.
        static WATCHING: RefCell<Option<Rc<Watching>>> = const { RefCell::new(None) };
    }

    pub fn start(shared: Arc<Shared>, on_event: OnEvent) {
        start_with(shared, on_event, Box::new(register), FIRST_WAIT);
    }

    fn register(window: HWND) -> bool {
        // SAFETY: the caller passes its own live window. This session only: another person's
        // screen lock is no reason to lock here.
        unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) }.is_ok()
    }

    fn start_with(
        shared: Arc<Shared>,
        on_event: OnEvent,
        register: Register,
        first_wait: Duration,
    ) {
        let watching = move || {
            run(Rc::new(Watching {
                shared,
                on_event,
                register,
                first_wait,
                refused: Cell::new(0),
            }));
        };
        let spawned = std::thread::Builder::new()
            .name("session-watch".into())
            .spawn(watching);
        if let Err(error) = spawned {
            eprintln!("hangar-note: session changes are not watched: {error}");
        }
    }

    pub fn stop(shared: &Shared) {
        let window = shared.window.load(Ordering::SeqCst);
        if window != 0 {
            // SAFETY: posting takes the handle by value; if the window is gone, it fails.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(window as *mut c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }

    fn run(watching: Rc<Watching>) {
        WATCHING.with(|slot| *slot.borrow_mut() = Some(watching.clone()));
        let stopping = || watching.shared.stopping.load(Ordering::SeqCst);
        let mut refused = 0;
        while !stopping() {
            let Some(window) = open_window() else {
                refused += 1;
                std::thread::sleep(wait_before_retry(watching.first_wait, refused));
                continue;
            };
            refused = 0;
            watching
                .shared
                .window
                .store(window.0 as isize, Ordering::SeqCst);
            // Standby reaches every top-level window; asked for by name it also comes where
            // Windows no longer broadcasts it. Twice does no harm.
            // SAFETY: this thread's own live window, passed by value.
            let power = unsafe {
                RegisterSuspendResumeNotification(HANDLE(window.0), DEVICE_NOTIFY_WINDOW_HANDLE)
            };
            try_to_register(&watching, window);
            // Dropped before the window was known: nobody sent the message that ends the loop.
            if !stopping() {
                listen();
            }
            watching.shared.registered.store(false, Ordering::SeqCst);
            watching.shared.window.store(0, Ordering::SeqCst);
            close_window(window, power.ok());
            if !stopping() {
                // Nobody would tell of a locked screen now.
                (watching.on_event)(Event::Lock(LockReason::Session));
            }
        }
        WATCHING.with(|slot| slot.borrow_mut().take());
    }

    /// A hidden pop-up, no message-only window: those get no broadcasts.
    fn open_window() -> Option<HWND> {
        // SAFETY: a window of the system's own class, never shown, used only on this thread.
        // `subclass` has the signature the system expects and lives for the whole program.
        unsafe {
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            if SetWindowSubclass(window, Some(subclass), SUBCLASS_ID, 0).as_bool() {
                Some(window)
            } else {
                let _ = DestroyWindow(window);
                None
            }
        }
    }

    fn close_window(window: HWND, power: Option<HPOWERNOTIFY>) {
        // SAFETY: this thread's own window and registration, each ended once. If the window is
        // gone already, the calls fail and change nothing.
        unsafe {
            if let Some(power) = power {
                let _ = UnregisterSuspendResumeNotification(power);
            }
            let _ = WTSUnRegisterSessionNotification(window);
            let _ = DestroyWindow(window);
        }
    }

    fn listen() {
        let mut message = MSG::default();
        // SAFETY: `message` lives through both calls, which fill it and read it. The loop ends
        // with `WM_QUIT` (0) and with an error (-1).
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    }

    fn try_to_register(watching: &Watching, window: HWND) {
        if (watching.register)(window) {
            watching.refused.set(0);
            watching.shared.registered.store(true, Ordering::SeqCst);
            return;
        }
        let refused = watching.refused.get().saturating_add(1);
        watching.refused.set(refused);
        if refused == 1 {
            eprintln!("hangar-note: Windows does not report session changes yet, trying again");
        }
        let wait = wait_before_retry(watching.first_wait, refused);
        // SAFETY: this thread's own live window; without a callback the timer sends `WM_TIMER`.
        // Should it fail, nothing registers and nothing unlocks.
        unsafe {
            SetTimer(
                Some(window),
                RETRY_TIMER,
                u32::try_from(wait.as_millis()).unwrap_or(u32::MAX),
                None,
            )
        };
    }

    unsafe extern "system" fn subclass(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        let watching = WATCHING.with(|slot| slot.borrow().clone());
        if let Some(watching) = watching {
            if let Some(event) = event_of(message, wparam.0) {
                (watching.on_event)(event);
                return LRESULT(isize::from(message != WM_ENDSESSION));
            }
            match message {
                WM_TIMER if wparam.0 == RETRY_TIMER => {
                    // SAFETY: this window's own timer.
                    let _ = unsafe { KillTimer(Some(window), RETRY_TIMER) };
                    try_to_register(&watching, window);
                    return LRESULT(0);
                }
                WM_CLOSE => {
                    // Only our own end closes it, not a program that closes all windows.
                    if watching.shared.stopping.load(Ordering::SeqCst) {
                        // SAFETY: a plain call; it ends this thread's message loop.
                        unsafe { PostQuitMessage(0) };
                    }
                    return LRESULT(0);
                }
                _ => {}
            }
        }
        if message == WM_NCDESTROY {
            // SAFETY: the subclass this procedure was installed as, removed once as the window
            // ends; the message is still handed on below.
            let _ = unsafe { RemoveWindowSubclass(window, Some(subclass), SUBCLASS_ID) };
        }
        // SAFETY: the same window and message, handed on down the chain.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    /// The messages go only to the tests' own hidden windows; nothing locks or sleeps.
    #[cfg(test)]
    mod tests {
        use std::sync::atomic::AtomicU32;
        use std::sync::mpsc::{channel, Receiver};

        use windows::Win32::UI::WindowsAndMessaging::{
            SendMessageW, PBT_APMRESUMESUSPEND, WM_QUERYENDSESSION, WM_QUIT, WTS_CONSOLE_CONNECT,
            WTS_REMOTE_CONNECT, WTS_SESSION_LOGON, WTS_SESSION_UNLOCK,
        };

        use super::*;

        const LONG: Duration = Duration::from_secs(20);
        const SESSION: Event = Event::Lock(LockReason::Session);
        const STANDBY: Event = Event::Lock(LockReason::Standby);

        #[test]
        fn what_leaves_the_session_locks() {
            for detail in [
                WTS_SESSION_LOCK,
                WTS_CONSOLE_DISCONNECT,
                WTS_REMOTE_DISCONNECT,
            ] {
                assert_eq!(
                    event_of(WM_WTSSESSION_CHANGE, detail as usize),
                    Some(SESSION)
                );
            }
            for detail in [
                WTS_SESSION_UNLOCK,
                WTS_CONSOLE_CONNECT,
                WTS_REMOTE_CONNECT,
                WTS_SESSION_LOGON,
            ] {
                assert_eq!(event_of(WM_WTSSESSION_CHANGE, detail as usize), None);
            }
        }

        #[test]
        fn standby_locks_and_waking_is_reported_once() {
            let power = |detail: u32| event_of(WM_POWERBROADCAST, detail as usize);
            assert_eq!(power(PBT_APMSUSPEND), Some(STANDBY));
            assert_eq!(power(PBT_APMRESUMEAUTOMATIC), Some(Event::Woke));
            assert_eq!(power(PBT_APMRESUMESUSPEND), None);
            // The same numbers mean nothing in another message.
            assert_eq!(event_of(WM_TIMER, WTS_SESSION_LOCK as usize), None);
            assert_eq!(event_of(WM_WTSSESSION_CHANGE, usize::MAX), None);
        }

        /// A watch whose registration is refused `refusals` times.
        fn watch(refusals: u32) -> (SessionWatch, Receiver<Event>, Arc<AtomicU32>) {
            let (tell, told) = channel();
            let asked = Arc::new(AtomicU32::new(0));
            let count = asked.clone();
            let shared = Arc::new(Shared::default());
            start_with(
                shared.clone(),
                Box::new(move |event| {
                    let _ = tell.send(event);
                }),
                Box::new(move |_| count.fetch_add(1, Ordering::SeqCst) >= refusals),
                Duration::from_millis(15),
            );
            (SessionWatch { shared }, told, asked)
        }

        fn until(what: impl Fn() -> bool) -> bool {
            for _ in 0..4_000 {
                if what() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        }

        fn window_of(watch: &SessionWatch) -> HWND {
            assert!(until(|| watch.shared.window.load(Ordering::SeqCst) != 0));
            HWND(watch.shared.window.load(Ordering::SeqCst) as *mut c_void)
        }

        fn send(window: HWND, message: u32, detail: u32) -> isize {
            // SAFETY: a synchronous message without pointers to a window of this process.
            unsafe { SendMessageW(window, message, Some(WPARAM(detail as usize)), None) }.0
        }

        #[test]
        fn nothing_unlocks_until_windows_reports_session_changes() {
            let (watch, _told, asked) = watch(u32::MAX);
            assert!(until(|| asked.load(Ordering::SeqCst) >= 3));
            assert!(!watch.may_unlock());
        }

        #[test]
        fn a_refused_registration_is_tried_again() {
            let (watch, told, asked) = watch(2);
            assert!(until(|| watch.may_unlock()));
            assert_eq!(asked.load(Ordering::SeqCst), 3);
            assert!(told.try_recv().is_err());
        }

        #[test]
        fn the_window_reports_and_answers() {
            let (watch, told, _) = watch(0);
            let window = window_of(&watch);
            assert_eq!(send(window, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK), 1);
            assert_eq!(told.try_recv(), Ok(SESSION));
            // Already told when Windows gets its answer: that is what standby waits for.
            assert_eq!(send(window, WM_POWERBROADCAST, PBT_APMSUSPEND), 1);
            assert_eq!(told.try_recv(), Ok(STANDBY));
            send(window, WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK);
            assert!(told.try_recv().is_err());
        }

        /// Asked whether Windows may end, nothing locks: another program may still refuse.
        #[test]
        fn the_certain_end_of_windows_locks() {
            let (watch, told, _) = watch(0);
            let window = window_of(&watch);
            assert_eq!(send(window, WM_QUERYENDSESSION, 0), 1);
            assert_eq!(send(window, WM_ENDSESSION, 0), 0);
            assert!(told.try_recv().is_err());
            assert_eq!(send(window, WM_ENDSESSION, 1), 0);
            assert_eq!(told.try_recv(), Ok(Event::Lock(LockReason::Ending)));
        }

        #[test]
        fn closing_the_window_from_outside_changes_nothing() {
            let (watch, told, _) = watch(0);
            let window = window_of(&watch);
            assert!(until(|| watch.may_unlock()));
            send(window, WM_CLOSE, 0);
            assert_eq!(send(window, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK), 1);
            assert_eq!(told.try_recv(), Ok(SESSION));
            assert!(watch.may_unlock());
        }

        #[test]
        fn a_watch_that_breaks_off_locks_and_starts_again() {
            let (watch, told, _) = watch(0);
            let window = window_of(&watch);
            // SAFETY: a message without pointers to a window of this process.
            unsafe { PostMessageW(Some(window), WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
            assert_eq!(told.recv_timeout(LONG), Ok(SESSION));
            assert!(until(|| watch.may_unlock()));
            assert_eq!(
                send(window_of(&watch), WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK),
                1
            );
            assert_eq!(told.recv_timeout(LONG), Ok(SESSION));
        }

        #[test]
        fn dropping_it_ends_the_thread_without_a_lock() {
            for wait_for_window in [true, false] {
                let (watch, told, _) = watch(0);
                if wait_for_window {
                    window_of(&watch);
                }
                let shared = watch.shared.clone();
                drop(watch);
                // The thread's end drops the sender; no event came before.
                assert_eq!(
                    told.recv_timeout(LONG),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                );
                assert!(!shared.registered.load(Ordering::SeqCst));
            }
        }

        /// Registers a hidden window with Windows and ends it again. By hand, since the services
        /// behind it may be missing where the tests run.
        #[test]
        #[ignore = "needs Windows' session services"]
        fn windows_accepts_the_registration() {
            let watch = SessionWatch::start(|_| {});
            assert!(until(|| watch.may_unlock()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_doubles_up_to_its_limit() {
        let waits: Vec<u64> = (1..=7)
            .map(|refused| wait_before_retry(FIRST_WAIT, refused).as_secs())
            .collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
        assert_eq!(wait_before_retry(FIRST_WAIT, u32::MAX), LONGEST_WAIT);
    }
}
