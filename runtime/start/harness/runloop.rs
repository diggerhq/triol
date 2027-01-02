//! Task-local guarded ports and one-shot timers. Unix handles synchronous expiry delivery.
use crate::Ports;
use tirol_mach::abi::{KERN_INVALID_NAME, RIGHT_RECEIVE, RIGHT_SEND};
use tirol_machvm::abi::*;

// The caller supplies CNTFRQ_EL0 and an aligned kernel output pair.
#[no_mangle]
pub extern "C" fn c05_timebase(hz: u64, ratio: &mut [u32; 2]) -> u32 {
    let Ok(scale) = tirol_commpage::time::timebase(hz) else {
        return KERN_FAILURE;
    };
    *ratio = [scale.numer, scale.denom];
    KERN_SUCCESS
}

#[derive(Clone, Copy)]
pub enum Kind {
    Timer(Timer),
    Guarded(u64),
}

#[derive(Clone, Copy, Default)]
pub struct Timer {
    armed: Option<u64>,
    pending: Option<u64>,
    sequence: u32,
}

#[cfg(all(test, not(target_arch = "aarch64")))]
pub(crate) fn ticks() -> u64 {
    panic!("EL1 time is unavailable in host tests")
}

#[cfg(any(not(test), target_arch = "aarch64"))]
pub(crate) fn ticks() -> u64 {
    let now;
    // SAFETY: EL1 reads the same virtual counter used for guest absolute time.
    unsafe {
        core::arch::asm!("isb", "mrs {}, cntvct_el0", out(reg) now, options(nostack, nomem));
    }
    now
}

impl Timer {
    // Materialize an elapsed deadline before cancel or rearm. The single
    // notification slot coalesces expirations until a successful copyout.
    fn advance(&mut self, now: u64) {
        if self.armed.is_some_and(|d| d <= now) {
            self.pending = self.pending.or(self.armed.take());
        }
    }
}

pub type Names = [Option<(u32, Kind)>; tirol_mach::MAX_NAMES];

impl Ports {
    pub fn destroy_local(&mut self, task: tirol_mach::TaskId, name: u32) -> u32 {
        self.remove_local(name, |ipc| ipc.destroy_name(task, name))
    }

    #[cfg(feature = "single-child")]
    pub fn drop_receive(&mut self, task: tirol_mach::TaskId, name: u32) -> u32 {
        // Preserve outstanding send references as dead names on mod_refs.
        self.remove_local(name, |ipc| ipc.mod_refs(task, name, RIGHT_RECEIVE, -1))
    }

    fn remove_local(&mut self, name: u32, remove: impl FnOnce(&mut tirol_mach::Ipc) -> u32) -> u32 {
        let slot = self
            .runloop
            .iter_mut()
            .find(|s| matches!(s, Some((n, _)) if *n == name));
        if matches!(slot, Some(Some((_, Kind::Guarded(_))))) {
            return KERN_INVALID_RIGHT;
        }
        let status = remove(&mut self.ipc);
        if status == KERN_SUCCESS {
            if let Some(s) = slot {
                *s = None;
            }
        }
        status
    }
}

// The C bridge validates the output range and copies the packed options
// into an aligned kernel buffer before any right can be allocated.
#[no_mangle]
pub extern "C" fn c05_runloop(
    ports: &mut Ports,
    nr: i64,
    args: &[u64; 4],
    opts: &[u32; 6],
    result: &mut u32,
    cancelled: &mut u64,
) -> u32 {
    let Some((_, _, task)) = ports.thread else {
        return KERN_INVALID_ARGUMENT;
    };
    let ipc = &mut ports.ipc;
    let first = args[0] as u32;
    if matches!(nr, -24 | -25) && ipc.task_of_name(task, first) != Some(task) {
        return KERN_INVALID_ARGUMENT;
    }
    if matches!(nr, -91 | -24) {
        const LIMIT: u32 = 2;
        const GUARDED_SEND: u32 = 0x01 | 0x10 | 0x20;
        let timer = nr == -91;
        if !timer && opts[0] & !LIMIT != GUARDED_SEND {
            return KERN_NOT_SUPPORTED;
        }
        let Some(slot) = ports.runloop.iter_mut().find(|s| s.is_none()) else {
            return if timer { 0 } else { KERN_NO_SPACE };
        };
        let Some(name) = ipc.alloc_receive(task) else {
            return if timer { 0 } else { KERN_NO_SPACE };
        };
        if timer {
            *slot = Some((name, Kind::Timer(Timer::default())));
            return name;
        }
        let mut status = ipc.make_send_local(task, name);
        if status == KERN_SUCCESS && opts[0] & LIMIT != 0 {
            status = ipc.set_queue_limit(task, name, opts[1]);
        }
        if status != KERN_SUCCESS {
            ipc.destroy_name(task, name);
            return status;
        }
        *slot = Some((name, Kind::Guarded(args[2])));
        *result = name;
        return KERN_SUCCESS;
    }

    let name = if nr == -25 { args[1] as u32 } else { first };
    let Some(slot) = ports
        .runloop
        .iter_mut()
        .find(|s| matches!(s, Some((n, _)) if *n == name))
    else {
        return KERN_INVALID_NAME;
    };
    if let Some((_, Kind::Timer(timer))) = slot {
        match nr {
            -93 => {
                timer.advance(ticks());
                timer.armed = Some(args[1]);
                return KERN_SUCCESS;
            }
            -94 => {
                timer.advance(ticks());
                *cancelled = timer.armed.take().unwrap_or(0);
                return KERN_SUCCESS;
            }
            -95 => return KERN_NOT_SUPPORTED,
            _ => {}
        }
    }
    let status = match (nr, *slot) {
        (-25, Some((_, Kind::Guarded(guard)))) => {
            if args[3] != guard {
                return KERN_INVALID_ARGUMENT;
            }
            let delta = args[2] as i32;
            if !matches!(delta, -1 | 0) {
                return KERN_NOT_SUPPORTED;
            }
            if delta != 0 {
                let r = ipc.mod_refs(task, name, RIGHT_SEND, delta);
                if r != KERN_SUCCESS {
                    return r;
                }
            }
            ipc.mod_refs(task, name, RIGHT_RECEIVE, -1)
        }
        (-92, Some((_, Kind::Timer(_)))) => ipc.destroy_name(task, name),
        _ => return KERN_INVALID_RIGHT,
    };
    if status == KERN_SUCCESS {
        *slot = None;
    }
    status
}

