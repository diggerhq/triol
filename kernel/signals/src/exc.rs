//! Mach exception ports: the thread, task and host tables, triage across them, the
//! `(mach_)exception_raise` request and reply, the `*_set_exception_ports` MIG
//! requests, and the exception-to-signal mapping (xnu `ux_exception`).
//!
//! Port rights are F04's. This module stores an opaque handle `P` per slot; the
//! kernel glue turns message port descriptors into handles and back into names.

use crate::abi::*;
use crate::layout::{get32, put32, put64};
use crate::proc::FaultInfo;

/// One exception slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot<P> {
    pub port: P,
    pub behavior: u32,
    pub flavor: u32,
}

/// One level's table (thread, task or host), indexed by exception type.
#[derive(Debug, Clone, Copy)]
pub struct ExcPorts<P: Copy> {
    slots: [Option<Slot<P>>; EXC_TYPES_COUNT],
}

impl<P: Copy> Default for ExcPorts<P> {
    fn default() -> Self {
        Self {
            slots: [None; EXC_TYPES_COUNT],
        }
    }
}

/// Check `*_set_exception_ports` arguments (xnu `ipc_tt.c`).
pub fn validate(mask: u32, behavior: u32, flavor: u32) -> Result<(), u32> {
    if mask & !EXC_MASK_VALID != 0 {
        return Err(KERN_INVALID_ARGUMENT);
    }
    if !(EXCEPTION_DEFAULT..=EXCEPTION_IDENTITY_PROTECTED)
        .contains(&(behavior & !MACH_EXCEPTION_MASK))
    {
        return Err(KERN_INVALID_ARGUMENT);
    }
    if flavor > FLAVOR_MAX {
        return Err(KERN_INVALID_ARGUMENT);
    }
    Ok(())
}

impl<P: Copy> ExcPorts<P> {
    /// Set every slot in `mask` to `port` (`None` is MACH_PORT_NULL: clear). Returns
    /// the handles it replaced, for the caller to release.
    pub fn set(
        &mut self,
        mask: u32,
        port: Option<P>,
        behavior: u32,
        flavor: u32,
        mut released: impl FnMut(P),
    ) -> Result<(), u32> {
        validate(mask, behavior, flavor)?;
        for exc in 1..EXC_TYPES_COUNT {
            if mask & exc_mask(exc as u32) != 0 {
                let new = port.map(|port| Slot {
                    port,
                    behavior,
                    flavor,
                });
                if let Some(old) = core::mem::replace(&mut self.slots[exc], new) {
                    released(old.port);
                }
            }
        }
        Ok(())
    }

    pub fn get(&self, exc: u32) -> Option<Slot<P>> {
        self.slots.get(exc as usize).copied().flatten()
    }
}

/// Triage levels in the order xnu `exception_triage` tries them.
pub const THREAD: usize = 0;
pub const TASK: usize = 1;
pub const HOST: usize = 2;

/// One exception on its way through the thread, task and host ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Triage {
    pub exc: u32,
    pub code: i64,
    pub subcode: i64,
    level: usize,
}

/// The next thing the kernel does for a [`Triage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<P> {
    /// Send the raise message for `slot` and wait for the reply (EXC_CRASH: do not
    /// wait; the kernel treats it as a notification).
    Raise { level: usize, slot: Slot<P> },
    /// A behavior K03 does not serve (T0 UNSUPPORTED).
    Unsupported(&'static str),
    /// No port handled it: fall back to the BSD signal.
    Unhandled,
}

impl Triage {
    pub fn new(exc: u32, code: i64, subcode: i64) -> Self {
        Self {
            exc,
            code,
            subcode,
            level: THREAD,
        }
    }

    /// The next registered port, thread first.
    pub fn next<P: Copy>(&mut self, levels: [&ExcPorts<P>; 3]) -> Step<P> {
        while self.level <= HOST {
            let level = self.level;
            self.level += 1;
            if let Some(slot) = levels[level].get(self.exc) {
                return match slot.behavior & !MACH_EXCEPTION_MASK {
                    EXCEPTION_DEFAULT | EXCEPTION_IDENTITY_PROTECTED => Step::Raise { level, slot },
                    _ => Step::Unsupported("exc_behavior_state"),
                };
            }
        }
        Step::Unhandled
    }
}

