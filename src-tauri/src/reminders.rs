//! Reminders for tasks with a due date (ADR 0046): a thread that looks, sleeps until the next one
//! is due and shows it as a Windows notification with "Done" and "Later". What is due and what it
//! says lives in the core (`hangar_note_core::reminders`).
//!
//! It wakes at least every [`reminders::MAX_WAIT`], so changed notes, a wake from sleep and a
//! changed clock or time zone are noticed without system hooks; only changed note files are read.
//! Reminders come only while the app runs, in the notification area too. Windows only so far.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use hangar_note_core::access::AccessGate;
use hangar_note_core::capture;
use hangar_note_core::fsio::now_ms;
use hangar_note_core::i18n::{Key, Language, Translator};
use hangar_note_core::notes::NotesError;
use hangar_note_core::reminders::{
    self, Clock, Reminder, Scanner, Show, StateStore, Watch, MAX_WAIT,
};
use hangar_note_core::replies::Replies;
use hangar_note_core::requests::{HubRequest, Requests};
use hangar_note_core::service::{Editor, NotesService, ServiceError};
use hangar_note_core::settings::SettingsStore;
use tauri::{AppHandle, Manager as _, Runtime};

use crate::{tray, windows};

/// Whether this system can show reminders.
pub const SUPPORTED: bool = cfg!(windows);
/// After the system refused a notification.
const RETRY_AFTER: Duration = Duration::from_secs(300);

const SUMMARY_TAG: &str = "summary";
/// The inbox note's notification (ADR 0068); it names that note.
pub(crate) const INBOX_TAG: &str = "inbox";

/// What a click on a notification asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Click {
    /// The notification itself.
    Open,
    Done,
    Later,
}

impl Click {
    fn of(argument: &str) -> Click {
        match argument {
            "done" => Click::Done,
            "later" => Click::Later,
            _ => Click::Open,
        }
    }
}

/// Wakes the thread, after a setting or a reminder's state changed.
pub struct Waker(Sender<()>);

pub fn wake(app: &AppHandle) {
    if let Some(waker) = app.try_state::<Waker>() {
        // The thread ends only with the process.
        let _ = waker.0.send(());
    }
}

struct Runner {
    app: AppHandle,
    service: Arc<NotesService>,
    state: Arc<StateStore>,
    scanner: Scanner,
    watch: Watch,
    toasts: toast::Toasts,
}

/// Takes down every notification that may name a note just locked (ADR 0053): those of its tasks
/// `terms` (`Reminder::term`), the one for several at once and the inbox's. Also those an earlier
/// run left in the notification center.
pub fn forget_shown(app: &AppHandle, terms: &[String]) -> std::io::Result<()> {
    take_down(app, |tag| is_about(tag, terms))
}

/// The inbox note is deleted or no longer the inbox: its notification goes (ADR 0068).
pub(crate) fn forget_inbox<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = take_down(app, |tag| tag == INBOX_TAG) {
        eprintln!("hangar-note: the inbox's notification stays: {error}");
    }
}

fn take_down<R: Runtime>(
    app: &AppHandle<R>,
    about: impl Fn(&str) -> bool + Copy,
) -> std::io::Result<()> {
    if let Some(toasts) = app.try_state::<toast::Toasts>() {
        toasts.drop_kept(about);
    }
    toast::remove_shown(about).map_err(std::io::Error::other)
}

fn is_about(tag: &str, terms: &[String]) -> bool {
    let term = tag.split(':').next().unwrap_or(tag);
    tag == SUMMARY_TAG || tag == INBOX_TAG || terms.iter().any(|gone| gone == term)
}

/// Starts the thread; `state` holds what was shown. Does nothing where unsupported.
pub fn start(app: &AppHandle, service: Arc<NotesService>, state: Arc<StateStore>) {
    if !SUPPORTED {
        return;
    }
    let toasts = toast::Toasts::default();
    app.manage(toasts.clone());
    let (sender, receiver) = mpsc::channel();
    app.manage(Waker(sender));
    let mut runner = Runner {
        app: app.clone(),
        service,
        state,
        scanner: Scanner::default(),
        watch: Watch::default(),
        toasts,
    };
    let started = std::thread::Builder::new()
        .name("reminders".into())
        .spawn(move || loop {
            let wait = runner.look();
            match receiver.recv_timeout(wait) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        });
    if let Err(error) = started {
        eprintln!("hangar-note: no reminders in this run: {error}");
    }
}

fn clock() -> Option<Clock> {
    let now = capture::local_now();
    Clock::new(&now.date(), now.hour, now.minute, now.second, now_ms())
}

