//! Updates of the app itself (ADR 0014), through the official updater plugin on the Rust side
//! only: the frontend holds no `updater:*` permission and calls the app's own commands
//! (`update_status`, `check_update`, `install_update`), which answer fixed views and codes.
//!
//! - **Check.** Ten seconds after the start and then at most once a day, in the background and
//!   only while "Look for updates automatically" is on; or when the person asks in the settings.
//!   The endpoint and the public key come from `tauri.conf.json` (`plugins.updater`); which
//!   version is newer decides `update::is_newer` of the core, so a rebuild of the same `X.Y.Z`
//!   with a higher build number is offered too. A failed background check shows nothing.
//! - **Install**, only on the person's click (settings, the notes area's notice, the tray): the
//!   installer is downloaded and its signature checked by the plugin first, then every editor
//!   saves as on "Quit" (one that cannot keeps the app and comes to the front), then the NSIS
//!   installer starts in passive mode and the app ends. The installer starts the new version
//!   afterwards, without the command line this run had (a `capture` must not run twice).
//! - **Linux** (ADR 0035): only the AppImage updates itself. The plugin replaces the AppImage
//!   file; it ends nothing, so the app saves, runs what its end runs and starts the new file
//!   (`restart_appimage`). A .deb is updated through the downloads page: the settings say so
//!   (`UpdateView::manual`), nothing is checked.
//! - **No network in debug builds** unless `HANGAR_NOTE_UPDATES=1` (`update::UPDATES_ENV`), and
//!   none on platforms without published updates (Windows and the Linux AppImage). Every request goes
//!   over HTTPS only, redirects included (`https_only`), and a download larger than
//!   `update::MAX_DOWNLOAD_BYTES` is cut off.
//! - **Leftovers.** The plugin leaves the installer's folder in the temp folder; each start
//!   removes the old ones (`update::leftovers`).

use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::task::Poll;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter as _, Manager as _, Runtime};
use tauri_plugin_updater::{Error as UpdaterError, Update, UpdaterExt as _};

use crate::tray;
use crate::windows::{self, AppError};
use hangar_note_core::fsio::lock;
use hangar_note_core::settings::SettingsStore;
use hangar_note_core::update::{
    self, CheckOrigin, CheckOutcome, InstallStart, UpdateCode, UpdateMachine, UpdateView,
};

/// To every window, with the new [`UpdateView`], whenever the state changes.
pub const UPDATE_CHANGED_EVENT: &str = "update-changed";
/// How long a check may take; `latest.json` is a few hundred bytes.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the download of the installer may take, on a slow line too.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// The NSIS installer starts the app again when it is done (`.onInstSuccess` of Tauri's
/// template), here without `/ARGS`, so the new version starts as from the Start menu.
pub const RESTART_ARG: &str = "/R";

/// The update state of this run and the update found last.
pub struct Updates {
    enabled: bool,
    /// A package install that the person updates by hand (ADR 0035).
    manual: bool,
    machine: Mutex<UpdateMachine>,
    /// What the plugin found; downloaded and installed on the person's click.
    found: Mutex<Option<Update>>,
    /// The plugin ran its hook right before the installer: the tray and the plugins are gone.
    torn_down: AtomicBool,
}

impl Updates {
    pub fn new(enabled: bool, manual: bool) -> Self {
        Self {
            enabled,
            manual,
            machine: Mutex::new(UpdateMachine::default()),
            found: Mutex::new(None),
            torn_down: AtomicBool::new(false),
        }
    }

    /// The view, with `last_check` the seconds of the last check that went through
    /// (`settings.json`).
    pub fn view(&self, last_check: Option<u64>) -> UpdateView {
        UpdateView {
            enabled: self.enabled,
            manual: self.manual,
            current: update::display_version(env!("CARGO_PKG_VERSION")),
            last_check_ms: update::last_check_ms(last_check),
            phase: lock(&self.machine).phase(),
        }
    }

    /// The version the tray offers to install, displayed form.
    pub fn offered(&self) -> Option<String> {
        lock(&self.machine).offered().map(str::to_owned)
    }
}

/// The bundle this binary was packaged in, as the bundler patched it into the program (the same
/// answer the plugin uses to choose its entry in `latest.json`).
#[cfg(target_os = "linux")]
fn linux_bundle() -> Option<tauri::utils::config::BundleType> {
    tauri::utils::platform::bundle_type()
}

