//! Hangar Note: Hangar's notes area as an app of its own, with sticky notes on the desktop
//! (ADR 0001, ADR 0002 in `docs/wiki/pages/decisions/`).

pub mod ask;
pub mod attachments;
pub mod autostart;
pub mod chat;
pub mod clip_note;
pub mod commands;
pub mod desk_sets;
pub mod dictation;
pub mod hangar;
pub mod hello;
pub mod image_gate;
pub mod image_text;
pub mod import;
mod inbox;
pub mod jumplist;
pub mod locked;
pub mod locked_windows;
pub mod ocr;
pub mod project_sticky;
pub mod reminders;
mod restructure;
pub mod screen_clip;
pub mod secret_clipboard;
pub mod session_lock;
pub mod settings_view;
pub mod shared;
pub mod shared_desk;
pub mod shortcut;
pub mod snap;
mod snippets;
pub mod sticky_tabs;
mod tidy;
pub mod tray;
pub mod updates;
pub mod windows;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use hangar_note_core::access::{self, Access, AccessGate, RootKind};
use hangar_note_core::after_start::AfterStart;
use hangar_note_core::channel::{self, Actions, Channel};
use hangar_note_core::cli::{self, CliCommand};
use hangar_note_core::hotkey::GlobalAction;
use hangar_note_core::locked::{LockedNotes, LockedStore, PlainSide};
use hangar_note_core::meta::MetaWrites;
use hangar_note_core::notes::{NoteFolder, NotesError, NotesStore};
use hangar_note_core::reminders::{StateStore, STATE_FILE};
use hangar_note_core::replies::{QuitMemory, Replies};
use hangar_note_core::requests::{self, HubAtStart, Requests};
use hangar_note_core::service::{Excerpt, HitRow, NotesService, ServiceError};
use hangar_note_core::sets::SetStore;
use hangar_note_core::settings::SettingsStore;
use hangar_note_core::{capture, capture_note, drive, fsio, install, watch};
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Emitter as _, Manager as _, RunEvent, Runtime};

use crate::windows::{BoundsSaver, TextSizeSaver, TEXT_SIZE_SAVE_AFTER};

/// Hangar writes the same notes folder (ADR 0005): a light poll tells the windows about its
/// changes within about [`watch::POLL_INTERVAL`], without anyone pressing a key. The first pass
/// only takes the starting point. The thread ends with the process.
fn watch_outside_changes(app: AppHandle, service: Arc<NotesService>, drive: Arc<drive::DriveSync>) {
    let started = std::thread::Builder::new()
        .name("notes-watch".into())
        .spawn(move || {
            service.outside_changes();
            loop {
                std::thread::sleep(watch::POLL_INTERVAL);
                let changed = service.outside_changes();
                if !changed.is_empty() {
                    image_text::images_changed(&app);
                }
                windows::notify_outside(&app, &service, &changed);
                drive.scopes_changed(&changed);
                // The shared notes of the projects the notes area showed (ADR 0021).
                shared::notify_outside(&app);
                if !changed.is_empty() {
                    // Hangar Drive may have brought a locked note's plaintext back.
                    app.state::<Arc<LockedNotes>>().changed_outside();
                }
            }
        });
    if let Err(error) = started {
        eprintln!("hangar-note: changes from Hangar show only on the next reload: {error}");
    }
}

/// The limits of the earlier versions and the versions of notes gone for good (ADR 0019), once at
/// the start. The thread ends when it is done; a failure is logged, the next start tries again.
fn clean_up_versions(service: Arc<NotesService>) {
    let started = std::thread::Builder::new()
        .name("versions-clean-up".into())
        .spawn(move || service.clean_up_versions());
    if let Err(error) = started {
        eprintln!("hangar-note: earlier versions are cleaned up on the next start: {error}");
    }
}

/// Every new Hangar Drive view is announced as [`windows::DRIVE_SYNC_CHANGED_EVENT`], without it:
/// a window hears the events of the others if it likes (`settings_view.rs`).
struct DriveEvents(AppHandle);

impl drive::ViewSink for DriveEvents {
    fn changed(&self, _view: &drive::DriveSyncView) {
        let _ = self.0.emit(windows::DRIVE_SYNC_CHANGED_EVENT, ());
    }
}

