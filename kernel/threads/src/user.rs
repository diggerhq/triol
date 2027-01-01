//! ulock wait on a word in user memory.
//!
//! The compare must read the word the way any other user access is read: with
//! the task's permissions, through copy-in (A06 `AddressSpace::copy_in`). A
//! word that cannot be read is a fault reported to the caller (Darwin EFAULT),
//! never a block, and it leaves the scheduler untouched.

use crate::sched::{Call, Error, Scheduler};

/// Reads 8-byte user words with user permissions.
pub trait UserWords {
    /// `None` when `va` is not readable by the current task.
    fn load_u64(&self, va: u64) -> Option<u64>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitError {
    /// Not 8-byte aligned; nothing was read.
    Misaligned,
    /// The word is not readable by the task; nothing changed.
    Fault,
    Sched(Error),
}

/// `__ulock_wait` on the 8-byte word at `addr`: block the current thread if
/// the word still equals `expected`, else `Again`. Alignment and the read come
/// before the cancellation point, so a fault never consumes a pending cancel.
pub fn ulock_wait_user<C: Copy, const N: usize>(
    s: &mut Scheduler<C, N>,
    mem: &impl UserWords,
    addr: u64,
    expected: u64,
) -> Result<Call, WaitError> {
    if addr % 8 != 0 {
        return Err(WaitError::Misaligned);
    }
    let now = mem.load_u64(addr).ok_or(WaitError::Fault)?;
    s.ulock_wait(addr, now == expected)
        .map_err(WaitError::Sched)
}