fn translator(app: &AppHandle) -> Translator {
    Translator::new(tray::settings_language(app).unwrap_or(Language::En))
}

impl Runner {
    /// Shows what is due and answers how long to sleep.
    fn look(&mut self) -> Duration {
        let settings = self.app.state::<SettingsStore>().get();
        if !settings.reminders {
            // Switched on again, it starts over, as after a start.
            self.watch = Watch::default();
            return MAX_WAIT;
        }
        let scan = match self.scanner.scan(&self.service) {
            Ok(scanned) => scanned,
            Err(error) => {
                eprintln!("hangar-note: reminders not read: {}", error.code());
                return MAX_WAIT;
            }
        };
        let Some(now) = clock() else {
            return MAX_WAIT;
        };
        if scan.complete && scan.listed.is_some() {
            if let Err(error) = reminders::sweep(&self.state, &scan.found, now.ms) {
                eprintln!("hangar-note: reminders not tidied: {error}");
            }
        }
        let plan = match self
            .watch
            .look(&self.state, &scan, now, &settings.reminder_time)
        {
            Ok(plan) => plan,
            Err(error) => {
                eprintln!("hangar-note: reminders not recorded, so not shown: {error}");
                return RETRY_AFTER;
            }
        };
        let (list, summary) = match plan.show {
            Show::Nothing => return plan.wait,
            Show::Each(list) => (list, false),
            Show::Summary(list) => (list, true),
        };
        // Claimed before it is shown, so none comes twice; taken back should the system refuse.
        let list = match reminders::claim(&self.state, list, now.ms) {
            Ok(list) => list,
            Err(error) => {
                eprintln!("hangar-note: reminders not recorded, so not shown: {error}");
                return RETRY_AFTER;
            }
        };
        let shown = if summary && list.len() > 1 {
            self.show_summary(&list).map_err(|error| (error, list))
        } else {
            let mut result = Ok(());
            for (index, reminder) in list.iter().enumerate() {
                if let Err(error) = self.show_one(reminder) {
                    result = Err((error, list[index..].to_vec()));
                    break;
                }
            }
            result
        };
        match shown {
            Ok(()) => plan.wait,
            Err((error, unshown)) => {
                eprintln!("hangar-note: reminder not shown: {error}");
                if let Err(error) = reminders::release(&self.state, &unshown) {
                    eprintln!("hangar-note: reminder stays recorded: {error}");
                }
                RETRY_AFTER
            }
        }
    }

    fn show_one(&self, reminder: &Reminder) -> Result<(), String> {
        let words = translator(&self.app);
        let text = if reminder.text.is_empty() {
            words.t(Key::TasksNoText).to_owned()
        } else {
            reminder.text.clone()
        };
        let xml = reminders::toast_xml(
            &text,
            std::slice::from_ref(&reminder.title),
            "open",
            &[
                (words.t(Key::ReminderDone), "done"),
                (words.t(Key::ReminderLater), "later"),
            ],
        );
        let (app, state, reminder) = (self.app.clone(), Arc::clone(&self.state), reminder.clone());
        let toasts = self.toasts.clone();
        let tag = reminder.key.clone();
        self.toasts.show(&tag, &xml, move |argument| {
            act(&app, &state, &toasts, &reminder, Click::of(argument));
        })
    }

    fn show_summary(&self, list: &[Reminder]) -> Result<(), String> {
        let words = translator(&self.app);
        let title = words.t_with(Key::ReminderSummaryTitle, &[("count", &list.len())]);
        let names: Vec<&str> = list
            .iter()
            .map(|r| r.text.as_str())
            .filter(|text| !text.is_empty())
            .take(3)
            .collect();
        let xml = reminders::toast_xml(&title, &[names.join(" · ")], "open", &[]);
        let app = self.app.clone();
        self.toasts.show(SUMMARY_TAG, &xml, move |_| {
            windows::deliver(
                &app,
                &app.state::<Requests>(),
                None,
                vec![HubRequest::Tasks],
            );
        })
    }
}

/// Opens the note of a reminder, or brings its sticky note to the front.
fn open(app: &AppHandle, reminder: &Reminder) {
    let folder = hangar_note_core::notes::NoteFolder {
        path: reminder.path.clone(),
    };
    open_note(app, folder, &reminder.id);
}

