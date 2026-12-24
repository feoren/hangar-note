//! Windows Hello as the device slot of the locked notes (ADR 0053): `KeyCredentialManager` behind
//! the core's `DeviceUnlock`, and the check of its signatures.
//!
//! A prompt comes only out of [`Prompts::after_click`], one at a time, and [`Prompts::cancel`]
//! ends it from any thread: the caller has its answer at once, whatever Windows does with the
//! prompt, and a key or a signature that still arrives is deleted or wiped. Until Windows has ended
//! that prompt no other action may ask, or two of them would stand next to each other; but only for
//! [`STRAY_LIMIT`], so one that Windows forgot does not shut the person out. All calls block, so
//! they belong on a worker thread; the main one is refused.
//!
//! What Windows' own prompt looks like, and in which window order it appears, is Windows' matter:
//! this app only allows it to come to the front and never looks for, or touches, a window of
//! another program.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use hangar_note_core::fsio::lock;
use hangar_note_core::locked::slots::{DeviceError, DeviceUnlock, Hardware};
use zeroize::Zeroizing;

/// `RPC_E_WRONG_THREAD`: asked on the main thread, whose windows would freeze behind the prompt.
const WRONG_THREAD: i32 = 0x8001_010E_u32 as i32;

/// How long a prompt that Windows did not end keeps the next action from asking.
const STRAY_LIMIT: Duration = Duration::from_secs(10);

/// One action of the person. [`Hello`] holds it, and so does every call to Windows that has not
/// answered yet.
#[derive(Default)]
struct Action {
    cancelled: AtomicBool,
}

impl Action {
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

struct Current {
    action: Weak<Action>,
    /// When its [`Hello`] went.
    ended: Option<Instant>,
}

impl Current {
    fn may_be_followed(&self, limit: Duration) -> bool {
        self.action.strong_count() == 0 || self.ended.is_some_and(|ended| ended.elapsed() >= limit)
    }
}

/// The app's Hello prompts, one at a time. Managed state, made on the main thread.
pub struct Prompts {
    main: ThreadId,
    stray_limit: Duration,
    current: Arc<Mutex<Option<Current>>>,
}

impl Prompts {
    /// Called on the main thread, which [`Hello`] refuses from then on.
    pub fn on_main_thread() -> Self {
        Self {
            main: std::thread::current().id(),
            stray_limit: STRAY_LIMIT,
            current: Arc::default(),
        }
    }

    /// Hello for one action of the person. Only for a command that a click has started, never at
    /// the start of the app, by a timer or as a repetition. `None` while another one is asked.
    pub fn after_click(&self) -> Option<Hello> {
        let mut current = lock(&self.current);
        if current
            .as_ref()
            .is_some_and(|current| !current.may_be_followed(self.stray_limit))
        {
            return None;
        }
        let action = Arc::new(Action::default());
        *current = Some(Current {
            action: Arc::downgrade(&action),
            ended: None,
        });
        Some(Hello {
            main: self.main,
            current: self.current.clone(),
            action,
        })
    }

    /// "Cancel", or the notes lock: the running action ends as cancelled, further prompts of it
    /// included.
    pub fn cancel(&self) {
        let current = lock(&self.current);
        if let Some(action) = current
            .as_ref()
            .and_then(|current| current.action.upgrade())
        {
            action.cancelled.store(true, Ordering::SeqCst);
        }
    }
}

/// Windows Hello for one action of the person.
pub struct Hello {
    main: ThreadId,
    current: Arc<Mutex<Option<Current>>>,
    action: Arc<Action>,
}

impl Hello {
    fn may_ask(&self) -> Result<(), DeviceError> {
        if std::thread::current().id() == self.main {
            return Err(DeviceError::Failed(WRONG_THREAD));
        }
        if self.action.is_cancelled() {
            return Err(DeviceError::Cancelled);
        }
        Ok(())
    }
}

impl Drop for Hello {
    fn drop(&mut self) {
        if let Some(current) = lock(&self.current).as_mut() {
            // Not the one of a later action, which followed after the limit.
            if current.action.as_ptr() == Arc::as_ptr(&self.action) {
                current.ended = Some(Instant::now());
            }
        }
    }
}

impl DeviceUnlock for Hello {
    fn create(&self, name: &str) -> Result<Vec<u8>, DeviceError> {
        self.may_ask()?;
        platform::create(name, &self.action)
    }