/// Hangar Drive's sync status (ADR 0006). Drive syncs only Hangar's own notes folder in place, so
/// with a development root the client never starts and the phase stays `absent`. Every file the
/// store writes is handed to the worker, which asks Drive about the affected notes again.
fn start_drive_sync(
    app: &AppHandle,
    root: &access::NotesRoot,
    store: &NotesStore,
) -> drive::DriveSync {
    if root.kind != RootKind::Hangar {
        return drive::DriveSync::disabled();
    }
    let Some(drive_dir) = drive::discovery::drive_dir(app.path().local_data_dir().ok()) else {
        return drive::DriveSync::disabled();
    };
    let sync = drive::DriveSync::start(
        drive::Config::new(drive_dir),
        Arc::new(store.clone()),
        Arc::new(DriveEvents(app.clone())),
    );
    if let Some(observer) = sync.own_writes_observer() {
        store.observe_own_writes(observer);
    }
    sync
}

/// What the local channel's routes do in the running app.
struct AppActions {
    app: AppHandle,
}

impl AppActions {
    fn deliver(&self, command: CliCommand, text: Option<String>) {
        let (project, list) = requests::plan(command, text);
        windows::deliver(&self.app, &self.app.state::<Requests>(), project, list);
    }

    fn service(&self) -> Arc<NotesService> {
        self.app.state::<Arc<NotesService>>().inner().clone()
    }
}

impl Actions for AppActions {
    fn open(
        &self,
        folder: Option<PathBuf>,
        shared: bool,
        note: Option<String>,
    ) -> Result<(), ServiceError> {
        let (project, list) = requests::plan_channel_open(folder, shared, note);
        windows::deliver(&self.app, &self.app.state::<Requests>(), project, list);
        Ok(())
    }

    fn quick(&self, folder: Option<PathBuf>) -> Result<(), ServiceError> {
        self.deliver(CliCommand::Quick { folder }, None);
        Ok(())
    }

    fn capture(
        &self,
        folder: Option<PathBuf>,
        source: Option<String>,
        text: String,
    ) -> Result<String, ServiceError> {
        // The other writer may have ended since the last look; still read only, the store
        // refuses and the caller knows the text was not taken.
        if self.app.state::<AccessGate>().refresh() != Access::Writable {
            return Err(NotesError::ReadOnly.into());
        }
        let settings = self.app.state::<SettingsStore>().get();
        let (id, request) = capture_note(
            &self.service(),
            folder.as_deref(),
            source.as_deref(),
            &text,
            settings.language.as_deref(),
            settings.new_note_color,
            capture::local_now(),
        )?;
        // Without a folder the note is in General, and "This project" stays as it was.
        windows::deliver(
            &self.app,
            &self.app.state::<Requests>(),
            folder,
            vec![request],
        );
        Ok(id)
    }

    fn create(
        &self,
        folder: Option<PathBuf>,
        title: String,
        text: String,
    ) -> Result<String, ServiceError> {
        let color = self.app.state::<SettingsStore>().get().new_note_color;
        let id =
            self.service()
                .create_with_text(&NoteFolder { path: folder }, &title, &text, color)?;
        windows::notify_hub(&self.app);
        Ok(id)
    }

    fn search(&self, query: &str) -> Result<Vec<HitRow>, ServiceError> {
        self.service().search(query)
    }

    fn excerpts(
        &self,
        folder: Option<PathBuf>,
        limit: usize,
    ) -> Result<Vec<Excerpt>, ServiceError> {
        self.service().excerpts(&NoteFolder { path: folder }, limit)
    }

    fn flush(&self) -> bool {
        windows::flush_all(&self.app)
    }
}

/// What arrives through a window procedure of the main thread and may open a window. Never done
/// right there, only through [`from_outside`].
#[derive(Debug)]
pub(crate) enum Outside {
    /// The command line of a second start; `None` when it could not be read.
    Forwarded(Option<CliCommand>),
    Key(GlobalAction),
}

/// Leaves `what` for the thread that acts once the app has started (`after_start`).
pub(crate) fn from_outside<R: Runtime>(app: &AppHandle<R>, what: Outside) {
    let taken = app
        .try_state::<AfterStart<Outside>>()
        .is_some_and(|queue| queue.push(what));
    if !taken {
        eprintln!("hangar-note: a call from outside was not taken");
    }
}

