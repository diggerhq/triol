//! The BSD signal syscalls (A02 convention: x16 selector, carry = error, x0 errno).

use crate::abi::*;
use crate::env::Env;
use crate::layout::*;
use crate::proc::Proc;
use crate::{Regs, UserMem};

/// What the kernel does after [`syscall`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sys {
    /// Registers hold the result; deliver pending signals and return to user.
    Done,
    /// sigsuspend: park the thread until [`Proc::next`] has a signal. The registers
    /// already hold the EINTR result; deliver on wake.
    Block,
    /// `kill` to another process: F06 posts `sig` to `pid` (which exists) and the
    /// caller gets 0.
    Remote { pid: i32, sig: u32 },
    /// A selector this crate serves, used in a way K03 does not (T0 UNSUPPORTED).
    Unsupported(&'static str),
    /// Not a K03 selector.
    NotMine,
}

fn read<const N: usize>(mem: &mut impl UserMem, va: u64) -> Option<[u8; N]> {
    let mut b = [0u8; N];
    mem.read(va, &mut b).then_some(b)
}

/// Serve the signal syscall in `regs.x[16]` for thread `t` of `p`.
pub fn syscall(
    p: &mut Proc,
    t: usize,
    regs: &mut Regs,
    mem: &mut impl UserMem,
    env: &impl Env,
) -> Sys {
    let a = regs.x;
    let r = match a[16] {
        SYS_SIGACTION => sigaction(p, mem, a[0], a[1], a[2]),
        SYS_SIGPROCMASK | SYS_PTHREAD_SIGMASK => sigprocmask(p, t, mem, a[0], a[1], a[2]),
        SYS_SIGPENDING => {
            let v = p.pending(t);
            if mem.write(a[0], &v.to_le_bytes()) {
                Ok(0)
            } else {
                Err(EFAULT)
            }
        }
        SYS_SIGALTSTACK => sigaltstack(p, t, mem, a[0], a[1]),
        SYS_KILL => {
            let (pid, sig) = (a[0] as i32, a[1] as u32);
            if a[1] >= u64::from(NSIG) {
                Err(EINVAL)
            } else if pid <= 0 {
                return Sys::Unsupported("kill_pgrp");
            } else if pid == p.pid {
                if sig != 0 {
                    p.post_process(sig);
                }
                Ok(0)
            } else if env.pid_exists(pid) {
                regs.ok(0);
                return Sys::Remote { pid, sig };
            } else {
                Err(ESRCH)
            }
        }
        SYS_PTHREAD_KILL => {
            if a[1] >= u64::from(NSIG) {
                Err(EINVAL)
            } else {
                match env.thread_of_port(a[0] as u32) {
                    Some(th) if p.live(th) => {
                        if a[1] != 0 {
                            p.post_thread(th, a[1] as u32);
                        }
                        Ok(0)
                    }
                    _ => Err(ESRCH),
                }
            }
        }
        SYS_SETITIMER => match a[0] {
            ITIMER_REAL => setitimer(p, mem, env.now_us(), a[1], a[2]),
            1 | 2 => return Sys::Unsupported("setitimer_virtual_prof"),
            _ => Err(EINVAL),
        },
        SYS_SIGSUSPEND => {
            p.sigsuspend(t, a[0] as u32);
            regs.err(EINTR);
            return Sys::Block;
        }
        SYS_SIGRETURN => match p.sigreturn(t, regs, mem, a[0], a[1] as u32, a[2]) {
            Ok(true) => return Sys::Done,
            Ok(false) => Ok(0),
            Err(e) => Err(e),
        },
        _ => return Sys::NotMine,
    };
    match r {
        Ok(v) => regs.ok(v),
        Err(e) => regs.err(e),
    }
    Sys::Done
}

fn sigaction(
    p: &mut Proc,
    mem: &mut impl UserMem,
    sig: u64,
    nsa: u64,
    osa: u64,
) -> Result<u64, i32> {
    let new = if nsa != 0 {
        Some(Action::decode(&read::<NSA_SIZE>(mem, nsa).ok_or(EFAULT)?))
    } else {
        None
    };
    if sig == 0 || sig >= u64::from(NSIG) {
        return Err(EINVAL);
    }
    let sig = sig as u32;
    if osa != 0 && !mem.write(osa, &p.action(sig).encode_osa()) {
        return Err(EFAULT);
    }
    p.sigaction(sig, new).map(|_| 0)
}

fn sigprocmask(
    p: &mut Proc,
    t: usize,
    mem: &mut impl UserMem,
    how: u64,
    set: u64,
    oset: u64,
) -> Result<u64, i32> {
    let old = p.mask(t);
    if set != 0 {
        let s = u32::from_le_bytes(read::<4>(mem, set).ok_or(EFAULT)?);
        p.sigprocmask(t, how, Some(s))?;
    }
    if oset != 0 && !mem.write(oset, &old.to_le_bytes()) {
        return Err(EFAULT);
    }
    Ok(0)
}

fn sigaltstack(
    p: &mut Proc,
    t: usize,
    mem: &mut impl UserMem,
    nss: u64,
    oss: u64,
) -> Result<u64, i32> {
    let old = p.sigaltstack(t, None)?;
    if oss != 0 && !mem.write(oss, &old.encode()) {
        return Err(EFAULT);
    }
    if nss != 0 {
        let n = Stack::decode(&read::<STACK_SIZE>(mem, nss).ok_or(EFAULT)?);
        p.sigaltstack(t, Some(n))?;
    }
    Ok(0)
}

fn setitimer(
    p: &mut Proc,
    mem: &mut impl UserMem,
    now: u64,
    val: u64,
    oval: u64,
) -> Result<u64, i32> {
    let new = if val != 0 {
        let b = read::<ITIMERVAL_SIZE>(mem, val).ok_or(EFAULT)?;
        let interval = timeval_us(&b[0..16]).ok_or(EINVAL)?;
        let value = timeval_us(&b[16..32]).ok_or(EINVAL)?;
        Some((value, interval))
    } else {
        None
    };
    let old = match new {
        Some((v, i)) => p.setitimer(now, v, i),
        None => {
            let (d, i) = (p.timer_deadline(), p.timer_interval());
            (d.map_or(0, |d| d.saturating_sub(now)), i)
        }
    };
    if oval != 0 {
        let mut b = [0u8; ITIMERVAL_SIZE];
        put_timeval(&mut b[0..16], old.1);
        put_timeval(&mut b[16..32], old.0);
        if !mem.write(oval, &b) {
            return Err(EFAULT);
        }
    }
    Ok(0)
}