    fn hardware(&self, name: &str) -> Hardware {
        match self.may_ask() {
            Ok(()) => platform::hardware(name, &self.action),
            Err(_) => Hardware::Unconfirmed,
        }
    }

    fn sign(&self, name: &str, message: &[u8]) -> Result<Zeroizing<Vec<u8>>, DeviceError> {
        self.may_ask()?;
        platform::sign(name, message, &self.action)
    }

    fn verify(&self, public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
        platform::pkcs1_sha256_verifies(public_key, message, signature)
    }

    fn forget(&self, name: &str) {
        platform::forget(name);
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub fn create(_: &str, _: &Arc<Action>) -> Result<Vec<u8>, DeviceError> {
        Err(DeviceError::NotSetUp)
    }

    pub fn hardware(_: &str, _: &Arc<Action>) -> Hardware {
        Hardware::Unconfirmed
    }

    pub fn sign(_: &str, _: &[u8], _: &Arc<Action>) -> Result<Zeroizing<Vec<u8>>, DeviceError> {
        Err(DeviceError::NotSetUp)
    }

    pub fn pkcs1_sha256_verifies(_: &[u8], _: &[u8], _: &[u8]) -> bool {
        false
    }

    pub fn forget(_: &str) {}
}

#[cfg(windows)]
mod platform {
    use std::sync::{Condvar, PoisonError};

    use windows::core::{Interface as _, RuntimeType, HRESULT, HSTRING};
    use windows::Security::Credentials::{
        KeyCredential, KeyCredentialAttestationStatus, KeyCredentialCreationOption,
        KeyCredentialManager, KeyCredentialOperationResult, KeyCredentialRetrievalResult,
        KeyCredentialStatus,
    };
    use windows::Security::Cryptography::Core::{
        AsymmetricAlgorithmNames, AsymmetricKeyAlgorithmProvider, CryptographicEngine,
    };
    use windows::Security::Cryptography::CryptographicBuffer;
    use windows::Storage::Streams::IBuffer;
    use windows::Win32::Foundation::{ERROR_CANCELLED, E_ABORT};
    use windows::Win32::System::WinRT::IBufferByteAccess;
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
    use windows_future::IAsyncOperation;
    use zeroize::Zeroize as _;

    use super::*;

    /// How soon a wait notices "Cancel".
    const LOOK_EVERY: Duration = Duration::from_millis(50);
    /// For answers that ask nobody. The attestation may fetch a certificate.
    const QUIET_LIMIT: Duration = Duration::from_secs(15);
    /// A key below this is none of ours.
    const MIN_KEY_BITS: u32 = 2048;

    // ----- What Windows' answers mean ------------------------------------------------------

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Asked {
        /// To make a key.
        Create,
        /// To open or use one.
        Use,
    }

    fn outcome(asked: Asked, status: KeyCredentialStatus) -> Result<(), DeviceError> {
        match status {
            KeyCredentialStatus::Success => Ok(()),
            // Microsoft's guide: making a key answers this while there is no PIN.
            KeyCredentialStatus::NotFound if asked == Asked::Create => Err(DeviceError::NotSetUp),
            KeyCredentialStatus::NotFound => Err(DeviceError::KeyGone),
            KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
                Err(DeviceError::Cancelled)
            }
            // `CredentialAlreadyExists` too: the key is not ours, and it is not replaced.
            other => Err(DeviceError::Failed(other.0)),
        }
    }

    /// Only a clear yes counts, and it is a hint: the certificates are not checked.
    fn hardware_of(status: KeyCredentialAttestationStatus) -> Hardware {
        match status {
            KeyCredentialAttestationStatus::Success => Hardware::Confirmed,
            _ => Hardware::Unconfirmed,
        }
    }

