//! The taskbar button's jump list (ADR 0012): a right click on the pinned Hangar Note shows "New
//! note", "Note for today" (ADR 0015) and "All notes", in the language of the tray menu
//! (`tray::set_labels` hands its texts here). Each task starts this program again,
//! `hangar-note new`, `hangar-note today` or a plain `hangar-note`, and the single-instance plugin
//! hands that to the running app.
//!
//! The taskbar finds the list by the AppUserModelID. The installer gives the Start menu shortcut
//! the bundle identifier (Tauri's NSIS template, `SetLnkAppUserModelId`), and [`set_process_app_id`]
//! gives the process the same one, so its windows, the pinned button and the list belong together
//! however the app was started (shortcut, autostart, Hangar). A debug build has an ID of its own, so
//! it never mixes with an installed Hangar Note.
//!
//! Windows only; elsewhere both functions do nothing.

use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;

use hangar_note_core::fsio::lock;

use crate::tray::TrayLabels;

/// The AppUserModelID of the process and of its jump list.
pub const APP_ID: &str = if cfg!(debug_assertions) {
    "com.feoren.hangar-note.dev"
} else {
    hangar_note_core::IDENTIFIER
};

/// One task of the list: the arguments it starts this program with, and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub arguments: &'static str,
    pub title: String,
}

/// The tasks, "New note" first: it is what the list is for.
pub fn tasks(labels: &TrayLabels) -> Vec<Task> {
    vec![
        Task {
            arguments: "new",
            title: labels.new_note.clone(),
        },
        Task {
            arguments: "today",
            title: labels.today.clone(),
        },
        Task {
            arguments: "",
            title: labels.all_notes.clone(),
        },
    ]
}

/// Gives the process [`APP_ID`]. Called first thing in `main`, before any window exists, as the
/// shell requires.
pub fn set_process_app_id() {
    #[cfg(windows)]
    if let Err(error) = imp::set_process_app_id() {
        eprintln!("hangar-note: no AppUserModelID for the taskbar: {error}");
    }
}

/// The worker that writes the list. One thread for every change, so a later language never loses
/// to an earlier one that took longer; it writes only what differs from its last list.
#[derive(Debug, Default)]
pub struct JumpList(Mutex<Option<Sender<Vec<Task>>>>);

impl JumpList {
    /// Writes the tasks for `labels`, off the calling thread. Without a worker (its thread did not
    /// start) the list stays as the last run left it.
    pub fn update(&self, labels: &TrayLabels) {
        let mut worker = lock(&self.0);
        if worker.is_none() {
            *worker = start_worker();
        }
        if let Some(sender) = worker.as_ref() {
            if sender.send(tasks(labels)).is_err() {
                *worker = None;
            }
        }
    }
}

