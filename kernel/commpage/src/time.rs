//! User-side time as a program sees it: read the commpage, read the counter.
//!
//! These functions follow the commpage protocol (interface facts, see README), over traits so
//! the guest probe runs them against the real mapped page and the real `CNTVCT_EL0`.

use crate::errno::EINVAL;
use crate::layout as l;
use crate::{unsup, Fail, Ret};

/// Reads of the user commpage (on a program: loads from `RW_BASE + off`).
pub trait Commpage {
    fn u8_at(&self, off: usize) -> u8;
    fn u64_at(&self, off: usize) -> u64;
}

/// The virtual counter (on hardware: `isb; mrs CNTVCT_EL0`).
pub trait Counter {
    fn ticks(&mut self) -> u64;
}

/// `mach_absolute_time` through the commpage. With `USER_TIMEBASE_NONE` a program must trap
/// to the kernel; that path is not in this ticket, so it is reported unsupported.
pub fn mach_absolute_time(cp: &impl Commpage, c: &mut impl Counter) -> Ret<u64> {
    if cp.u8_at(l::USER_TIMEBASE.off) == l::USER_TIMEBASE_NONE {
        return Err(unsup("mach_absolute_time_trap"));
    }
    loop {
        let off1 = cp.u64_at(l::TIMEBASE_OFFSET.off);
        let t = c.ticks();
        let off2 = cp.u64_at(l::TIMEBASE_OFFSET.off);
        // The offset changed while reading: retry, as the protocol requires.
        if off1 == off2 {
            return Ok(t.wrapping_add(off1));
        }
    }
}

/// `mach_continuous_time`: the hardware path when `CONT_HWCLOCK` is set, else
/// `CONT_TIMEBASE + mach_absolute_time` re-read until the base is stable.
pub fn mach_continuous_time(cp: &impl Commpage, c: &mut impl Counter) -> Ret<u64> {
    if cp.u8_at(l::CONT_HWCLOCK.off) != 0 {
        return Ok(c.ticks().wrapping_add(cp.u64_at(l::CONT_HW_TIMEBASE.off)));
    }
    loop {
        let b1 = cp.u64_at(l::CONT_TIMEBASE.off);
        let a = mach_absolute_time(cp, c)?;
        let b2 = cp.u64_at(l::CONT_TIMEBASE.off);
        if b1 == b2 {
            return Ok(a.wrapping_add(b1));
        }
    }
}

/// `mach_timebase_info`: nanoseconds = ticks * numer / denom, reduced from the counter rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timebase {
    pub numer: u32,
    pub denom: u32,
}

pub fn timebase(hz: u64) -> Ret<Timebase> {
    if hz == 0 {
        return Err(unsup("clock_timebase"));
    }
    let (mut a, mut b) = (1_000_000_000u64, hz);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    match (u32::try_from(1_000_000_000 / a), u32::try_from(hz / a)) {
        (Ok(numer), Ok(denom)) => Ok(Timebase { numer, denom }),
        _ => Err(unsup("clock_timebase")),
    }
}

/// Result of a monotonicity run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub reads: u64,
    pub first: u64,
    pub last: u64,
    /// Reads whose value was below the previous one.
    pub backwards: u64,
    /// Reads equal to the previous one (allowed; counted for the log).
    pub repeats: u64,
}

/// Read `n` times with `read` and count order violations. Never clamps.
pub fn monotonic(n: u64, mut read: impl FnMut() -> Ret<u64>) -> Ret<Run> {
    if n == 0 {
        return Err(Fail::Errno(EINVAL));
    }
    let first = read()?;
    let (mut prev, mut backwards, mut repeats) = (first, 0, 0);
    for _ in 1..n {
        let t = read()?;
        if t < prev {
            backwards += 1;
        } else if t == prev {
            repeats += 1;
        }
        prev = t;
    }
    Ok(Run {
        reads: n,
        first,
        last: prev,
        backwards,
        repeats,
    })
}