fn act_on_outside(app: &AppHandle, what: Outside) {
    match what {
        Outside::Forwarded(Some(command)) => act_on_forwarded(app, command),
        Outside::Forwarded(None) => {
            if let Err(error) = windows::open_hub(app) {
                eprintln!("hangar-note: notes area not opened: {error}");
            }
        }
        Outside::Key(action) => shortcut::run(app, action),
    }
}

/// What a command handed over by a second start does: `new` without a folder opens a sticky note
/// (ADR 0012), everything else goes to the notes area.
fn act_on_forwarded(app: &AppHandle, command: CliCommand) {
    if command == (CliCommand::New { folder: None }) {
        if let Err(error) = windows::new_sticky(app) {
            eprintln!("hangar-note: new note not opened: {error}");
        }
        return;
    }
    let (project, list) = requests::plan(command, None);
    windows::deliver(app, &app.state::<Requests>(), project, list);
}

/// The running channel and where its endpoint file lies, to remove it on quit.
struct ChannelState {
    channel: Channel,
    dir: PathBuf,
}

/// Removes `endpoint.json` if it is still this run's (a newer start may have replaced it).
fn remove_endpoint(state: &ChannelState) {
    if channel::read_endpoint(&state.dir).is_ok_and(|file| file == state.channel.endpoint()) {
        let _ = std::fs::remove_file(state.dir.join(channel::ENDPOINT_FILE));
    }
}

/// Armed while a `capture` that found no proven app starts the app with its text (security
/// review N4). Should another Hangar Note hold the single instance after all (its channel is
/// missing or broken), the single-instance plugin hands over the arguments only, without the
/// text, runs `cleanup_before_exit` and exits with 0. That cleanup clears the resource table and
/// so drops this guard, which ends the process with [`cli::EXIT_NOT_DELIVERED`] first. The app's
/// own setup disarms it: from there this process is the app and keeps the text.
///
/// Verified in the code of tauri 2.12.7 (`cleanup_before_exit` clears the resource table) and
/// tauri-plugin-single-instance 2.5.5 on Windows and Linux. On macOS the plugin exits without
/// that cleanup, so there a capture in this rare case still exits 0 [UNVERIFIED on macOS].
struct CaptureGuard(Arc<AtomicBool>);

impl tauri::Resource for CaptureGuard {}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        if self.0.load(Ordering::SeqCst) {
            eprintln!("hangar-note: {}", cli::NOT_DELIVERED_MESSAGE);
            std::process::exit(i32::from(cli::EXIT_NOT_DELIVERED));
        }
    }
}

/// The switch of the [`CaptureGuard`], for the app's setup.
struct CaptureArmed(Arc<AtomicBool>);

/// Registered before the single-instance plugin, so the guard is in place when it decides.
fn capture_guard<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("capture-guard")
        .setup(|app, _api| {
            let armed = Arc::new(AtomicBool::new(true));
            app.resources_table().add(CaptureGuard(armed.clone()));
            app.manage(CaptureArmed(armed));
            Ok(())
        })
        .build()
}