fn start_worker() -> Option<Sender<Vec<Task>>> {
    let (sender, receiver) = mpsc::channel::<Vec<Task>>();
    let started = std::thread::Builder::new()
        .name("jump-list".into())
        .spawn(move || {
            let mut written: Option<Vec<Task>> = None;
            while let Ok(mut next) = receiver.recv() {
                // Only the newest of what waits.
                while let Ok(newer) = receiver.try_recv() {
                    next = newer;
                }
                if written.as_ref() == Some(&next) {
                    continue;
                }
                #[cfg(windows)]
                match imp::write(&next) {
                    Ok(()) => written = Some(next),
                    Err(error) => eprintln!("hangar-note: jump list not written: {error}"),
                }
                #[cfg(not(windows))]
                {
                    written = Some(next);
                }
            }
        });
    match started {
        Ok(_) => Some(sender),
        Err(error) => {
            eprintln!("hangar-note: jump list not written: {error}");
            None
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows::core::{Interface, Result, HSTRING};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
        SHStrDupW, SetCurrentProcessExplicitAppUserModelID, ShellLink,
    };

    use super::{Task, APP_ID};

    /// `PKEY_Title` (propkey.h): the text the jump list shows for a task.
    const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
        pid: 2,
    };

    pub fn set_process_app_id() -> Result<()> {
        // SAFETY: a plain call with a valid, NUL-terminated wide string that lives across it.
        unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) }
    }

    /// COM for this thread, undone when dropped.
    struct Apartment;

    impl Apartment {
        fn enter() -> Result<Self> {
            // SAFETY: initializes COM for the calling thread only; `Drop` undoes it on the same
            // thread, since the value never leaves the worker.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
            Ok(Self)
        }
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: pairs the successful `CoInitializeEx` of `enter` on this thread.
            unsafe { CoUninitialize() };
        }
    }

    /// A shell link to this program with `arguments` and `title`, as one task.
    fn task_link(exe: &HSTRING, task: &Task) -> Result<IShellLinkW> {
        // SAFETY: COM calls on interfaces this function created on the worker's apartment; every
        // string passed lives across its call. The PROPVARIANT owns the copy `SHStrDupW` made and
        // `PropVariantClear` frees it after `SetValue` copied it.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(exe)?;
            link.SetArguments(&HSTRING::from(task.arguments))?;
            link.SetIconLocation(exe, 0)?;
            let store: IPropertyStore = link.cast()?;
            let mut title = PROPVARIANT::default();
            let inner = &mut *title.Anonymous.Anonymous;
            inner.vt = VT_LPWSTR;
            inner.Anonymous.pwszVal = SHStrDupW(&HSTRING::from(task.title.as_str()))?;
            let set = store.SetValue(&PKEY_TITLE, &title);
            PropVariantClear(&mut title)?;
            set?;
            store.Commit()?;
            Ok(link)
        }
    }

    pub fn write(tasks: &[Task]) -> Result<()> {
        let _apartment = Apartment::enter()?;
        let exe = std::env::current_exe().map_err(|error| {
            windows::core::Error::new(windows::core::HRESULT(-1), error.to_string())
        })?;
        let exe = HSTRING::from(exe.as_os_str());
        // SAFETY: COM calls on interfaces created here, on this thread's apartment, in the order
        // the shell documents for a custom destination list (BeginList, AddUserTasks,
        // CommitList, or AbortList once BeginList succeeded and a later step failed); the out
        // parameter of BeginList is a valid local.
        unsafe {
            let list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            list.SetAppID(&HSTRING::from(APP_ID))?;
            let mut slots = 0u32;
            let _removed: IObjectArray = list.BeginList(&mut slots)?;
            let filled = fill(&list, &exe, tasks);
            if filled.is_err() {
                // The list being built is dropped; the last committed one stays.
                let _ = list.AbortList();
            }
            filled
        }
    }

    /// The tasks into the list that `BeginList` opened, then committed.
    fn fill(list: &ICustomDestinationList, exe: &HSTRING, tasks: &[Task]) -> Result<()> {
        // SAFETY: as in `write`, on the same thread and list.
        unsafe {
            let collection: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            for task in tasks {
                collection.AddObject(&task_link(exe, task)?)?;
            }
            list.AddUserTasks(&collection.cast::<IObjectArray>()?)?;
            list.CommitList()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_note_comes_first_and_all_notes_is_a_plain_start() {
        let labels = TrayLabels {
            all_notes: "Alle Notizen".into(),
            new_note: "Neue Notiz".into(),
            today: "Notiz für heute".into(),
            ..TrayLabels::default()
        };
        assert_eq!(
            tasks(&labels),
            vec![
                Task {
                    arguments: "new",
                    title: "Neue Notiz".into()
                },
                Task {
                    arguments: "today",
                    title: "Notiz für heute".into()
                },
                Task {
                    arguments: "",
                    title: "Alle Notizen".into()
                },
            ]
        );
        // The arguments are the command line `cli::parse` takes.
        use hangar_note_core::cli::{parse, CliCommand};
        let parsed = |arguments: &str| {
            let args: Vec<std::ffi::OsString> =
                arguments.split_whitespace().map(Into::into).collect();
            parse(&args)
        };
        assert_eq!(
            parsed(tasks(&labels)[0].arguments),
            Ok(CliCommand::New { folder: None })
        );
        assert_eq!(parsed(tasks(&labels)[1].arguments), Ok(CliCommand::Today));
        assert_eq!(parsed(tasks(&labels)[2].arguments), Ok(CliCommand::Start));
    }

    /// The release ID is the bundle identifier the installer gives the Start menu shortcut; a
    /// debug build's is its own.
    #[test]
    fn the_app_id_is_the_bundle_identifier() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], hangar_note_core::IDENTIFIER);
        if cfg!(debug_assertions) {
            assert_ne!(APP_ID, hangar_note_core::IDENTIFIER);
            assert!(APP_ID.starts_with(hangar_note_core::IDENTIFIER));
        } else {
            assert_eq!(APP_ID, hangar_note_core::IDENTIFIER);
        }
    }
}