// ------------------------------------------------------------ messages

pub const HEADER_SIZE: usize = 24;
pub const PORT_DESC_SIZE: usize = 12;
pub const RAISE64_SIZE: usize = 84;
pub const RAISE32_SIZE: usize = 76;
pub const REPLY_SIZE: usize = 36;
pub const SET_PORTS_SIZE: usize = 60;
/// Bits of a received raise: complex, remote (reply) send-once, local send.
pub const RAISE_BITS: u32 = MACH_MSGH_BITS_COMPLEX | 0x1100 | MACH_MSG_TYPE_MOVE_SEND_ONCE as u32;
/// Bits of a received MIG reply: remote send-once only.
pub const REPLY_BITS: u32 = MACH_MSG_TYPE_MOVE_SEND_ONCE as u32;

fn header(b: &mut [u8], bits: u32, size: usize, remote: u32, local: u32, id: u32) {
    put32(b, 0, bits);
    put32(b, 4, size as u32);
    put32(b, 8, remote);
    put32(b, 12, local);
    put32(b, 16, 0);
    put32(b, 20, id);
}

fn port_desc(b: &mut [u8], off: usize, name: u32, disposition: u8) {
    put32(b, off, name);
    put32(b, off + 4, 0);
    b[off + 8] = 0;
    b[off + 9] = 0;
    b[off + 10] = disposition;
    b[off + 11] = MACH_MSG_PORT_DESCRIPTOR;
}

/// Names as the exception server sees them after receive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaiseNames {
    pub reply: u32,
    pub local: u32,
    pub thread: u32,
    pub task: u32,
}

/// Encode the raise request as received. `behavior` picks `mach_exception_raise`
/// (64-bit codes) or `exception_raise` (codes truncated to 32 bits). Returns its size.
pub fn encode_raise(
    buf: &mut [u8; RAISE64_SIZE],
    behavior: u32,
    n: RaiseNames,
    t: &Triage,
) -> usize {
    let wide = behavior & MACH_EXCEPTION_CODES != 0;
    let (id, size) = if wide {
        (MIG_MACH_EXCEPTION_RAISE, RAISE64_SIZE)
    } else {
        (MIG_EXCEPTION_RAISE, RAISE32_SIZE)
    };
    *buf = [0; RAISE64_SIZE];
    header(buf, RAISE_BITS, size, n.reply, n.local, id);
    put32(buf, 24, 2);
    port_desc(buf, 28, n.thread, MACH_MSG_TYPE_MOVE_SEND);
    port_desc(buf, 40, n.task, MACH_MSG_TYPE_MOVE_SEND);
    buf[52..60].copy_from_slice(&NDR);
    put32(buf, 60, t.exc);
    put32(buf, 64, 2);
    if wide {
        put64(buf, 68, t.code as u64);
        put64(buf, 76, t.subcode as u64);
    } else {
        put32(buf, 68, t.code as u32);
        put32(buf, 72, t.subcode as u32);
    }
    size
}

/// The RetCode of a raise reply, or `None` when the message is not the reply to `id`
/// (the kernel treats that as a failed handler and moves on).
pub fn parse_reply(b: &[u8], request_id: u32) -> Option<u32> {
    if b.len() < REPLY_SIZE
        || get32(b, 0) & MACH_MSGH_BITS_COMPLEX != 0
        || get32(b, 4) as usize != REPLY_SIZE
        || get32(b, 20) != request_id + MIG_REPLY_DELTA
    {
        return None;
    }
    Some(get32(b, 32))
}

/// Encode a 36-byte MIG reply (header, NDR, RetCode) as the client receives it.
pub fn encode_reply(buf: &mut [u8; REPLY_SIZE], reply_port: u32, request_id: u32, ret: u32) {
    *buf = [0; REPLY_SIZE];
    header(
        buf,
        REPLY_BITS,
        REPLY_SIZE,
        reply_port,
        0,
        request_id + MIG_REPLY_DELTA,
    );
    buf[24..32].copy_from_slice(&NDR);
    put32(buf, 32, ret);
}

