//! Port lifetime for a single-task run loop. No timer delivery or worker thread.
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
    IdleTimer,
    Guarded(u64),
}

pub type Names = [Option<(u32, Kind)>; tirol_mach::MAX_NAMES];

impl Ports {
    pub fn destroy_local(&mut self, task: tirol_mach::TaskId, name: u32) -> u32 {
        let slot = self
            .runloop
            .iter_mut()
            .find(|s| matches!(s, Some((n, _)) if *n == name));
        if matches!(slot, Some(Some((_, Kind::Guarded(_))))) {
            return KERN_INVALID_RIGHT;
        }
        let status = self.ipc.destroy_name(task, name);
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
            *slot = Some((name, Kind::IdleTimer));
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
        (-92, Some((_, Kind::IdleTimer))) => ipc.destroy_name(task, name),
        (-94, Some((_, Kind::IdleTimer))) => return KERN_SUCCESS,
        (-93 | -95, Some((_, Kind::IdleTimer))) => return KERN_NOT_SUPPORTED,
        _ => return KERN_INVALID_RIGHT,
    };
    if status == KERN_SUCCESS {
        *slot = None;
    }
    status
}

/// A zero-time receive needs no user copy when the queue is empty. Refuse
/// queued traffic without dequeuing it until trailer copyout is supported.
#[no_mangle]
pub extern "C" fn c05_receive_poll(ports: &Ports, args: &[u64; 7]) -> u32 {
    use tirol_mach::abi::{
        RCV_INVALID_NAME, RCV_MSG, RCV_TIMED_OUT, RCV_TIMEOUT, SEND_INVALID_HEADER,
    };
    const POLL: u32 = RCV_MSG | RCV_TIMEOUT;
    // Observed CFRunLoop options include LARGE, VOUCHER and a trailer request.
    const CF_POLL: u32 = POLL | 0x0700_0804;
    if !matches!(args[1] as u32, POLL | CF_POLL)
        || args[2] as u32 != 0
        || args[5] as u32 != 0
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
    for &member in &members[..count] {
        match ports.ipc.queued(task, member) {
            Some(0) => {}
            Some(_) => return SEND_INVALID_HEADER,
            None => return RCV_INVALID_NAME,
        }
    }
    RCV_TIMED_OUT
}
