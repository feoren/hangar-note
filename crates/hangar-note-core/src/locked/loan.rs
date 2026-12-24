//! The key ring, lent for a moment. A move takes as long as the disk does, so it never gets the ring
//! itself: neither the lock state's mutex nor a copy of the ring may be held over a disk access,
//! and a lock of the notes in the middle has to count.

use hangar_team_crypto::notes::KeyRing;

use super::state::Refused;
use super::{steps, LockedError};

/// Lends the ring of one unlock. The app checks the session each time
/// ([`super::LockState::keys`]) and calls `work` with the state's mutex held, once.
pub trait RingAccess {
    fn lend(&self, work: &mut dyn FnMut(&KeyRing)) -> Result<(), Refused>;
}

/// Runs `work` with the ring: in memory only, no file is touched in there.
pub(super) fn with_ring<T>(
    keys: &dyn RingAccess,
    work: impl FnOnce(&KeyRing) -> T,
) -> Result<T, LockedError> {
    let mut work = Some(work);
    let mut made = None;
    keys.lend(&mut |ring| {
        if let Some(work) = work.take() {
            let _lent = steps::lent();
            made = Some(work(ring));
        }
    })?;
    made.ok_or(LockedError::Refused(Refused::Locked))
}

/// For a caller that has the ring in its hand and holds no mutex for it.
pub(super) struct InHand<'a>(pub(super) &'a KeyRing);

impl RingAccess for InHand<'_> {
    fn lend(&self, work: &mut dyn FnMut(&KeyRing)) -> Result<(), Refused> {
        work(self.0);
        Ok(())
    }
}

#[cfg(test)]
impl RingAccess for KeyRing {
    fn lend(&self, work: &mut dyn FnMut(&KeyRing)) -> Result<(), Refused> {
        work(self);
        Ok(())
    }
}

/// Lends the ring `left` times, as if the notes were locked after that.
#[cfg(test)]
pub(super) struct Fleeting<'a> {
    pub(super) ring: &'a KeyRing,
    pub(super) left: std::cell::Cell<usize>,
}

#[cfg(test)]
impl RingAccess for Fleeting<'_> {
    fn lend(&self, work: &mut dyn FnMut(&KeyRing)) -> Result<(), Refused> {
        let left = self.left.get().checked_sub(1).ok_or(Refused::Late)?;
        self.left.set(left);
        work(self.ring);
        Ok(())
    }
}
