//! Whether a window that exists once is being built right now. Tauri checks a window's label
//! before it builds and registers it only after, so two threads asking at once would both build.
//!
//! Deliberately no lock held while building: a thread that held it would wait for the main thread
//! to build, which may wait for the lock.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Default)]
pub struct BuildFlag(AtomicBool);

/// The one build going on; dropping it, also after a failure, allows the next.
#[derive(Debug)]
#[must_use]
pub struct Building<'a>(&'a AtomicBool);

impl BuildFlag {
    /// `None` while another build goes on; never waits.
    pub fn begin(&self) -> Option<Building<'_>> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            .then(|| Building(&self.0))
    }
}

impl Drop for Building<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_build_is_refused_until_the_first_is_over() {
        let flag = BuildFlag::default();
        let first = flag.begin();
        assert!(first.is_some());
        assert!(flag.begin().is_none());
        std::thread::scope(|scope| {
            scope.spawn(|| assert!(flag.begin().is_none()));
        });
        // The refused tries freed nothing.
        assert!(flag.begin().is_none());
        drop(first);
        assert!(flag.begin().is_some());
    }

    #[test]
    fn a_failed_build_allows_the_next() {
        let flag = BuildFlag::default();
        let build = || -> Result<(), ()> {
            let _building = flag.begin().ok_or(())?;
            Err(())
        };
        assert!(build().is_err());
        assert!(flag.begin().is_some());
    }
}