/// Starts the app with the command it was launched with; `capture_text` is the text of a
/// `capture` that found no running app.
pub fn run(command: CliCommand, capture_text: Option<String>) -> tauri::Result<()> {
    let mut builder = tauri::Builder::default();
    if capture_text.is_some() {
        builder = builder.plugin(capture_guard());
    }
    // Windows writes its `Run` entry itself (`autostart.rs`).
    #[cfg(not(windows))]
    {
        builder = builder.plugin(tauri_plugin_autostart::Builder::new().build());
    }
    let app = builder
        // Before the plugins, whose callbacks may come while the app still starts.
        .manage(AfterStart::<Outside>::default())
        // First of all plugins (after the capture guard), so a second start hands over and exits
        // before anything else runs. Unlike Hangar, debug builds are not exempt: a dev build and
        // an installed one share Hangar's notes folder, and two writers would lose changes (the
        // writer lock refuses the second one anyway).
        .plugin(tauri_plugin_single_instance::init(
            |app, args, _cwd| match cli::parse_forwarded(&args) {
                Ok(command) => from_outside(app, Outside::Forwarded(Some(command))),
                Err(error) => {
                    eprintln!(
                        "hangar-note: ignoring the forwarded command line: {}",
                        error.for_log()
                    );
                    from_outside(app, Outside::Forwarded(None));
                }
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(shortcut::plugin())
        .plugin(updates::plugin())
        .on_page_load(|webview, payload| {
            // A page loaded again asks anew; the run of the one before it has no reader.
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                chat::window_gone(webview.app_handle(), webview.label());
                locked::window_gone(webview.app_handle(), webview.label());
            }
        })
        .on_window_event(|window, event| {
            dictation::on_window_event(window, event);
            windows::on_window_event(window, event);
        })
        .setup(move |app| {
            // This process is the single instance: whatever comes, it keeps the captured text.
            if let Some(armed) = app.try_state::<CaptureArmed>() {
                armed.0.store(false, Ordering::SeqCst);
            }
            let root = access::resolve_root(
                std::env::var_os(access::ROOT_ENV),
                cfg!(debug_assertions),
                app.path().local_data_dir().ok(),
            )
            .map_err(|error| tauri::Error::Anyhow(error.into()))?;
            let data_dir = access::resolve_data_dir(
                std::env::var_os(access::DATA_ENV),
                cfg!(debug_assertions),
                app.path().local_data_dir().ok(),
                root.kind,
            )
            .map_err(|error| tauri::Error::Anyhow(error.into()))?;
            // Before the first window: on Linux, building it creates the data folder with the
            // umask's mode, which Hangar Drive refuses for the notes (ADR 0030).
            #[cfg(unix)]
            if let Ok(data_local) = app.path().local_data_dir() {
                hangar_note_core::private_dirs::secure_start_dirs(&data_local, &root, &data_dir);
            }
            fsio::create_private_dir(&data_dir)?;
            // An isolated debug start keeps its WebView2 profile in its own data folder too; the
            // real one is Tauri's default, the app's local data folder.
            let isolated = data_dir != app.path().app_local_data_dir()?;
            app.manage(windows::WebviewData(isolated.then(|| data_dir.clone())));
            // Places and desktop flags are this app's own data and stay kept while read only.
            // Copies of a Sticky Notes database that a crash left behind (ADR 0031): one folder
            // listing, done before any window exists so it never meets a new import's copy.
            hangar_note_core::import::sticky::remove_leftovers(
                &hangar_note_core::import::sticky::scratch_parent(&data_dir),
            );
            let (gate, service) = hangar_note_core::open_notes(&root, &data_dir);
            let writable = gate.current() == access::Access::Writable;
            app.manage(snippets::Snippets::open(
                &hangar_note_core::snippets_path(&root, &data_dir),
                MetaWrites::for_access(writable),
            ));
            let service = Arc::new(service);
            // What a delete cut off by a crash left in a trash goes, on a thread of its own so
            // that no window waits for it (ADR 0055).
            let store = service.store().clone();
            std::thread::spawn(move || store.drop_leftover_records());
            // Shared project notes (ADR 0021): a debug build never touches the keychain unless
            // asked to (`HANGAR_NOTE_REAL_KEYCHAIN=1`). Their earlier versions live in the private
            // notes' tree (ADR 0023).
            shared::manage(app, &data_dir, service.history_handle());

            if let Ok(exe) = std::env::current_exe() {
                match install::write(
                    &data_dir,
                    &install::Install::current(exe, env!("CARGO_PKG_VERSION"), root.kind),
                ) {
                    Ok(install::Written::Written) => {}
                    Ok(install::Written::InSyncRoot) => eprintln!(
                        "hangar-note: install.json not written: the program lies in a folder Hangar Drive syncs"
                    ),
                    Err(error) => eprintln!("hangar-note: install.json not written: {error}"),
                }
            }

            app.manage(gate);
            let settings = SettingsStore::open(&data_dir);
            let stored = settings.get();
            app.manage(settings);
            // Earlier versions (ADR 0019): the person's switch, then the start's clean up on a
            // thread of its own, so a large tree never holds up the first window.
            service.history().set_enabled(stored.keep_versions);
            service.keep_thumbnails(stored.list_pictures);
            let swept = Arc::clone(&service);
            std::thread::spawn(move || swept.sweep_thumbnails());
            // Locked notes (ADR 0053): moves under way go on before anything reads the notes, their
            // earlier versions or their windows.
            let sets = Arc::new(SetStore::open(
                &hangar_note_core::sets_path(&root, &data_dir),
                MetaWrites::for_access(writable),
            ));
            app.manage(sets.clone());
            let reminded = Arc::new(StateStore::open(
                &data_dir.join(STATE_FILE),
                MetaWrites::for_access(writable),
            ));
            service.follow_reminders(reminded.clone());
            app.manage(locked_windows::Covers::default());
            app.manage(secret_clipboard::SecretClipboard::default());
            let notes_root = service.store().root().to_path_buf();
            locked::manage(
                app,
                locked::Parts {
                    store: LockedStore::new(
                        &notes_root,
                        &data_dir,
                        app.state::<AccessGate>().writable_flag(),
                    )
                    .with_history(service.history_handle()),
                    plain: PlainSide {
                        service: service.clone(),
                        sets,
                        reminders: reminded.clone(),
                    },
                    notes_root: &notes_root,
                    data_dir: &data_dir,
                    minutes: stored.locked_minutes,
                },
            );
            clean_up_versions(service.clone());
            app.manage(shortcut::ShortcutStatus::default());
            // The quick search and the note from the clipboard (ADR 0017) before their keys can
            // fire.
            app.manage(windows::SearchLife::default());
            app.manage(windows::Peeks::default());
            app.manage(hangar_note_core::clip_note::ClipGate::default());
            app.manage(inbox::InboxGate::default());
            shortcut::apply(app.handle(), GlobalAction::NewNote, stored.new_note_shortcut);
            shortcut::apply(
                app.handle(),
                GlobalAction::QuickSearch,
                stored.quick_search_shortcut,
            );
            shortcut::apply(
                app.handle(),
                GlobalAction::ClipboardNote,
                stored.clipboard_note_shortcut,
            );
            app.manage(screen_clip::Busy::default());
            shortcut::apply(
                app.handle(),
                GlobalAction::ScreenClip,
                stored.screen_clip_shortcut,
            );
            shortcut::apply(app.handle(), GlobalAction::Inbox, stored.inbox_shortcut);
            app.manage(jumplist::JumpList::default());
            app.manage(BoundsSaver::start(service.clone()));
            app.manage(windows::RolledNotes::default());
            app.manage(sticky_tabs::TabState::default());
            let handle = app.handle().clone();
            app.manage(TextSizeSaver::start(TEXT_SIZE_SAVE_AFTER, move || {
                if let Err(error) = handle.state::<SettingsStore>().save_text_size() {
                    eprintln!("hangar-note: text size not saved: {error}");
                }
            })?);
            app.manage(service.clone());
            // The text in images (ADR 0051): searched once read, read in the background.
            image_text::start(app.handle(), &data_dir, service.clone());
            app.manage(Replies::default());
            dictation::manage(app, &data_dir, isolated);
            app.manage(hangar_note_core::family::FamilyGate::default());
            app.manage(hangar_note_core::requests::LinkGate::default());
            app.manage(QuitMemory::default());
            app.manage(Requests::default());
            app.manage(desk_sets::SwitchGate::default());
            app.manage(import::Imports::default());
            app.manage(image_gate::ImageGate::default());
            app.manage(image_gate::ThumbGate::default());
            app.manage(tray::CurrentLabels::default());
            app.manage(updates::Updates::new(updates::enabled(), updates::manual()));
            app.manage(windows::NewNoteGate::default());
            app.manage(windows::HubLife::default());
            app.manage(windows::HubBuild::default());
            match windows::start_hub_timer(app.handle()) {
                Ok(timer) => {
                    app.manage(timer);
                }
                Err(error) => {
                    eprintln!("hangar-note: a hidden notes area stays open: {error}");
                }
            }
            app.manage(windows::Presences::default());
            let drive = Arc::new(start_drive_sync(app.handle(), &root, service.store()));
            app.manage(drive.clone());
            watch_outside_changes(app.handle().clone(), service.clone(), drive);
            // Sticky notes shown only with their project (ADR 0028) follow the link's poll, so
            // before it starts.
            let stickies = Arc::new(project_sticky::ProjectStickies::default());
            stickies.keep_names(hangar_note_core::program::Names::open(&data_dir));
            // Notes deleted for good since the last run leave no program name behind.
            let (names, notes) = (Arc::clone(&stickies), service.clone());
            tauri::async_runtime::spawn_blocking(move || names.forget_unused_names(&notes));
            app.manage(stickies);
            // Sending a note to Hangar (ADR 0020): Hangar's events are read only while needed.
            app.manage(hangar::start(app.handle()));
            chat::manage(app, &data_dir);

            let actions = Arc::new(AppActions {
                app: app.handle().clone(),
            });
            // The hello names the root this run resolved, never what the environment asked for:
            // a development root that names Hangar's own folder is not one (`resolve_root`).
            match Channel::start(actions, root.kind) {
                Ok(channel) => {
                    if let Err(error) = channel::write_endpoint(&data_dir, &channel.endpoint()) {
                        eprintln!("hangar-note: endpoint.json not written: {error}");
                    }
                    app.manage(ChannelState {
                        channel,
                        dir: data_dir.clone(),
                    });
                }
                Err(error) => eprintln!("hangar-note: local channel not started: {error}"),
            }

            if let Err(error) = tray::create(app.handle()) {
                eprintln!("hangar-note: no notification area icon: {error}");
            }
            updates::start_background(app.handle());
            autostart::repair(app.handle());
            // Reminders for due tasks (ADR 0046), after the windows' state they act on.
            reminders::start(app.handle(), service.clone(), reminded);
            updates::remove_leftovers(app.handle());
            let mut hub = requests::hub_at_start(&command);
            if locked::restore(app.handle()) > 0 && hub == HubAtStart::WithoutStickies {
                hub = HubAtStart::Never;
            }
            windows::restore(app.handle(), &service, hub)?;
            if command == (CliCommand::New { folder: None }) {
                if let Err(error) = windows::new_sticky(app.handle()) {
                    eprintln!("hangar-note: new note not opened: {error}");
                }
            } else if command != CliCommand::Start {
                let (project, list) = match (&command, capture_text.clone()) {
                    // This process became the app for its own capture: the note goes to disk
                    // here too. Should that fail (still read only, a full disk), the notes area
                    // keeps the text in a draft to copy, as before.
                    (CliCommand::Capture { folder, source }, Some(text)) => {
                        let settings = app.state::<SettingsStore>().get();
                        match capture_note(
                            &service,
                            folder.as_deref(),
                            source.as_deref(),
                            &text,
                            settings.language.as_deref(),
                            settings.new_note_color,
                            capture::local_now(),
                        ) {
                            Ok((_, request)) => (folder.clone(), vec![request]),
                            Err(error) => {
                                eprintln!("hangar-note: capture held in the window: {error}");
                                requests::plan(command.clone(), Some(text))
                            }
                        }
                    }
                    _ => requests::plan(command.clone(), capture_text.clone()),
                };
                windows::deliver(app.handle(), &app.state::<Requests>(), project, list);
            }
            // Every window of the start is built: a second start or a key pressed meanwhile is
            // done now.
            let handle = app.handle().clone();
            if let Err(error) = app
                .state::<AfterStart<Outside>>()
                .start(move |what| act_on_outside(&handle, what))
            {
                eprintln!("hangar-note: second starts and key combinations do nothing: {error}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::take_hub_requests,
            commands::remember_hub,
            commands::hub_memory,
            commands::list_note_folders,
            commands::list_notes,
            commands::search_notes,
            commands::read_note,
            commands::get_sticky,
            commands::write_note,
            commands::write_sticky,
            commands::read_note_image,
            commands::add_note_image,
            commands::read_sticky_image,
            commands::add_sticky_image,
            attachments::add_note_file,
            attachments::add_sticky_file,
            attachments::pick_note_files,
            attachments::pick_sticky_files,
            attachments::read_note_file,
            attachments::read_sticky_file,
            attachments::open_note_file,
            attachments::open_sticky_file,
            commands::create_note,
            commands::new_sticky,
            commands::rename_note,
            commands::delete_note,
            commands::note_flushed,
            commands::list_trash,
            commands::restore_note,
            restructure::split_note,
            restructure::merge_notes,
            restructure::undo_restructure,
            commands::set_note_color,
            commands::set_note_cards,
            commands::change_notes,
            commands::set_note_on_top,
            commands::set_note_see_through,
            commands::set_note_rolled_up,
            commands::note_rolled_up,
            commands::set_note_project_only,
            commands::hidden_stickies,
            commands::open_programs,
            commands::set_note_program,
            commands::show_note_always,
            image_text::image_text_status,
            image_text::read_note_image_text,
            image_text::read_sticky_image_text,
            commands::arrange_stickies,
            desk_sets::list_desk_sets,
            desk_sets::save_desk_set,
            desk_sets::update_desk_set,
            desk_sets::rename_desk_set,
            desk_sets::delete_desk_set,
            desk_sets::restore_desk_set,
            desk_sets::switch_desk_set,
            commands::to_desktop,
            commands::from_desktop,
            commands::close_note,
            commands::note_tabs,
            commands::activate_tab,
            commands::move_tab,
            commands::close_tab,
            commands::close_tabs,
            commands::detach_tab,
            commands::attach_tab,
            commands::export_note,
            commands::reveal_note,
            commands::reveal_notes_folder,
            commands::copy_note,
            commands::copy_text,
            commands::open_hub,
            commands::get_settings,
            commands::set_settings,
            commands::add_own_color,
            commands::update_own_color,
            commands::remove_own_color,
            commands::set_autostart,
            commands::set_tray_labels,
            commands::set_hub_on_top,
            commands::set_sidebar_open,
            commands::ignore_link_title,
            commands::reset_ignored_links,
            commands::set_card_mode,
            commands::set_list_sort,
            commands::set_note_text_size,
            commands::set_sidebar_width,
            commands::set_list_width,
            commands::set_last_project,
            commands::window_ready,
            commands::drive_sync_status,
            commands::list_saved_searches,
            commands::create_saved_search,
            commands::rename_saved_search,
            commands::delete_saved_search,
            commands::restore_saved_search,
            snippets::list_snippets,
            snippets::create_snippet,
            snippets::update_snippet,
            snippets::delete_snippet,
            snippets::restore_snippet,
            tidy::set_note_snooze,
            tidy::see_note_snooze,
            tidy::cleanup_scan,
            tidy::cleanup_cancel,
            tidy::cleanup_delete,
            commands::list_categories,
            commands::create_category,
            commands::update_category,
            commands::move_category,
            commands::delete_category,
            commands::restore_category,
            commands::set_note_category,
            commands::set_note_pinned,
            commands::set_note_symbol,
            commands::read_note_thumbnail,
            commands::list_archive,
            commands::set_note_archived,
            commands::find_today_note,
            commands::create_today_note,
            commands::project_branch,
            commands::find_branch_note,
            commands::create_branch_note,
            commands::list_templates,
            commands::save_template,
            commands::rename_template,
            commands::delete_template,
            commands::restore_template,
            commands::open_tasks,
            commands::notes_with_open_tasks,
            commands::set_task_done,
            commands::note_titles,
            commands::note_backlinks,
            commands::create_linked_note,
            commands::follow_link,
            commands::set_new_note_shortcut,
            commands::set_quick_search_shortcut,
            commands::set_clipboard_note_shortcut,
            commands::set_screen_clip_shortcut,
            commands::take_screen_clip,
            commands::set_inbox_shortcut,
            commands::set_note_inbox,
            commands::search_settings,
            commands::quick_search,
            commands::open_search_hit,
            commands::close_search,
            commands::family_apps,
            commands::open_family_app,
            commands::open_family_page,
            commands::update_status,
            commands::check_update,
            commands::install_update,
            commands::set_update_checks,
            commands::third_party_notices,
            import::import_preview,
            import::import_run,
            import::import_cancel,
            commands::list_versions,
            commands::read_version,
            commands::restore_version,
            commands::delete_versions,
            commands::versions_summary,
            commands::set_keep_versions,
            commands::show_versions,
            commands::print_sticky,
            commands::hangar_installed,
            commands::hangar_sessions,
            commands::send_note_to_hangar,
            commands::send_sticky_to_hangar,
            commands::hangar_waiting,
            chat::chat_models,
            chat::chat_start,
            chat::chat_next,
            chat::chat_cancel,
            chat::chat_consent,
            chat::chat_reset_consents,
            chat::chat_start_hangar,
            ask::ask_prepare,
            ask::ask_exclude,
            ask::ask_start,
            ask::ask_reset,
            shared::shared_status,
            shared::shared_team_overview,
            shared::shared_team_level,
            shared::shared_prepare,
            shared::shared_cancel,
            shared::shared_copy_code,
            shared::shared_save_code,
            shared::shared_enable,
            shared::shared_accept,
            shared::shared_unlock,
            shared::shared_list,
            shared::shared_read,
            shared::shared_create,
            shared::shared_save,
            shared::shared_rename,
            shared::shared_delete,
            shared::shared_trash,
            shared::shared_restore,
            shared::shared_move_in,
            shared::shared_move_out,
            shared::shared_set_color,
            shared::shared_versions,
            shared::shared_read_version,
            shared::shared_restore_version,
            shared::shared_search,
            shared_desk::shared_to_desktop,
            shared_desk::send_shared_to_hangar,
            shared_desk::shared_sticky_status,
            shared_desk::shared_sticky_read,
            shared_desk::shared_sticky_save,
            shared_desk::shared_sticky_rename,
            shared_desk::shared_sticky_set_look,
            shared_desk::shared_sticky_roll,
            shared_desk::shared_sticky_rolled,
            shared_desk::shared_sticky_close,
            shared_desk::send_shared_sticky_to_hangar,
            locked::locked_status,
            locked::locked_set_names,
            locked::locked_news_read,
            locked::locked_set_minutes,
            locked::locked_enter,
            locked::locked_leave,
            locked::locked_lock,
            locked::locked_input,
            locked::locked_drawn,
            locked::locked_handed_over,
            locked::locked_unlock_code,
            locked::locked_unlock_device,
            locked::locked_cancel_prompt,
            locked::locked_allow_writing,
            locked::locked_reinstate,
            locked::locked_begin_set_up,
            locked::locked_cancel_set_up,
            locked::locked_copy_code,
            locked::locked_save_code,
            locked::locked_finish_set_up,
            locked::locked_prepare_device,
            locked::locked_add_device,
            locked::locked_cancel_device,
            locked::locked_remove_device,
            locked::locked_list,
            locked::locked_search,
            locked::locked_open,
            locked::locked_create,
            locked::locked_rename,
            locked::locked_set_color,
            locked::locked_accept,
            locked::locked_delete,
            locked::locked_discard_blank,
            locked::locked_trash,
            locked::locked_restore,
            locked::locked_purge,
            locked::locked_versions,
            locked::locked_read_version,
            locked::locked_restore_version,
            locked::locked_draft,
            locked::locked_save,
            locked::locked_close,
            locked::locked_copy,
            locked::locked_to_desktop,
            locked::locked_sticky_status,
            locked::locked_sticky_unlock,
            locked::locked_sticky_open,
            locked::locked_sticky_close,
            locked::locked_lock_note,
            locked::locked_remove_lock,
            locked::locked_resume_moves,
            locked::locked_bring_back,
            locked::locked_discard_damaged,
            locked::locked_discard,
            locked::locked_accept_plain,
            dictation::dictation_prefs,
            dictation::set_dictation_prefs,
            dictation::dictation_start,
            dictation::dictation_stop,
            dictation::dictation_cancel,
            dictation::dictation_take,
            dictation::dictation_status,
            dictation::dictation_install_model,
            dictation::dictation_cancel_install,
            dictation::dictation_remove_model,
        ])
        .build(tauri::generate_context!())?;

    app.run(|handle, event| match event {
        // The last window closed: with a tray icon the app keeps running there.
        RunEvent::ExitRequested {
            code: None, api, ..
        } if tray::present(handle) => api.prevent_exit(),
        RunEvent::Exit => before_exit(handle),
        _ => {}
    });
    Ok(())
}

/// What the end of the app does: the places written, Hangar Drive's client and the poll of Hangar's
/// events stopped, the channel's endpoint file removed. On `RunEvent::Exit`, and right before an update's installer starts,
/// which ends the process without that event (`updates.rs`).
pub(crate) fn before_exit<R: Runtime>(handle: &AppHandle<R>) {
    handle.state::<BoundsSaver>().flush(None);
    // A copied recovery code does not outlive the app on the clipboard (ADR 0021).
    shared::clear_copied_code(handle);
    // An end nobody asked the windows about: the locked notes lock all the same (ADR 0053).
    if !locked::lock_for_good(handle) {
        eprintln!("hangar-note: a text of a locked note is on no disk");
    }
    // Neither does a copied text of a locked note.
    if let Some(clipboard) = handle.try_state::<secret_clipboard::SecretClipboard>() {
        clipboard.clear();
    }
    if let Some(drive) = handle.try_state::<Arc<drive::DriveSync>>() {
        drive.stop();
    }
    if let Some(link) = handle.try_state::<Arc<hangar_note_core::to_hangar::HangarLink>>() {
        link.stop();
    }
    if let Some(state) = handle.try_state::<ChannelState>() {
        remove_endpoint(&state);
    }
    // Last: the write may wait for a file lock, which must hold back nothing above.
    if let Err(error) = handle.state::<SettingsStore>().save_text_size() {
        eprintln!("hangar-note: text size not saved: {error}");
    }
}
