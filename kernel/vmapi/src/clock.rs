//! Time from the guest's generic timer: `mach_absolute_time`, the timebase, and
//! `gettimeofday`. The timebase is derived from the measured counter frequency, never
//! copied from a Mac.

use crate::errno::{EFAULT, EINVAL};
use crate::{unsup, Fail, Ret};
use tirol_memory::{AddressSpace, PhysMem};

/// A free-running counter (on hardware: `CNTVCT_EL0`).
pub trait Counter {
    fn ticks(&mut self) -> u64;
}

/// `mach_timebase_info`: nanoseconds = ticks * numer / denom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timebase {
    pub numer: u32,
    pub denom: u32,
}

const NS_PER_S: u64 = 1_000_000_000;

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Reduced timebase for a counter of `hz`.
pub fn timebase(hz: u64) -> Ret<Timebase> {
    if hz == 0 {
        return Err(unsup("clock_timebase"));
    }
    let g = gcd(NS_PER_S, hz);
    let (n, d) = (NS_PER_S / g, hz / g);
    match (u32::try_from(n), u32::try_from(d)) {
        (Ok(numer), Ok(denom)) => Ok(Timebase { numer, denom }),
        _ => Err(unsup("clock_timebase")),
    }
}

/// Wall time anchor: Unix seconds read from an RTC at counter value `at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallAnchor {
    pub unix_secs: u64,
    pub at: u64,
}

/// Monotonic clock over a counter. A counter that goes backwards is reported, never clamped.
pub struct Clock<C> {
    counter: C,
    hz: u64,
    tb: Timebase,
    last: u64,
    wall: Option<WallAnchor>,
}

/// Darwin `struct timeval` for 64-bit processes: 8-byte seconds, 4-byte microseconds, 4 pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeval {
    pub sec: i64,
    pub usec: i32,
}

impl Timeval {
    pub fn to_bytes(self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[..8].copy_from_slice(&self.sec.to_le_bytes());
        b[8..12].copy_from_slice(&self.usec.to_le_bytes());
        b
    }
}

impl<C: Counter> Clock<C> {
    pub fn new(counter: C, hz: u64, wall: Option<WallAnchor>) -> Ret<Self> {
        let tb = timebase(hz)?;
        Ok(Clock {
            counter,
            hz,
            tb,
            last: 0,
            wall,
        })
    }
    pub fn timebase(&self) -> Timebase {
        self.tb
    }
    pub fn frequency(&self) -> u64 {
        self.hz
    }

    /// `mach_absolute_time`: raw counter ticks, checked monotonic.
    pub fn absolute(&mut self) -> Ret<u64> {
        let t = self.counter.ticks();
        if t < self.last {
            return Err(Fail::Unsupported {
                what: "clock_not_monotonic",
                errno: EINVAL,
            });
        }
        self.last = t;
        Ok(t)
    }

    /// Nanoseconds for a tick count (no overflow: u128 intermediate).
    pub fn ticks_to_ns(&self, ticks: u64) -> u64 {
        let ns = ticks as u128 * self.tb.numer as u128 / self.tb.denom as u128;
        ns.min(u64::MAX as u128) as u64
    }

    /// Wall time at tick `t`. Without an RTC anchor this is unsupported, never invented.
    pub fn wall_at(&self, t: u64) -> Ret<Timeval> {
        let a = self.wall.ok_or(unsup("clock_wall"))?;
        let d = t.checked_sub(a.at).ok_or(Fail::Unsupported {
            what: "clock_not_monotonic",
            errno: EINVAL,
        })?;
        let secs = a.unix_secs + d / self.hz;
        let usec = ((d % self.hz) as u128 * 1_000_000 / self.hz as u128) as i32;
        // The reference narrows tv_sec through a 32-bit unsigned value for this call.
        Ok(Timeval {
            sec: secs as u32 as i64,
            usec,
        })
    }

    /// Darwin `gettimeofday(tp, tzp, mach_absolute_time_ptr)`: each non-null pointer is
    /// written; the timezone is zeros. A bad pointer is `EFAULT`.
    pub fn sys_gettimeofday<const P: usize>(
        &mut self,
        space: &AddressSpace<P>,
        mem: &mut impl PhysMem,
        tp: u64,
        tzp: u64,
        mtp: u64,
    ) -> Ret<()> {
        let t = self.absolute()?;
        if tp != 0 {
            let tv = self.wall_at(t)?;
            space
                .copy_out(mem, tp, &tv.to_bytes())
                .map_err(|_| Fail::Errno(EFAULT))?;
        }
        if tzp != 0 {
            space
                .copy_out(mem, tzp, &[0u8; 8])
                .map_err(|_| Fail::Errno(EFAULT))?;
        }
        if mtp != 0 {
            space
                .copy_out(mem, mtp, &t.to_le_bytes())
                .map_err(|_| Fail::Errno(EFAULT))?;
        }
        Ok(())
    }
}
