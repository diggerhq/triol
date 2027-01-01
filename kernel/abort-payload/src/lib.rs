//! L03-1. Chain before B02 fallback. The supervisor consumes Terminate.
#![no_std]

use core::fmt::Write;
use tirol_bsd::{errno, Pid, Request, Trap, TrapFrame, Unsupported};
use tirol_memory::{AddressSpace, PhysMem};

// XNU osfmk/kern/kcdata.h, EXIT_REASON_{PAYLOAD,USER_DESC}_MAX_LEN.
const PAYLOAD_MAX: usize = 2048;
const DESCRIPTION_MAX: usize = 1024; // includes the NUL
const ESRCH: u64 = 3;
const SIGABRT: u8 = 6;
const SIGKILL: u8 = 9;

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Outcome {
    Resume,
    Terminate { signal: u8 },
}

#[derive(Debug)]
struct Args {
    target: Option<i32>,
    namespace: u32,
    code: u64,
    payload: u64,
    size: u32,
    reason: u64,
    flags: u64,
}

fn decode(esr: u64, f: &TrapFrame) -> Option<Args> {
    let Trap::Svc(Request::Unsupported(Unsupported::Bsd(nr))) = tirol_bsd::decode(esr, f) else {
        return None;
    };
    let base = match nr {
        520 => 1,
        521 => 0,
        _ => return None,
    };
    Some(Args {
        target: (base == 1).then(|| f.x(0) as i32),
        namespace: f.x(base) as u32,
        code: f.x(base + 1),
        payload: f.x(base + 2),
        size: f.x(base + 3) as u32,
        reason: f.x(base + 4),
        flags: f.x(base + 5),
    })
}

impl Args {
    // Consume opaque payload in small chunks. A failed copy invalidates
    // the entire description, even if a prefix has already been read.
    fn description<'a>(
        &self,
        buf: &'a mut [u8; DESCRIPTION_MAX],
        mut read: impl FnMut(u64, &mut [u8]) -> Option<()>,
    ) -> Option<&'a [u8]> {
        let len = (self.size as usize).min(PAYLOAD_MAX);
        if len != 0 && self.payload == 0 {
            return None;
        }
        let mut scratch = [0; 128];
        for offset in (0..len).step_by(scratch.len()) {
            let n = (len - offset).min(scratch.len());
            read(self.payload.checked_add(offset as u64)?, &mut scratch[..n])?;
        }
        if self.reason == 0 {
            return None;
        }
        for i in 0..buf.len() {
            read(self.reason.checked_add(i as u64)?, &mut buf[i..=i])?;
            if buf[i] == 0 {
                return Some(&buf[..i]);
            }
        }
        Some(&buf[..DESCRIPTION_MAX - 1])
    }
}

pub struct Context<'a, const P: usize, M> {
    pub caller: Pid,
    pub launch: u32,
    pub space: &'a AddressSpace<P>,
    pub mem: &'a M,
}

/// Reports SIGNAL here exactly once. Only Resume may return to EL0.
/// The live PID lookup is only called for positive, non-self targets.
pub fn route<const P: usize>(
    esr: u64,
    f: &mut TrapFrame,
    cx: Context<'_, P, impl PhysMem>,
    live: impl FnOnce(Pid) -> bool,
    out: &mut impl Write,
) -> Option<Outcome> {
    let a = decode(esr, f)?;
    let launch = cx.launch;
    let signal = if let Some(pid) = a.target {
        if pid != cx.caller.get() {
            if Pid::new(pid).is_some_and(live) {
                let _ = writeln!(out, "T0 UNSUPPORTED {launch} terminate_with_payload_other");
                f.set_err(errno::ENOSYS);
            } else {
                f.set_err(ESRCH);
            }
            return Some(Outcome::Resume);
        }
        SIGKILL
    } else {
        SIGABRT
    };

    let mut buf = [0; DESCRIPTION_MAX];
    let reason = a.description(&mut buf, |addr, dst| {
        cx.space.copy_in(cx.mem, addr, dst).ok()
    });
    if a.namespace == 6 && a.code == 0x7f {
        let _ = writeln!(out, "T0 UNSUPPORTED {launch} dyld_stub");
    }
    let _ = write!(
        out,
        "T0 REASON {launch} {} {} flags={} reason=",
        a.namespace, a.code, a.flags
    );
    if let Some(bytes) = reason {
        let _ = out.write_char('"');
        for &b in bytes {
            for ch in core::ascii::escape_default(b) {
                let _ = out.write_char(char::from(ch));
            }
        }
        let _ = out.write_char('"');
    } else {
        let _ = out.write_str("absent");
    }
    let _ = writeln!(out, "\nT0 SIGNAL {launch} {signal}");
    Some(Outcome::Terminate { signal })
}

#[cfg(test)]
mod tests;