/// What a click on a notification that names a note does.
pub(crate) fn open_note<R: Runtime>(
    app: &AppHandle<R>,
    folder: hangar_note_core::notes::NoteFolder,
    id: &str,
) {
    let service = app.state::<Arc<NotesService>>().inner().clone();
    if service.is_on_desktop(&folder, id) {
        if let Err(error) = windows::open_sticky(app, &service, &folder, id) {
            eprintln!("hangar-note: note not opened: {error}");
        }
        return;
    }
    windows::deliver(
        app,
        &app.state::<Requests>(),
        None,
        vec![HubRequest::OpenNote {
            folder: folder.path,
            id: id.to_owned(),
        }],
    );
}

fn act(
    app: &AppHandle,
    state: &StateStore,
    toasts: &toast::Toasts,
    reminder: &Reminder,
    click: Click,
) {
    match click {
        Click::Open => open(app, reminder),
        Click::Later => {
            if let Err(error) = reminders::snooze(state, &reminder.key, now_ms()) {
                eprintln!("hangar-note: reminder not put off: {error}");
            }
            wake(app);
        }
        Click::Done => {
            let message = match complete(app, reminder) {
                Ok(true) => return wake(app),
                Ok(false) => Key::ReminderChanged,
                Err(ServiceError::Notes(NotesError::Changed)) => Key::ReminderChanged,
                Err(error) => {
                    eprintln!("hangar-note: task not ticked: {}", error.code());
                    Key::ReminderFailed
                }
            };
            let words = translator(app);
            let xml = reminders::toast_xml(
                words.t(Key::ReminderChangedTitle),
                &[words.t(message).to_owned()],
                "open",
                &[],
            );
            let (app, reminder) = (app.clone(), reminder.clone());
            let tag = reminder.key.clone();
            if let Err(error) = toasts.show(&tag, &xml, move |_| open(&app, &reminder)) {
                eprintln!("hangar-note: notification not shown: {error}");
            }
        }
    }
}

/// "Done": the task is ticked the safe way. The note's editor saves first, then the text on disk
/// is ticked against its version. `false` when the note no longer holds the task.
fn complete(app: &AppHandle, reminder: &Reminder) -> Result<bool, ServiceError> {
    let service = app.state::<Arc<NotesService>>().inner().clone();
    app.state::<AccessGate>().refresh();
    let folder = hangar_note_core::notes::NoteFolder {
        path: reminder.path.clone(),
    };
    let key = NotesService::key(&folder, &reminder.id)?;
    let editor = if service.is_on_desktop(&folder, &key.id) {
        Editor::Sticky
    } else {
        Editor::Hub
    };
    let window = match editor {
        Editor::Sticky => windows::sticky_label(&key),
        Editor::Hub | Editor::Backend => windows::HUB_LABEL.to_owned(),
    };
    // An editor that cannot save keeps its text; nothing is written over it.
    if windows::flush_window(app, &app.state::<Replies>(), &window).is_err() {
        return Ok(false);
    }
    let Some((folder, line, version)) = reminders::find_now(&service, reminder)? else {
        return Ok(false);
    };
    service.tick_task(
        editor,
        &folder,
        &key.id,
        line,
        true,
        &version,
        &capture::local_today(),
    )?;
    windows::notify_outside(app, &service, &std::iter::once(key.scope).collect());
    Ok(true)
}

/// A notification of the app that is no reminder (the inbox, ADR 0068).
pub(crate) fn show_toast<R: Runtime>(
    app: &AppHandle<R>,
    tag: &str,
    xml: &str,
    on_click: impl Fn() + Send + Sync + 'static,
) -> Result<(), String> {
    app.try_state::<toast::Toasts>()
        .ok_or("no notifications")?
        .show(tag, xml, move |_| on_click())
}