/// Whether this run is the AppImage the updater may replace. The plugin writes over the path in
/// `APPIMAGE`, which any parent process can set, so it counts only when it names a regular file
/// and this program runs from a mount of the AppImage runtime
/// (`update::appimage_may_update`). The runtime names its own program (`squashfuse`) as the
/// source in `/proc/self/mountinfo`, not the file, so this checks the kind of mount and where the
/// program lies, not that the mount is of exactly that file. `APPDIR` is resolved first (`/tmp`
/// may be a link), as the executable's path and the mount point in mountinfo already are.
#[cfg(target_os = "linux")]
fn running_from_its_appimage() -> bool {
    let appimage = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from);
    let is_file = appimage
        .as_deref()
        .and_then(|path| std::fs::symlink_metadata(path).ok())
        .is_some_and(|metadata| metadata.is_file());
    let appdir = std::env::var_os("APPDIR").and_then(|dir| std::fs::canonicalize(dir).ok());
    let exe = tauri::utils::platform::current_exe().ok();
    let mountinfo = std::fs::read("/proc/self/mountinfo")
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    update::appimage_may_update(
        appimage.as_deref(),
        is_file,
        appdir.as_deref(),
        exe.as_deref(),
        &mountinfo,
    )
}

/// Whether this build updates itself: Windows, and on Linux the AppImage only (the one format the
/// plugin replaces in place), started the way an AppImage starts. A debug build reaches the
/// network only with [`update::UPDATES_ENV`] set to `1`.
pub fn enabled() -> bool {
    #[cfg(target_os = "linux")]
    let platform = matches!(
        linux_bundle(),
        Some(tauri::utils::config::BundleType::AppImage)
    ) && running_from_its_appimage();
    #[cfg(not(target_os = "linux"))]
    let platform = cfg!(windows);
    platform
        && update::network_allowed(
            std::env::var_os(update::UPDATES_ENV).as_deref(),
            cfg!(debug_assertions),
        )
}

/// Whether this installation is one the person updates by hand: the .deb (or an .rpm) on Linux,
/// and an AppImage that cannot replace itself (started without its runtime's mount, or with an
/// `APPIMAGE` that is not its own file). The settings tell it instead of offering a check that
/// could not install anything.
pub fn manual() -> bool {
    #[cfg(target_os = "linux")]
    {
        match linux_bundle() {
            Some(tauri::utils::config::BundleType::Deb | tauri::utils::config::BundleType::Rpm) => {
                true
            }
            Some(tauri::utils::config::BundleType::AppImage) => !running_from_its_appimage(),
            _ => false,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// The fixed code of a failure of the plugin. Offline is every transport failure (no network, a
/// proxy, a timeout, TLS); a signature that does not hold is never installed; everything else
/// (no `latest.json`, a broken one, a failed download, the installer not started) is `failed`,
/// and so is a request the client refused itself: a redirect to plain `http://` (`https_only`) or
/// too many redirects. Those are no network trouble the person could wait out.
pub fn code_of(error: &UpdaterError) -> UpdateCode {
    match error {
        UpdaterError::Reqwest(error) if error.is_redirect() || error.is_builder() => {
            UpdateCode::Failed
        }
        UpdaterError::Reqwest(_) => UpdateCode::Offline,
        UpdaterError::Minisign(_)
        | UpdaterError::Base64(_)
        | UpdaterError::SignatureUtf8(_)
        | UpdaterError::SignedVersionMismatch { .. }
        | UpdaterError::MissingSignedVersion => UpdateCode::Signature,
        _ => UpdateCode::Failed,
    }
}

/// The view the windows get, with the time of the last check from the settings.
pub fn view<R: Runtime>(app: &AppHandle<R>) -> UpdateView {
    let last = app.state::<SettingsStore>().get().last_update_check;
    app.state::<Updates>().view(last)
}

/// The updater's HTTP client allows HTTPS only, so a redirect to a plain `http://` address fails
/// as well (the endpoint check of the plugin looks at the configured address only).
pub fn https_only(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder.https_only(true)
}

fn seconds_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Tells every window and the tray.
fn changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit(UPDATE_CHANGED_EVENT, view(app));
    tray::refresh(app);
}

/// One check; `None` when none started (one or an installation is under way, or this build does
/// not update itself). A check that went through is remembered in `settings.json`, so the
/// background waits a day from it.
async fn check_once<R: Runtime>(app: &AppHandle<R>, origin: CheckOrigin) -> Option<CheckOutcome> {
    let updates = app.state::<Updates>();
    if !updates.enabled || !lock(&updates.machine).begin_check(origin) {
        return None;
    }
    changed(app);
    // Runs right before the plugin starts the installer and ends the process: what the app's own
    // end does (`RunEvent::Exit` never comes), then the plugin's default, Tauri's cleanup.
    let hook_app = app.clone();
    let found = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        // Carried by the update found, so the download is HTTPS only as well.
        .configure_client(https_only)
        .on_before_exit(move || {
            hook_app
                .state::<Updates>()
                .torn_down
                .store(true, Ordering::SeqCst);
            crate::before_exit(&hook_app);
            hook_app.cleanup_before_exit();
        })
        .build();
    let found = match found {
        Ok(updater) => updater.check().await,
        Err(error) => Err(error),
    };
    let outcome = match found {
        Ok(Some(found)) => {
            let version = update::display_version(&found.version);
            *lock(&updates.found) = Some(found);
            CheckOutcome::Available(version)
        }
        Ok(None) => {
            *lock(&updates.found) = None;
            CheckOutcome::UpToDate
        }
        Err(error) => {
            // The plugin's text names the endpoint at most, never a note or a path.
            eprintln!("hangar-note: update check failed: {error}");
            CheckOutcome::Failed(code_of(&error))
        }
    };
    if !matches!(outcome, CheckOutcome::Failed(_)) {
        if let Err(error) = app
            .state::<SettingsStore>()
            .set_last_update_check(seconds_now())
        {
            eprintln!("hangar-note: time of the update check not stored: {error}");
        }
    }
    lock(&updates.machine).finish_check(outcome.clone());
    changed(app);
    Some(outcome)
}

/// The person's "Check for updates"; answers the state after it.
pub async fn check_now<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateView, AppError> {
    let updates = app.state::<Updates>();
    if !updates.enabled {
        return Err(AppError::Update(UpdateCode::Off));
    }
    check_once(app, CheckOrigin::Person).await;
    Ok(view(app))
}

/// The background check: first after [`update::FIRST_CHECK_DELAY`], then each
/// [`update::RECHECK_TICK`] whenever one is due and the setting is on. The thread ends with the
/// process.
pub fn start_background<R: Runtime>(app: &AppHandle<R>) {
    if !app.state::<Updates>().enabled {
        return;
    }
    let app = app.clone();
    let started = std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            std::thread::sleep(update::FIRST_CHECK_DELAY);
            loop {
                let settings = app.state::<SettingsStore>().get();
                if settings.update_checks
                    && update::check_due(settings.last_update_check, seconds_now())
                {
                    tauri::async_runtime::block_on(check_once(&app, CheckOrigin::Background));
                }
                std::thread::sleep(update::RECHECK_TICK);
            }
        });
    if let Err(error) = started {
        eprintln!("hangar-note: no automatic update check: {error}");
    }
}