// Only timer notifications can wake this single-threaded profile.
// Refuse unrelated queued traffic without consuming it.
#[no_mangle]
pub extern "C" fn c05_receive(ports: &mut Ports, args: &[u64; 7], hz: u64) -> u32 {
    use tirol_mach::abi::{
        RCV_INVALID_NAME, RCV_MSG, RCV_TIMED_OUT, RCV_TIMEOUT, SEND_INVALID_HEADER,
    };
    const POLL: u32 = RCV_MSG | RCV_TIMEOUT;
    const CF_WAIT: u32 = RCV_MSG | 0x0700_0804;
    const CF_POLL: u32 = CF_WAIT | RCV_TIMEOUT;
    let options = args[1] as u32;
    let wait = options == CF_WAIT;
    if !matches!(options, POLL | CF_POLL | CF_WAIT)
        || args[2] as u32 != 0
        || (!wait && args[5] as u32 != 0)
        || args[6] as u32 != 0
    {
        return SEND_INVALID_HEADER;
    }
    let Some((_, _, task)) = ports.thread else {
        return RCV_INVALID_NAME;
    };
    let name = args[4] as u32;
    let mut members = [0; tirol_mach::MAX_NAMES];
    let count = match ports.ipc.set_members(task, name, &mut members) {
        Ok(n) => n,
        Err(_) => {
            members[0] = name;
            1
        }
    };
    let members = &members[..count];
    for &member in members {
        match ports.ipc.queued(task, member) {
            Some(0) => {}
            Some(_) => return SEND_INVALID_HEADER,
            None => return RCV_INVALID_NAME,
        }
    }
    let now = ticks();
    let candidate = try_timer(&mut ports.runloop, members, now);
    let Some((deadline, port, timer)) = candidate else {
        return if wait {
            SEND_INVALID_HEADER
        } else {
            RCV_TIMED_OUT
        };
    };
    if deadline > now {
        if !wait {
            return RCV_TIMED_OUT;
        }
        // Bound synchronous EL1 work. Never turn an unsupported wait into
        // a timeout, or report an expiration before the counter reaches it.
        if deadline - now > hz {
            return SEND_INVALID_HEADER;
        }
        while ticks() < deadline {
            core::hint::spin_loop();
        }
        timer.advance(ticks());
    }
    timer.deliver(
        port,
        args[0],
        args[3] as u32,
        if options == POLL { 8 } else { 68 },
    )
}

pub(super) fn try_timer<'a>(
    names: &'a mut Names,
    members: &[u32],
    now: u64,
) -> Option<(u64, u32, &'a mut Timer)> {
    names
        .iter_mut()
        .flatten()
        .filter_map(|(port, kind)| {
            let Kind::Timer(timer) = kind else {
                return None;
            };
            if !members.contains(port) {
                return None;
            }
            timer.advance(now);
            Some((timer.pending.or(timer.armed)?, *port, timer))
        })
        .min_by_key(|x| x.0)
}

impl Timer {
    #[cfg(feature = "child-kqueue")]
    pub(super) fn deadline(&self) -> Option<u64> {
        self.pending.or(self.armed)
    }

    pub(super) fn deliver(&mut self, port: u32, dst: u64, capacity: u32, trailer: u32) -> u32 {
        use tirol_mach::abi::{PORT_SEND, RCV_INVALID_DATA, RCV_TOO_LARGE};
        let size = 48 + trailer;
        if capacity < size {
            return RCV_TOO_LARGE;
        }
        // mk_timer_expire_msg_t is sent by the kernel.
        let mut msg = [0u32; 29];
        msg[0] = u32::from(PORT_SEND) << 8;
        msg[1] = 48;
        msg[3] = port;
        msg[13] = trailer;
        if trailer >= 52 {
            msg[14] = self.sequence;
            // KERNEL_SECURITY_TOKEN {0, 1}, KERNEL_AUDIT_TOKEN all zero.
            msg[16] = 1;
        }
        extern "C" {
            fn c05_copyout(dst: u64, src: *const u8, len: usize) -> u32;
        }
        // SAFETY: size is 56, 100 or 116 bytes, within msg. C validates the entire
        // guest range before copying synchronously and retains no reference.
        if unsafe { c05_copyout(dst, msg.as_ptr().cast(), size as usize) } != 0 {
            return RCV_INVALID_DATA;
        }
        self.pending = None;
        self.sequence = self.sequence.wrapping_add(1);
        KERN_SUCCESS
    }
}