/// The Windows notification (WinRT toast), as Hangar shows its own.
#[cfg(windows)]
mod toast {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use hangar_note_core::fsio::lock;
    use windows::core::{Interface as _, HSTRING};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        ToastActivatedEventArgs, ToastNotification, ToastNotificationManager,
    };

    const GROUP: &str = "reminders";
    /// Toasts kept, so their buttons still work from the notification center.
    const KEPT: usize = 64;
    /// The id of Windows PowerShell, which toasts of a program without a registered one carry.
    const POWERSHELL_APP_ID: &str =
        "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";

    /// Only the installer registers the app's id with a Start menu shortcut, and Windows drops
    /// toasts of an unknown one, so a build run from `target` borrows PowerShell's (as Hangar).
    fn app_id() -> &'static str {
        let from_target = std::env::current_exe().is_ok_and(|exe| {
            exe.parent().is_some_and(|dir| {
                (dir.ends_with("debug") || dir.ends_with("release"))
                    && dir.ancestors().any(|up| up.ends_with("target"))
            })
        });
        if from_target {
            POWERSHELL_APP_ID
        } else {
            crate::jumplist::APP_ID
        }
    }

    /// What the notification center says when it knows no notification of the app.
    const NOT_FOUND: windows::core::HRESULT = windows::core::HRESULT(0x8007_0490_u32 as i32);

    /// Removes what the notification center holds of ours.
    pub fn remove_shown(gone: impl Fn(&str) -> bool) -> windows::core::Result<()> {
        let app = HSTRING::from(app_id());
        let group = HSTRING::from(GROUP);
        let history = ToastNotificationManager::History()?;
        let unless_missing = |error: windows::core::Error| {
            if error.code() == NOT_FOUND {
                Ok(())
            } else {
                Err(error)
            }
        };
        let shown = match history.GetHistoryWithId(&app) {
            Ok(shown) => shown,
            Err(error) => return unless_missing(error),
        };
        for index in 0..shown.Size()? {
            let toast = shown.GetAt(index)?;
            let tag = toast.Tag()?;
            if toast.Group()? == group && gone(&tag.to_string()) {
                history
                    .RemoveGroupedTagWithId(&tag, &group, &app)
                    .or_else(unless_missing)?;
            }
        }
        Ok(())
    }

    #[derive(Clone, Default)]
    pub struct Toasts(Arc<Mutex<VecDeque<ToastNotification>>>);

    impl Toasts {
        /// Lets go of those whose buttons nobody presses any more.
        pub fn drop_kept(&self, gone: impl Fn(&str) -> bool) {
            lock(&self.0).retain(|toast| toast.Tag().is_ok_and(|tag| !gone(&tag.to_string())));
        }

        /// Shows `xml`; a toast with the same `tag` is replaced. `on_click` gets the argument of
        /// the button, or of the toast itself, on a thread of the system.
        pub fn show(
            &self,
            tag: &str,
            xml: &str,
            on_click: impl Fn(&str) + Send + Sync + 'static,
        ) -> Result<(), String> {
            self.try_show(tag, xml, on_click)
                .map_err(|error| error.to_string())
        }

        fn try_show(
            &self,
            tag: &str,
            xml: &str,
            on_click: impl Fn(&str) + Send + Sync + 'static,
        ) -> windows::core::Result<()> {
            let document = XmlDocument::new()?;
            document.LoadXml(&HSTRING::from(xml))?;
            let toast = ToastNotification::CreateToastNotification(&document)?;
            toast.SetTag(&HSTRING::from(tag))?;
            toast.SetGroup(&HSTRING::from(GROUP))?;
            toast.Activated(&TypedEventHandler::new(
                move |_, args: windows::core::Ref<windows::core::IInspectable>| {
                    let argument = args
                        .ok()?
                        .cast::<ToastActivatedEventArgs>()?
                        .Arguments()?
                        .to_string();
                    on_click(&argument);
                    Ok(())
                },
            ))?;
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id()))?
                .Show(&toast)?;
            let mut kept = lock(&self.0);
            kept.push_back(toast);
            while kept.len() > KEPT {
                kept.pop_front();
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod toast {
    /// None is ever shown.
    pub fn remove_shown(_gone: impl Fn(&str) -> bool) -> Result<(), std::io::Error> {
        Ok(())
    }

    #[derive(Clone, Default)]
    pub struct Toasts {}

    impl Toasts {
        pub fn drop_kept(&self, _gone: impl Fn(&str) -> bool) {}

        pub fn show(
            &self,
            _tag: &str,
            _xml: &str,
            _on_click: impl Fn(&str) + Send + Sync + 'static,
        ) -> Result<(), String> {
            Err("not supported".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_notes_notifications_are_told_apart() {
        let terms = ["00ff".to_owned()];
        for tag in ["00ff:1", "00ff:1:2", "summary", "inbox"] {
            assert!(is_about(tag, &terms), "{tag}");
        }
        // Without a reminder of its own, a note's title may still stand in one of these.
        for tag in ["summary", "inbox"] {
            assert!(is_about(tag, &[]), "{tag}");
        }
        for tag in ["00fe:00ff", "00ffa:1", ""] {
            assert!(!is_about(tag, &terms), "{tag}");
        }
    }

    #[test]
    fn only_the_two_buttons_do_more_than_open() {
        assert_eq!(Click::of("done"), Click::Done);
        assert_eq!(Click::of("later"), Click::Later);
        assert_eq!(Click::of("open"), Click::Open);
        assert_eq!(Click::of(""), Click::Open);
    }
}
