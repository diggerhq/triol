//! Tirol K04-1: route `kevent64` (369), `kevent_qos` (374) and `kevent_id`
//! (375) from the BSD trap layer (B02, `kernel/bsd`) to K04's call layer
//! (`kernel/kevent-ext`, `calls::syscall` / `calls::resume`).
//!
//! The router sits in front of B02: it decodes the trap with B02's own
//! [`tirol_bsd::decode`] (ESR class and `svc #0x80` immediate, x16 strict,
//! Mach and machdep ranges excluded) and claims only the three BSD numbers
//! B02 reports as `Unsupported::Bsd(369|374|375)`. Everything else returns
//! `None`, so the trap layer chains:
//!
//! ```text
//! match tirol_kevent_syscalls::route(esr, frame, ctx) {
//!     Some(Outcome::Resume) => resume the thread,
//!     Some(Outcome::Block(p)) => park the thread on p.id(), later resume(frame, p, ctx),
//!     None => tirol_bsd::handle_svc(..),
//! }
//! ```
//!
//! Each number has its own argument decoder ([`decode`]); the typed
//! arguments are handed to K04 in K04's register order. Results follow B02's
//! convention (carry clear + x0, or carry set + positive errno; x1 = 0).
//!
//! `no_std`, no unsafe code, no allocation.
#![no_std]
#![forbid(unsafe_code)]

use tirol_bsd::{Request, Trap, TrapFrame, Unsupported};
use tirol_kevent_ext::abi;
use tirol_kevent_ext::calls::{self, Pending, Sys, UserMem};
use tirol_kevent_ext::engine::{Engine, Files, Ports, WaitId, Wake};

/// BSD numbers this crate owns.
pub const OWNED: [u64; 3] = [abi::SYS_KEVENT64, abi::SYS_KEVENT_QOS, abi::SYS_KEVENT_ID];

/// Whether `nr` (a whole x16 value) is one of the routed calls.
pub fn owns(nr: u64) -> bool {
    OWNED.contains(&nr)
}

/// What the trap layer does next with the calling thread.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The frame holds the result (B02 convention); return to EL0.
    Resume,
    /// Park the calling thread until the engine reports `Wake::Wait(p.id())`
    /// (or spuriously), then call [`resume`] with the same frame. The frame
    /// is untouched.
    Block(Parked),
}

/// A blocked kevent call. Opaque apart from the wait it is parked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parked {
    nr: u64,
    pending: Pending,
}

impl Parked {
    /// The engine wait the thread sleeps on.
    pub fn id(&self) -> WaitId {
        self.pending.id
    }
    /// The BSD number of the blocked call.
    pub fn nr(&self) -> u64 {
        self.nr
    }
}

/// What a kevent call needs from the kernel besides the frame.
pub struct Ctx<'a, const Q: usize, const K: usize, const W: usize> {
    pub eng: &'a mut Engine<Q, K, W>,
    pub files: &'a dyn Files,
    pub ports: &'a mut dyn Ports,
    pub mem: &'a mut dyn UserMem,
    /// Monotonic time in ns.
    pub now: u64,
    pub wake: &'a mut dyn FnMut(Wake),
}

/// Per-number argument decoding. Each reads x0..x7 as the C prototype
/// declares them (`int` = low 32 bits, as XNU's argument structs do).
pub mod decode {
    use tirol_bsd::TrapFrame;

    /// `int kevent64(int kq, const struct kevent64_s *changelist, int nchanges,
    /// struct kevent64_s *eventlist, int nevents, unsigned int flags,
    /// const struct timespec *timeout)`
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Kevent64 {
        pub kq: i32,
        pub changelist: u64,
        pub nchanges: i32,
        pub eventlist: u64,
        pub nevents: i32,
        pub flags: u32,
        pub timeout: u64,
    }