/// A decoded `{thread,task,host}_set_exception_ports` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetPorts {
    pub id: u32,
    /// Name of the target (thread, task or host port) the request was sent to.
    pub target: u32,
    pub reply: u32,
    /// The new port's name in the sender's space and its disposition.
    pub port: u32,
    pub disposition: u8,
    pub mask: u32,
    pub behavior: u32,
    pub flavor: u32,
}

/// Decode a set-exception-ports request as sent (before copyin). MIG errors as
/// kern_return_t for the reply.
pub fn parse_set(b: &[u8]) -> Result<SetPorts, u32> {
    if b.len() < SET_PORTS_SIZE {
        return Err(MIG_BAD_ARGUMENTS);
    }
    let id = get32(b, 20);
    if !matches!(
        id,
        MIG_TASK_SET_EXCEPTION_PORTS
            | MIG_THREAD_SET_EXCEPTION_PORTS
            | MIG_HOST_SET_EXCEPTION_PORTS
    ) {
        return Err(MIG_BAD_ID);
    }
    if get32(b, 0) & MACH_MSGH_BITS_COMPLEX == 0
        || get32(b, 4) as usize != SET_PORTS_SIZE
        || get32(b, 24) != 1
        || b[39] != MACH_MSG_PORT_DESCRIPTOR
    {
        return Err(MIG_TYPE_ERROR);
    }
    Ok(SetPorts {
        id,
        target: get32(b, 8),
        reply: get32(b, 12),
        port: get32(b, 28),
        disposition: b[38],
        mask: get32(b, 48),
        behavior: get32(b, 52),
        flavor: get32(b, 56),
    })
}

/// Encode a set-exception-ports request as a client sends it (tests and the guest).
pub fn encode_set(buf: &mut [u8; SET_PORTS_SIZE], r: &SetPorts) {
    *buf = [0; SET_PORTS_SIZE];
    let bits = MACH_MSGH_BITS_COMPLEX
        | ((MACH_MSG_TYPE_MAKE_SEND_ONCE as u32) << 8)
        | MACH_MSG_TYPE_COPY_SEND as u32;
    header(buf, bits, SET_PORTS_SIZE, r.target, r.reply, r.id);
    put32(buf, 24, 1);
    port_desc(buf, 28, r.port, r.disposition);
    buf[40..48].copy_from_slice(&NDR);
    put32(buf, 48, r.mask);
    put32(buf, 52, r.behavior);
    put32(buf, 56, r.flavor);
}

// ------------------------------------------------------------ signals

/// The BSD signal for an exception nobody handled (xnu `ux_exception` plus the arm
/// sendsig si_code choice). `sig == 0`: none.
pub fn to_signal(exc: u32, code: i64, subcode: i64) -> FaultInfo {
    let (sig, si_code) = match exc {
        EXC_BAD_ACCESS if code == i64::from(KERN_INVALID_ADDRESS) => (SIGSEGV, SEGV_MAPERR),
        EXC_BAD_ACCESS => (SIGBUS, BUS_ADRERR),
        EXC_BAD_INSTRUCTION => (SIGILL, ILL_ILLOPC),
        EXC_ARITHMETIC => (SIGFPE, 0),
        EXC_EMULATION => (SIGEMT, 0),
        EXC_BREAKPOINT => (SIGTRAP, TRAP_BRKPT),
        EXC_SOFTWARE => match code {
            EXC_UNIX_BAD_SYSCALL => (SIGSYS, 0),
            EXC_UNIX_BAD_PIPE => (SIGPIPE, 0),
            EXC_UNIX_ABORT => (SIGABRT, 0),
            EXC_SOFT_SIGNAL => ((subcode as u32) & 31, 0),
            _ => (0, 0),
        },
        _ => (0, 0),
    };
    FaultInfo {
        sig,
        si_code,
        addr: subcode as u64,
        exc,
        code,
        subcode,
        ..FaultInfo::default()
    }
}

/// EXC_CRASH `code[0]`: signal, original exception and low code bits.
pub fn crash_code(sig: u32, exc: u32, code: i64) -> i64 {
    i64::from(((sig & 0xff) << 24) | ((exc & 0xf) << 20) | (code as u32 & 0xf_ffff))
}