/// "Install update": download and check, let every editor save, start the installer. On Windows
/// a successful installation ends the process inside the plugin, so `Ok` comes back only from a
/// request that had nothing to do (a second click while one runs).
pub async fn install<R: Runtime>(app: &AppHandle<R>) -> Result<(), AppError> {
    let updates = app.state::<Updates>();
    if !updates.enabled {
        return Err(AppError::Update(UpdateCode::Off));
    }
    let start = lock(&updates.machine).begin_install();
    match start {
        InstallStart::Go(_) => {}
        InstallStart::Busy => return Ok(()),
        InstallStart::Nothing => return Err(AppError::Update(UpdateCode::NoUpdate)),
    }
    changed(app);
    let result = install_found(app).await;
    if let Err(code) = result {
        lock(&updates.machine).install_failed(code);
        changed(app);
        return Err(AppError::Update(code));
    }
    Ok(())
}

async fn install_found<R: Runtime>(app: &AppHandle<R>) -> Result<(), UpdateCode> {
    let updates = app.state::<Updates>();
    let Some(mut found) = lock(&updates.found).clone() else {
        return Err(UpdateCode::NoUpdate);
    };
    if !update::download_allowed(found.download_url.as_str()) {
        eprintln!("hangar-note: update refused: the installer is not offered over https");
        return Err(UpdateCode::Failed);
    }
    found.timeout = Some(DOWNLOAD_TIMEOUT);
    // The restart arguments are the installer's own (`RESTART_ARG`, set on the plugin).
    let found = found.restart_after_install(false);
    // `download` checks the signature (and the version it was signed for) before it answers.
    let bytes = limited_download(&found).await?;

    // Everything typed goes to disk before the installer may end the app.
    let saver = app.clone();
    tauri::async_runtime::spawn_blocking(move || windows::save_before_update(&saver))
        .await
        .map_err(|_| UpdateCode::Failed)?
        .map_err(|_| UpdateCode::NotSaved)?;

    // On Windows this starts the installer and ends the process; on Linux it replaces the
    // AppImage file and returns.
    match found.install(&bytes) {
        Ok(()) => {
            #[cfg(target_os = "linux")]
            restart_appimage(app);
            #[cfg(not(target_os = "linux"))]
            Ok(())
        }
        Err(error) => {
            eprintln!("hangar-note: update not installed: {error}");
            if updates.torn_down.load(Ordering::SeqCst) {
                // The tray and the plugins are gone already (the hook ran just before the
                // installer would have started). Everything was saved: start the program again
                // without this run's arguments (a `capture` must not run twice), and end.
                start_again_and_end();
            }
            Err(code_of(&error))
        }
    }
}

