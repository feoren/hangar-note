//! Named moments right before a write or a delete, where a test can look, change a file as another
//! program would, or end the run as a crash would. Outside tests they do nothing.

use std::io;
use std::path::Path;

use super::LockedError;

/// Tests notice a file touched while the ring is lent ([`super::loan`]).
#[cfg(not(test))]
pub(super) const fn lent() -> Lent {
    Lent
}

#[cfg(not(test))]
pub(super) struct Lent;

#[cfg(not(test))]
pub(super) fn touches_disk() {}

#[cfg(not(test))]
pub(super) fn step(_name: &'static str, _path: &Path) -> Result<(), LockedError> {
    Ok(())
}

#[cfg(test)]
pub(crate) use hook::with_hook;
#[cfg(test)]
pub(super) use hook::{lent, step, touches_disk};

/// [`step`] for the parts of a move outside this module, which know only I/O errors.
pub(crate) fn io_step(name: &'static str, path: &Path) -> io::Result<()> {
    step(name, path).map_err(|_| io::Error::other("stopped by a test"))
}

#[cfg(test)]
mod hook {
    use std::cell::RefCell;

    use super::{LockedError, Path};

    type Hook = Box<dyn FnMut(&'static str, &Path) -> Result<(), LockedError>>;

    thread_local! {
        static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    thread_local! {
        static LENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub struct Lent;

    impl Drop for Lent {
        fn drop(&mut self) {
            LENT.set(false);
        }
    }

    pub fn lent() -> Lent {
        LENT.set(true);
        Lent
    }

    pub fn touches_disk() {
        assert!(!LENT.get(), "a file is touched while the ring is lent");
    }

    pub fn step(name: &'static str, path: &Path) -> Result<(), LockedError> {
        touches_disk();
        // Taken out while it runs, so what it does itself has no steps.
        let Some(mut hook) = HOOK.with(|slot| slot.borrow_mut().take()) else {
            return Ok(());
        };
        let result = hook(name, path);
        HOOK.with(|slot| *slot.borrow_mut() = Some(hook));
        result
    }

    /// Runs `work` with `hook` called at every step of this thread. A hook that panics is a
    /// crash: it is gone afterwards.
    pub fn with_hook<T>(
        hook: impl FnMut(&'static str, &Path) -> Result<(), LockedError> + 'static,
        work: impl FnOnce() -> T,
    ) -> T {
        HOOK.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
        let result = work();
        HOOK.with(|slot| *slot.borrow_mut() = None);
        result
    }
}