    fn error_of(error: windows::core::Error) -> DeviceError {
        let code = error.code();
        if code == E_ABORT || code == HRESULT::from_win32(ERROR_CANCELLED.0) {
            DeviceError::Cancelled
        } else {
            DeviceError::Failed(code.0)
        }
    }

    // ----- Waiting -------------------------------------------------------------------------

    enum Answer<T> {
        Waiting,
        /// Nobody waits any more: whatever comes goes to `late`.
        Abandoned,
        Here(windows::core::Result<T>),
    }

    /// Waits for `work` until it answers, `action` is cancelled or `limit` has passed. In the last
    /// two cases it returns at once; a result that is there or still comes goes to `late`, and until
    /// then `work` counts as part of `action`.
    fn wait<T: RuntimeType + Send + 'static>(
        work: &IAsyncOperation<T>,
        action: &Arc<Action>,
        limit: Option<Duration>,
        late: impl Fn(T) + Send + Sync + 'static,
    ) -> Result<T, DeviceError> {
        let shared = Arc::new((Mutex::new(Answer::Waiting), Condvar::new()));
        let late = Arc::new(late);
        let (for_handler, late_handler) = (shared.clone(), late.clone());
        let asking = action.clone();
        work.when(move |result| {
            // Windows has answered, so its prompt is gone.
            drop(asking);
            let mut slot = lock(&for_handler.0);
            if matches!(*slot, Answer::Abandoned) {
                drop(slot);
                if let Ok(value) = result {
                    late_handler(value);
                }
                return;
            }
            *slot = Answer::Here(result);
            for_handler.1.notify_one();
        })
        .map_err(error_of)?;

        let started = Instant::now();
        let mut slot = lock(&shared.0);
        loop {
            let stop = if action.is_cancelled() {
                Some(DeviceError::Cancelled)
            } else if limit.is_some_and(|limit| started.elapsed() >= limit) {
                Some(DeviceError::Failed(E_ABORT.0))
            } else {
                None
            };
            if let Some(why) = stop {
                let before = std::mem::replace(&mut *slot, Answer::Abandoned);
                // Not under the lock: Windows may call the handler from within `Cancel`.
                drop(slot);
                match before {
                    Answer::Here(Ok(value)) => late(value),
                    Answer::Here(Err(_)) => {}
                    Answer::Waiting | Answer::Abandoned => {
                        let _ = work.Cancel();
                    }
                }
                return Err(why);
            }
            if matches!(*slot, Answer::Here(_)) {
                if let Answer::Here(result) = std::mem::replace(&mut *slot, Answer::Abandoned) {
                    return result.map_err(error_of);
                }
            }
            slot = shared
                .1
                .wait_timeout(slot, LOOK_EVERY)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    // ----- Windows Hello -------------------------------------------------------------------

    /// Lets the prompt take the front, which the click gave to this app. Without it Windows may
    /// only blink in the taskbar. Nothing is brought anywhere, and no window is looked for.
    fn let_the_prompt_front() {
        // SAFETY: a plain call without pointers. It fails when this app is not in front, and
        // then nothing changes.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }

    pub fn create(name: &str, action: &Arc<Action>) -> Result<Vec<u8>, DeviceError> {
        let supported = KeyCredentialManager::IsSupportedAsync().map_err(error_of)?;
        if !wait(&supported, action, Some(QUIET_LIMIT), drop)? {
            return Err(DeviceError::NotSetUp);
        }
        let_the_prompt_front();
        let work = KeyCredentialManager::RequestCreateAsync(
            &HSTRING::from(name),
            KeyCredentialCreationOption::FailIfExists,
        )
        .map_err(error_of)?;
        let unwanted = name.to_owned();
        let made = wait(&work, action, None, move |made| {
            // Confirmed after "Cancel". Only if this call made it: a taken name stays untouched.
            if is_success(&made) {
                forget(&unwanted);
            }
        })?;
        outcome(Asked::Create, made.Status().map_err(error_of)?)?;
        let public_key = made
            .Credential()
            .and_then(|key| key.RetrievePublicKeyWithDefaultBlobType())
            .and_then(|blob| taken(&blob));
        match public_key {
            Ok(public_key) => Ok(public_key.to_vec()),
            Err(error) => {
                forget(name);
                Err(error_of(error))
            }
        }
    }

    fn is_success(result: &KeyCredentialRetrievalResult) -> bool {
        result
            .Status()
            .is_ok_and(|status| status == KeyCredentialStatus::Success)
    }

    fn open(name: &str, action: &Arc<Action>) -> Result<KeyCredential, DeviceError> {
        let work = KeyCredentialManager::OpenAsync(&HSTRING::from(name)).map_err(error_of)?;
        let found = wait(&work, action, Some(QUIET_LIMIT), drop)?;
        outcome(Asked::Use, found.Status().map_err(error_of)?)?;
        found.Credential().map_err(error_of)
    }

    pub fn hardware(name: &str, action: &Arc<Action>) -> Hardware {
        let status = || {
            let work = open(name, action)?
                .GetAttestationAsync()
                .map_err(error_of)?;
            wait(&work, action, Some(QUIET_LIMIT), drop)?
                .Status()
                .map_err(error_of)
        };
        status().map_or(Hardware::Unconfirmed, hardware_of)
    }

    pub fn sign(
        name: &str,
        message: &[u8],
        action: &Arc<Action>,
    ) -> Result<Zeroizing<Vec<u8>>, DeviceError> {
        let key = open(name, action)?;
        let data = CryptographicBuffer::CreateFromByteArray(message).map_err(error_of)?;
        let_the_prompt_front();
        let work = key.RequestSignAsync(&data).map_err(error_of)?;
        let signed = wait(&work, action, None, |signed| {
            let _ = signature_of(&signed);
        })?;
        outcome(Asked::Use, signed.Status().map_err(error_of)?)?;
        signature_of(&signed).map_err(error_of)
    }

    fn signature_of(
        signed: &KeyCredentialOperationResult,
    ) -> windows::core::Result<Zeroizing<Vec<u8>>> {
        taken(&signed.Result()?)
    }

    pub fn forget(name: &str) {
        // Not waited for: a key without its slot opens nothing.
        let _ = KeyCredentialManager::DeleteAsync(&HSTRING::from(name));
    }

    /// The bytes of `buffer`, which is wiped. Copies Windows made of it are out of reach.
    fn taken(buffer: &IBuffer) -> windows::core::Result<Zeroizing<Vec<u8>>> {
        let length = buffer.Length()? as usize;
        if length == 0 {
            return Ok(Zeroizing::default());
        }
        let access: IBufferByteAccess = buffer.cast()?;
        // SAFETY: `Buffer` returns the start of the memory `buffer` owns, of which the first
        // `Length` bytes are in use. `buffer` outlives the slice, and nobody else has it: it is
        // the result of a call that has ended, handed only to this function.
        let bytes = unsafe { std::slice::from_raw_parts_mut(access.Buffer()?, length) };
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        Ok(copy)
    }

    // ----- Signatures ----------------------------------------------------------------------

    /// Whether `signature` is `message`'s RSASSA-PKCS1-v1_5 signature with SHA-256 under
    /// `public_key` (X.509 `SubjectPublicKeyInfo`, RSA, 2048 bits or more). Asks nobody.
    pub fn pkcs1_sha256_verifies(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
        let verified = || -> windows::core::Result<bool> {
            let algorithm = AsymmetricAlgorithmNames::RsaSignPkcs1Sha256()?;
            let key = AsymmetricKeyAlgorithmProvider::OpenAlgorithm(&algorithm)?
                .ImportDefaultPublicKeyBlob(&CryptographicBuffer::CreateFromByteArray(
                    public_key,
                )?)?;
            if key.KeySize()? < MIN_KEY_BITS {
                return Ok(false);
            }
            CryptographicEngine::VerifySignature(
                &key,
                &CryptographicBuffer::CreateFromByteArray(message)?,
                &CryptographicBuffer::CreateFromByteArray(signature)?,
            )
        };
        verified().unwrap_or(false)
    }

    /// None of these calls Windows Hello: no key is made or opened and nothing is asked.
    #[cfg(test)]
    mod tests {
        use std::sync::mpsc;

        use base64::Engine as _;

        use super::super::test_keys::*;
        use super::*;

        fn bytes(base64: &str) -> Vec<u8> {
            base64::engine::general_purpose::STANDARD
                .decode(base64)
                .unwrap()
        }

        #[test]
        fn only_a_pkcs1_signature_with_sha256_verifies() {
            let key = bytes(TEST_KEY_A);
            let right = bytes(A_PKCS1_SHA256);
            assert!(pkcs1_sha256_verifies(&key, MESSAGE, &right));
            // PSS is a right signature of the same key, but another one every time.
            assert!(!pkcs1_sha256_verifies(&key, MESSAGE, &bytes(A_PSS_SHA256)));
            assert!(!pkcs1_sha256_verifies(
                &key,
                MESSAGE,
                &bytes(A_PKCS1_SHA512)
            ));
        }

        /// The same with signatures Windows makes itself, by software keys that live only in this
        /// test: its own PSS signature verifies as PSS and still not here.
        #[test]
        fn windows_own_signatures_are_told_apart_too() {
            let message = CryptographicBuffer::CreateFromByteArray(MESSAGE).unwrap();
            let signed_with = |algorithm: HSTRING| {
                let key = AsymmetricKeyAlgorithmProvider::OpenAlgorithm(&algorithm)
                    .and_then(|provider| provider.CreateKeyPair(2048))
                    .unwrap();
                let signature = CryptographicEngine::Sign(&key, &message).unwrap();
                assert!(CryptographicEngine::VerifySignature(&key, &message, &signature).unwrap());
                let public_key = key.ExportDefaultPublicKeyBlobType().unwrap();
                pkcs1_sha256_verifies(
                    &taken(&public_key).unwrap(),
                    MESSAGE,
                    &taken(&signature).unwrap(),
                )
            };
            assert!(signed_with(
                AsymmetricAlgorithmNames::RsaSignPkcs1Sha256().unwrap()
            ));
            assert!(!signed_with(
                AsymmetricAlgorithmNames::RsaSignPssSha256().unwrap()
            ));
        }

        #[test]
        fn anything_changed_does_not_verify() {
            let key = bytes(TEST_KEY_A);
            let right = bytes(A_PKCS1_SHA256);
            assert!(!pkcs1_sha256_verifies(&key, b"another message", &right));
            assert!(!pkcs1_sha256_verifies(&bytes(TEST_KEY_B), MESSAGE, &right));
            for at in [0, right.len() / 2, right.len() - 1] {
                let mut changed = right.clone();
                changed[at] ^= 1;
                assert!(!pkcs1_sha256_verifies(&key, MESSAGE, &changed));
            }
            assert!(!pkcs1_sha256_verifies(&key, MESSAGE, &right[1..]));
            let longer = [right.as_slice(), &[0]].concat();
            assert!(!pkcs1_sha256_verifies(&key, MESSAGE, &longer));
            assert!(!pkcs1_sha256_verifies(&key, MESSAGE, &[]));
            assert!(!pkcs1_sha256_verifies(&[], MESSAGE, &right));
            assert!(!pkcs1_sha256_verifies(&key[..40], MESSAGE, &right));
        }

        #[test]
        fn a_short_key_does_not_count() {
            assert!(!pkcs1_sha256_verifies(
                &bytes(TEST_KEY_SHORT),
                MESSAGE,
                &bytes(SHORT_PKCS1_SHA256)
            ));
        }

        #[test]
        fn every_answer_of_windows_has_a_meaning() {
            use DeviceError::{Cancelled, Failed, KeyGone, NotSetUp};
            use KeyCredentialStatus as Status;
            for (status, create, used) in [
                (Status::Success, Ok(()), Ok(())),
                (Status::UnknownError, Err(Failed(1)), Err(Failed(1))),
                (Status::NotFound, Err(NotSetUp), Err(KeyGone)),
                (Status::UserCanceled, Err(Cancelled), Err(Cancelled)),
                (Status::UserPrefersPassword, Err(Cancelled), Err(Cancelled)),
                (
                    Status::CredentialAlreadyExists,
                    Err(Failed(5)),
                    Err(Failed(5)),
                ),
                (Status::SecurityDeviceLocked, Err(Failed(6)), Err(Failed(6))),
                (KeyCredentialStatus(99), Err(Failed(99)), Err(Failed(99))),
            ] {
                assert_eq!(outcome(Asked::Create, status), create, "{status:?}");
                assert_eq!(outcome(Asked::Use, status), used, "{status:?}");
            }
        }

        #[test]
        fn only_success_confirms_the_hardware() {
            use KeyCredentialAttestationStatus as Status;
            assert_eq!(hardware_of(Status::Success), Hardware::Confirmed);
            for status in [
                Status::UnknownError,
                Status::NotSupported,
                Status::TemporaryFailure,
                KeyCredentialAttestationStatus(99),
            ] {
                assert_eq!(hardware_of(status), Hardware::Unconfirmed);
            }
        }

        #[test]
        fn an_error_that_means_cancelled_is_one() {
            let of = |code| error_of(windows::core::Error::from_hresult(code));
            assert_eq!(of(E_ABORT), DeviceError::Cancelled);
            assert_eq!(
                of(HRESULT::from_win32(ERROR_CANCELLED.0)),
                DeviceError::Cancelled
            );
            assert_eq!(of(HRESULT(-5)), DeviceError::Failed(-5));
        }

        #[test]
        fn a_buffer_is_read_and_wiped() {
            let buffer = CryptographicBuffer::CreateFromByteArray(b"marker").unwrap();
            assert_eq!(taken(&buffer).unwrap().as_slice(), b"marker");
            assert_eq!(taken(&buffer).unwrap().as_slice(), [0; 6]);
            let empty = CryptographicBuffer::CreateFromByteArray(&[]).unwrap();
            assert!(taken(&empty).unwrap().is_empty());
        }

        const LONG: Duration = Duration::from_secs(20);

        /// An operation that answers 7 once the sender says so.
        fn held() -> (mpsc::Sender<()>, IAsyncOperation<i32>) {
            let (go, wait) = mpsc::channel::<()>();
            let work = IAsyncOperation::spawn(move || {
                let _ = wait.recv_timeout(LONG);
                Ok(7)
            });
            (go, work)
        }

        #[test]
        fn an_answer_is_waited_for() {
            let never = Arc::new(Action::default());
            let ready = IAsyncOperation::ready(Ok(3));
            assert_eq!(wait(&ready, &never, None, |_| panic!("late")), Ok(3));
            let (go, work) = held();
            go.send(()).unwrap();
            assert_eq!(wait(&work, &never, None, |_| panic!("late")), Ok(7));
            let failed = IAsyncOperation::<i32>::ready(Err(HRESULT(-5).into()));
            assert_eq!(
                wait(&failed, &never, None, drop),
                Err(DeviceError::Failed(-5))
            );
        }

        #[test]
        fn cancelling_returns_at_once_and_a_late_answer_is_cleared_away() {
            let cancelled = Arc::new(Action::default());
            let (go, work) = held();
            let (late, cleared) = mpsc::channel();
            let from_elsewhere = cancelled.clone();
            let other = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(80));
                from_elsewhere.cancelled.store(true, Ordering::SeqCst);
            });
            // The operation ignores `Cancel`, as Windows' prompt might.
            let answer = wait(&work, &cancelled, None, move |value| {
                late.send(value).unwrap();
            });
            assert_eq!(answer, Err(DeviceError::Cancelled));
            assert!(cleared.try_recv().is_err());
            go.send(()).unwrap();
            assert_eq!(cleared.recv_timeout(LONG), Ok(7));
            other.join().unwrap();
        }

        /// T6: Windows may leave the prompt of a cancelled action standing for a while.
        #[test]
        fn nobody_else_asks_while_a_cancelled_prompt_still_stands() {
            for (limit, forgotten) in [(LONG, false), (Duration::from_millis(1), true)] {
                let mut prompts = Prompts::on_main_thread();
                prompts.stray_limit = limit;
                let hello = prompts.after_click().unwrap();
                let (go, work) = held();
                prompts.cancel();
                let (late, cleared) = mpsc::channel();
                let answer = wait(&work, &hello.action, None, move |value: i32| {
                    late.send(value).unwrap();
                });
                assert_eq!(answer, Err(DeviceError::Cancelled));
                drop(hello);
                std::thread::sleep(Duration::from_millis(20));
                let next = prompts.after_click();
                assert_eq!(next.is_some(), forgotten);
                go.send(()).unwrap();
                assert_eq!(cleared.recv_timeout(LONG), Ok(7));
                // The late answer of the first frees no place that is another's by now.
                assert_eq!(prompts.after_click().is_none(), forgotten);
            }
        }

        #[test]
        fn an_answer_together_with_cancel_is_cleared_away() {
            let cancelled = Arc::new(Action::default());
            cancelled.cancelled.store(true, Ordering::SeqCst);
            let (late, cleared) = mpsc::channel();
            let ready = IAsyncOperation::ready(Ok(3));
            let answer = wait(&ready, &cancelled, None, move |value| {
                late.send(value).unwrap();
            });
            assert_eq!(answer, Err(DeviceError::Cancelled));
            assert_eq!(cleared.try_recv(), Ok(3));
        }

        #[test]
        fn what_asks_nobody_has_a_time_limit() {
            let never = Arc::new(Action::default());
            let (_go, work) = held();
            let answer = wait(&work, &never, Some(Duration::from_millis(60)), drop);
            assert_eq!(answer, Err(DeviceError::Failed(E_ABORT.0)));
        }
    }
}