/// Downloads the update, cut off once it passes [`update::MAX_DOWNLOAD_BYTES`] (or the server
/// announces more). The plugin collects the bytes in memory and offers no limit of its own; the
/// download future is dropped, which ends the request, as soon as a chunk crosses the limit.
async fn limited_download(found: &Update) -> Result<Vec<u8>, UpdateCode> {
    let received = AtomicU64::new(0);
    let over = AtomicBool::new(false);
    let download = found.download(
        |chunk, announced| {
            let chunk = u64::try_from(chunk).unwrap_or(u64::MAX);
            let total = received
                .fetch_add(chunk, Ordering::SeqCst)
                .saturating_add(chunk);
            if update::too_large(total, announced) {
                over.store(true, Ordering::SeqCst);
            }
        },
        || {},
    );
    match until_over(download, &over).await {
        Some(Ok(bytes)) if !over.load(Ordering::SeqCst) => Ok(bytes),
        Some(Ok(_)) | None => {
            eprintln!("hangar-note: update download cut off: larger than the limit");
            Err(UpdateCode::Failed)
        }
        Some(Err(error)) => {
            eprintln!("hangar-note: update download failed: {error}");
            Err(code_of(&error))
        }
    }
}

/// Runs `future` until it ends (`Some`) or `over` is set (`None`); then the future is dropped,
/// which for a download ends the request. `over` is looked at before and after every poll.
async fn until_over<F: Future>(future: F, over: &AtomicBool) -> Option<F::Output> {
    let mut future = pin!(future);
    std::future::poll_fn(|context| {
        if over.load(Ordering::SeqCst) {
            return Poll::Ready(None);
        }
        match future.as_mut().poll(context) {
            Poll::Ready(output) => Poll::Ready(Some(output)),
            Poll::Pending if over.load(Ordering::SeqCst) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// The update replaced the AppImage file: ends this run the way the app's own end does (places,
/// Hangar Drive client, channel endpoint, Tauri's cleanup; the plugin runs its hook on Windows
/// only), then starts the new file without this run's arguments and ends. The new file starts
/// from the AppImage's path, never from this run's mount, which goes away with this process.
#[cfg(target_os = "linux")]
fn restart_appimage<R: Runtime>(app: &AppHandle<R>) -> ! {
    crate::before_exit(app);
    app.cleanup_before_exit();
    match std::env::var_os("APPIMAGE").map(std::path::PathBuf::from) {
        Some(appimage) => {
            // `vars_os`: `vars` panics on a value that is not UTF-8, and this runs after the app
            // was ended half way.
            let appdir = std::env::var_os("APPDIR");
            let real_appdir = appdir
                .as_ref()
                .and_then(|dir| std::fs::canonicalize(dir).ok());
            let environment = std::env::vars_os();
            if let Err(error) = update::appimage_restart_command(
                &appimage,
                appdir.as_deref(),
                real_appdir.as_deref().map(std::path::Path::as_os_str),
                hangar_note_core::linux_session::x11_set_by_app(),
                environment,
            )
            .spawn()
            {
                eprintln!("hangar-note: the updated AppImage was not started: {error}");
            }
        }
        // Not started from an AppImage after all: the program's own file.
        None => start_again(),
    }
    std::process::exit(0);
}

/// Starts this program anew, without arguments, and ends this process.
fn start_again_and_end() -> ! {
    start_again();
    std::process::exit(0);
}

fn start_again() {
    match std::env::current_exe() {
        Ok(exe) => {
            if let Err(error) = update::plain_start_command(&exe).spawn() {
                eprintln!("hangar-note: not started again after the update: {error}");
            }
        }
        Err(error) => eprintln!("hangar-note: own program not found: {error}"),
    }
}

/// Removes the installer folders earlier updates left in the temp folder, in the background.
pub fn remove_leftovers<R: Runtime>(app: &AppHandle<R>) {
    let product = app.package_info().name.clone();
    let started = std::thread::Builder::new()
        .name("update-leftovers".into())
        .spawn(move || {
            // Where the plugin wrote the installer; only its own update folders are touched.
            let temp = std::env::temp_dir();
            let gone = update::leftovers::remove_stale(&temp, &product, SystemTime::now());
            if gone > 0 {
                eprintln!("hangar-note: removed {gone} folder(s) of earlier updates");
            }
        });
    if let Err(error) = started {
        eprintln!("hangar-note: earlier update folders stay: {error}");
    }
}

/// The updater plugin with the app's version rule and installer arguments.
pub fn plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R, tauri_plugin_updater::Config> {
    tauri_plugin_updater::Builder::new()
        .default_version_comparator(|current, release| {
            update::is_newer(&current.to_string(), &release.version.to_string())
        })
        .installer_arg(RESTART_ARG)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_failures_get_fixed_codes() {
        assert_eq!(
            code_of(&UpdaterError::Network("status 500".into())),
            UpdateCode::Failed
        );
        assert_eq!(code_of(&UpdaterError::ReleaseNotFound), UpdateCode::Failed);
        assert_eq!(
            code_of(&UpdaterError::TargetNotFound("windows-x86_64".into())),
            UpdateCode::Failed
        );
        assert_eq!(
            code_of(&UpdaterError::MissingSignedVersion),
            UpdateCode::Signature
        );
        assert_eq!(
            code_of(&UpdaterError::SignedVersionMismatch {
                signed: "0.4.0+60".into(),
                announced: "0.5.0+70".into()
            }),
            UpdateCode::Signature
        );
        assert_eq!(
            code_of(&UpdaterError::SignatureUtf8("x".into())),
            UpdateCode::Signature
        );
        assert_eq!(
            code_of(&UpdaterError::InsecureTransportProtocol),
            UpdateCode::Failed
        );
    }

    #[test]
    fn a_debug_build_never_updates_without_the_opt_in() {
        // The test binary is a debug build; the variable is not set in the check suite.
        if std::env::var_os(update::UPDATES_ENV).is_none() {
            assert!(!enabled());
        }
        let updates = Updates::new(false, false);
        let view = updates.view(None);
        assert!(!view.enabled);
        assert_eq!(view.phase, update::UpdatePhase::Idle);
        assert_eq!(updates.offered(), None);
    }

    /// A download that crosses the limit is dropped at its next pause, never awaited to the end.
    #[test]
    fn a_download_over_the_limit_is_dropped() {
        use std::sync::atomic::AtomicUsize;
        let over = AtomicBool::new(false);
        let polls = AtomicUsize::new(0);
        // Each poll is one chunk; the third crosses the limit, the download never ends by itself.
        let endless = std::future::poll_fn(|context| {
            if polls.fetch_add(1, Ordering::SeqCst) == 2 {
                over.store(true, Ordering::SeqCst);
            }
            context.waker().wake_by_ref();
            Poll::<Vec<u8>>::Pending
        });
        assert_eq!(
            tauri::async_runtime::block_on(until_over(endless, &over)),
            None
        );
        assert_eq!(polls.load(Ordering::SeqCst), 3);

        let fine = AtomicBool::new(false);
        let done = async { vec![1_u8, 2, 3] };
        assert_eq!(
            tauri::async_runtime::block_on(until_over(done, &fine)),
            Some(vec![1, 2, 3])
        );
    }

    /// No request leaves over plain HTTP, redirects included: reqwest refuses the address before
    /// it connects, so this test never reaches the network.
    #[test]
    fn the_updater_client_is_https_only() {
        // What the plugin does before its own requests (tauri-plugin-updater 2.14.1).
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = https_only(reqwest::Client::builder()).build().unwrap();
        let sent =
            tauri::async_runtime::block_on(client.get("http://example.invalid/latest.json").send());
        let error = sent.unwrap_err();
        assert!(error.is_builder(), "{error}");
        // Refused by the client itself: a failure, not "offline".
        assert_eq!(code_of(&UpdaterError::Reqwest(error)), UpdateCode::Failed);
        // A connection nobody takes (a closed port on this machine, nothing leaves it): offline.
        let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        let sent = tauri::async_runtime::block_on(
            client
                .get(format!("https://127.0.0.1:{port}/latest.json"))
                .send(),
        );
        let error = sent.unwrap_err();
        assert!(error.is_connect(), "{error}");
        assert_eq!(code_of(&UpdaterError::Reqwest(error)), UpdateCode::Offline);
    }
}