    /// `int kevent_qos(int kq, const struct kevent_qos_s *changelist, int nchanges,
    /// struct kevent_qos_s *eventlist, int nevents, void *data_out,
    /// size_t *data_available, unsigned int flags)`.
    /// `kevent_id` has the same shape with `uint64_t id` in place of `kq`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct KeventQos {
        /// `kq` (374, sign-extended from 32 bits) or the workloop id (375).
        pub target: u64,
        pub changelist: u64,
        pub nchanges: i32,
        pub eventlist: u64,
        pub nevents: i32,
        pub data_out: u64,
        pub data_available: u64,
        pub flags: u32,
    }

    fn int(f: &TrapFrame, n: usize) -> i32 {
        f.x(n) as u32 as i32
    }

    pub fn kevent64(f: &TrapFrame) -> Kevent64 {
        Kevent64 {
            kq: int(f, 0),
            changelist: f.x(1),
            nchanges: int(f, 2),
            eventlist: f.x(3),
            nevents: int(f, 4),
            flags: f.x(5) as u32,
            timeout: f.x(6),
        }
    }

    fn qos_shape(f: &TrapFrame, target: u64) -> KeventQos {
        KeventQos {
            target,
            changelist: f.x(1),
            nchanges: int(f, 2),
            eventlist: f.x(3),
            nevents: int(f, 4),
            data_out: f.x(5),
            data_available: f.x(6),
            flags: f.x(7) as u32,
        }
    }

    pub fn kevent_qos(f: &TrapFrame) -> KeventQos {
        qos_shape(f, int(f, 0) as i64 as u64)
    }

    pub fn kevent_id(f: &TrapFrame) -> KeventQos {
        qos_shape(f, f.x(0))
    }

    /// K04's register order for `calls::syscall`.
    pub fn regs64(a: Kevent64) -> [u64; 8] {
        [
            a.kq as i64 as u64,
            a.changelist,
            a.nchanges as i64 as u64,
            a.eventlist,
            a.nevents as i64 as u64,
            u64::from(a.flags),
            a.timeout,
            0,
        ]
    }

    pub fn regs_qos(a: KeventQos) -> [u64; 8] {
        [
            a.target,
            a.changelist,
            a.nchanges as i64 as u64,
            a.eventlist,
            a.nevents as i64 as u64,
            a.data_out,
            a.data_available,
            u64::from(a.flags),
        ]
    }
}

/// The routed call: which K04 number to invoke with which registers.
fn decode_owned(nr: u64, f: &TrapFrame) -> (u64, [u64; 8]) {
    match nr {
        abi::SYS_KEVENT64 => (nr, decode::regs64(decode::kevent64(f))),
        #[cfg(feature = "neg-374-as-369")]
        abi::SYS_KEVENT_QOS => (abi::SYS_KEVENT64, decode::regs64(decode::kevent64(f))),
        #[cfg(not(feature = "neg-374-as-369"))]
        abi::SYS_KEVENT_QOS => (nr, decode::regs_qos(decode::kevent_qos(f))),
        _ => (nr, decode::regs_qos(decode::kevent_id(f))),
    }
}

fn apply(f: &mut TrapFrame, nr: u64, r: Sys) -> Outcome {
    match r {
        Sys::Ret(Ok(v)) => {
            f.set_ok(v);
            Outcome::Resume
        }
        Sys::Ret(Err(e)) => {
            f.set_err(e as u64);
            Outcome::Resume
        }
        Sys::Block(pending) => Outcome::Block(Parked { nr, pending }),
    }
}

/// The owned BSD number of this trap, if any (B02's decoder decides what is
/// an SVC, which immediate, and what is BSD rather than Mach or machdep).
pub fn claim(esr: u64, f: &TrapFrame) -> Option<u64> {
    match tirol_bsd::decode(esr, f) {
        Trap::Svc(Request::Unsupported(Unsupported::Bsd(nr))) if owns(nr) => Some(nr),
        _ => None,
    }
}

/// Serve one trap if it is kevent64, kevent_qos or kevent_id; `None` (frame
/// untouched, nothing called) otherwise.
pub fn route<const Q: usize, const K: usize, const W: usize>(
    esr: u64,
    f: &mut TrapFrame,
    cx: Ctx<'_, Q, K, W>,
) -> Option<Outcome> {
    let nr = claim(esr, f)?;
    let (knr, a) = decode_owned(nr, f);
    let r = calls::syscall(cx.eng, cx.files, cx.ports, cx.mem, knr, a, cx.now, cx.wake)?;
    Some(apply(f, nr, r))
}

/// Continue a parked call after its wake (spurious wakes are fine: the
/// engine blocks again). The engine re-collects events and copies the event
/// list out again; the result lands in `f`.
pub fn resume<const Q: usize, const K: usize, const W: usize>(
    f: &mut TrapFrame,
    p: Parked,
    cx: Ctx<'_, Q, K, W>,
) -> Outcome {
    #[cfg(feature = "neg-stale-resume")]
    {
        // Planted bug: report the call as done with nothing collected.
        let _ = cx;
        return apply(f, p.nr, Sys::Ret(Ok(0)));
    }
    #[cfg(not(feature = "neg-stale-resume"))]
    {
        let _ = cx.wake;
        let r = calls::resume(cx.eng, cx.files, cx.ports, cx.mem, p.pending, cx.now);
        apply(f, p.nr, r)
    }
}
