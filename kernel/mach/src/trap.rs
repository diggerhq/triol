//! Mach trap entry: x16 = -index (sign-extended), arguments in x0.., result in x0, no
//! carry flag (A02 `mach.nr.sign`, `mach.ret`). 32-bit arguments use the low 32 bits.
//!
//! On one vCPU there is no scheduler yet, so a `mach_msg` that must wait returns
//! [`Trap::Block`]; the kernel parks the task, asks [`Ipc::ready`] which parked tasks can
//! run, and calls [`Ipc::resume`], which completes the call or times it out.

use crate::abi::*;
use crate::ipc::{Ipc, MsgErr, TaskId, Waiter};
use crate::msg::{check_send_size, parse_send, MAX_SEND};
use crate::Unsup;
use tirol_memory::{AddressSpace, PhysMem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trap {
    /// Set x0 to this value and resume.
    Return(u64),
    /// Park the task; nothing was returned yet.
    Block,
    /// Outside v0; nothing changed. The kernel emits `T0 UNSUPPORTED`.
    Unsupported(Unsup),
}

const KNOWN_OPTIONS: u32 = SEND_MSG | RCV_MSG | SEND_TIMEOUT | RCV_TIMEOUT;

impl Ipc {
    /// Handle one Mach trap for task `t` whose memory is `space`/`mem`. `now` is in ms.
    pub fn trap<const P: usize>(
        &mut self,
        t: TaskId,
        space: &AddressSpace<P>,
        mem: &mut impl PhysMem,
        x16: u64,
        a: &[u64; 8],
        now: u64,
    ) -> Trap {
        let n = x16 as i64;
        if !(-(i32::MAX as i64)..0).contains(&n) {
            return Trap::Unsupported(Unsup::Selector);
        }
        let w = |i: usize| a[i] as u32;
        let ret = |v: u32| Trap::Return(u64::from(v));
        match (-n) as u32 {
            TRAP_REPLY_PORT => ret(self.alloc_receive(t).unwrap_or(PORT_NULL)),
            TRAP_TASK_SELF => ret(self.task_self(t).unwrap_or(PORT_NULL)),
            TRAP_PORT_DEALLOCATE => match self.target(t, w(0)) {
                Ok(()) => ret(self.deallocate(t, w(1))),
                Err(e) => ret(e),
            },
            TRAP_PORT_MOD_REFS => match self.target(t, w(0)) {
                Ok(()) => ret(self.mod_refs(t, w(1), w(2), w(3) as i32)),
                Err(e) => ret(e),
            },
            TRAP_MACH_MSG => self.mach_msg(t, space, mem, a, now, None),
            other => Trap::Unsupported(Unsup::Trap(other)),
        }
    }

    /// kernelrpc traps act only on the caller's own space (the target must name a send
    /// right to the caller's task port), else MACH_SEND_INVALID_DEST as in XNU.
    fn target(&self, t: TaskId, name: u32) -> Result<(), u32> {
        match self.task_of_name(t, name) {
            Some(x) if x == t => Ok(()),
            _ => Err(SEND_INVALID_DEST),
        }
    }

    fn mach_msg<const P: usize>(
        &mut self,
        t: TaskId,
        space: &AddressSpace<P>,
        mem: &mut impl PhysMem,
        a: &[u64; 8],
        now: u64,
        deadline: Option<Option<u64>>,
    ) -> Trap {
        let (msg, opt, send_size, rcv_size, rcv_name, timeout) = (
            a[0],
            a[1] as u32,
            a[2] as u32,
            a[3] as u32,
            a[4] as u32,
            a[5] as u32,
        );
        if opt & !KNOWN_OPTIONS != 0 {
            return Trap::Unsupported(Unsup::MsgOption);
        }
        let ret = |v: u32| Trap::Return(u64::from(v));
        // A resumed call keeps its original deadline; a fresh one computes it.
        let limit = |flag: u32| match deadline {
            Some(d) => d,
            None if opt & flag != 0 => Some(now.saturating_add(u64::from(timeout))),
            None => None,
        };
        if opt & SEND_MSG != 0 {
            let size = match check_send_size(send_size) {
                Ok(s) => s,
                Err(e) => return ret(e),
            };
            let mut buf = [0u8; MAX_SEND];
            if space.copy_in(mem, msg, &mut buf[..size]).is_err() {
                return ret(SEND_INVALID_DATA);
            }
            let m = match parse_send(&buf[..size]) {
                Ok(m) => m,
                Err(MsgErr::Unsupported(u)) => return Trap::Unsupported(u),
                Err(MsgErr::Ret(e)) => return ret(e),
                Err(MsgErr::Wait(_)) => unreachable!("parse_send never waits"),
            };
            match self.send(t, &m) {
                Ok(()) => {}
                Err(MsgErr::Ret(e)) => return ret(e),
                Err(MsgErr::Unsupported(u)) => return Trap::Unsupported(u),
                Err(MsgErr::Wait(p)) => {
                    let d = limit(SEND_TIMEOUT);
                    if d.is_some_and(|d| d <= now) {
                        return ret(SEND_TIMED_OUT);
                    }
                    return self.park(t, p, d, true, *a);
                }
            }
        }
        if opt & RCV_MSG != 0 {
            let mut write = |b: &[u8]| space.copy_out(mem, msg, b).is_ok();
            match self.receive(t, rcv_name, rcv_size, &mut write) {
                Ok(()) => {}
                Err(MsgErr::Ret(e)) => return ret(e),
                Err(MsgErr::Unsupported(u)) => return Trap::Unsupported(u),
                Err(MsgErr::Wait(p)) => {
                    let d = limit(RCV_TIMEOUT);
                    if d.is_some_and(|d| d <= now) {
                        return ret(RCV_TIMED_OUT);
                    }
                    // The send half is done; a resumed call only receives.
                    let mut args = *a;
                    args[1] &= !u64::from(SEND_MSG);
                    return self.park(t, p, d, false, args);
                }
            }
        }
        ret(MSG_SUCCESS)
    }

    fn park(
        &mut self,
        t: TaskId,
        port: u16,
        deadline: Option<u64>,
        send: bool,
        args: [u64; 8],
    ) -> Trap {
        self.waiters[t.0 as usize] = Some(Waiter {
            port,
            deadline,
            died: false,
            send,
            args,
        });
        Trap::Block
    }

    /// Is parked task `t` able to make progress at `now` (message, room, death or timeout)?
    pub fn ready(&self, t: TaskId, now: u64) -> bool {
        let Some(w) = self.waiters.get(t.0 as usize).copied().flatten() else {
            return false;
        };
        w.died
            || w.deadline.is_some_and(|d| d <= now)
            || if w.send {
                self.queue_has_room(w.port)
            } else {
                self.queue_nonempty(w.port)
            }
    }

    pub fn parked(&self, t: TaskId) -> bool {
        self.waiters.get(t.0 as usize).is_some_and(|w| w.is_some())
    }

    /// Continue a parked `mach_msg`: retry it, or report PORT_DIED / TIMED_OUT.
    pub fn resume<const P: usize>(
        &mut self,
        t: TaskId,
        space: &AddressSpace<P>,
        mem: &mut impl PhysMem,
        now: u64,
    ) -> Trap {
        let Some(w) = self.waiters.get_mut(t.0 as usize).and_then(|w| w.take()) else {
            return Trap::Return(u64::from(MSG_SUCCESS));
        };
        if w.died {
            return Trap::Return(u64::from(RCV_PORT_DIED));
        }
        let timed_out = w.deadline.is_some_and(|d| d <= now);
        let can = if w.send {
            self.queue_has_room(w.port)
        } else {
            self.queue_nonempty(w.port)
        };
        if timed_out && !can {
            let code = if w.send {
                SEND_TIMED_OUT
            } else {
                RCV_TIMED_OUT
            };
            return Trap::Return(u64::from(code));
        }
        self.mach_msg(t, space, mem, &w.args, now, Some(w.deadline))
    }
}