#[cfg(all(test, windows))]
#[path = "hello_test_keys.rs"]
mod test_keys;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_action_asks_at_a_time() {
        let prompts = Prompts::on_main_thread();
        let first = prompts.after_click().unwrap();
        assert!(prompts.after_click().is_none());
        drop(first);
        assert!(prompts.after_click().is_some());
    }

    #[test]
    fn cancelling_ends_this_action_and_not_the_next() {
        let prompts = Prompts::on_main_thread();
        // Nothing runs: nothing is remembered either.
        prompts.cancel();
        let of_worker = |hello: Hello| {
            std::thread::scope(|scope| scope.spawn(move || hello.may_ask()).join().unwrap())
        };
        let hello = prompts.after_click().unwrap();
        prompts.cancel();
        assert_eq!(of_worker(hello), Err(DeviceError::Cancelled));
        assert_eq!(of_worker(prompts.after_click().unwrap()), Ok(()));
    }

    #[test]
    fn an_action_that_ends_late_frees_no_place_of_the_next() {
        let mut prompts = Prompts::on_main_thread();
        prompts.stray_limit = Duration::ZERO;
        let first = prompts.after_click().unwrap();
        // Still running: no limit counts.
        assert!(prompts.after_click().is_none());
        let asked = first.action.clone();
        drop(first);
        let second = prompts.after_click().unwrap();
        drop(asked);
        assert!(prompts.after_click().is_none());
        drop(second);
        assert!(prompts.after_click().is_some());
    }

    #[test]
    fn the_main_thread_is_refused() {
        let prompts = Prompts::on_main_thread();
        let hello = prompts.after_click().unwrap();
        assert_eq!(hello.may_ask(), Err(DeviceError::Failed(WRONG_THREAD)));
    }
}
