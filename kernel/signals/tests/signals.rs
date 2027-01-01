//! BSD signal semantics through the syscall layer and the delivery path.
#![allow(clippy::field_reassign_with_default)]
mod common;
use common::*;
use tirol_signals::abi::*;
use tirol_signals::exc;
use tirol_signals::layout::*;
use tirol_signals::proc::{Delivery, FaultSignal, Proc};
use tirol_signals::sys::{syscall, Sys};
use tirol_signals::{Regs, CPSR_C};

struct W {
    p: Proc,
    m: Mem,
    e: TestEnv,
    r: Regs,
}

const SALT: u64 = 0x5a5a_0000_1234_0000;

fn world() -> W {
    let mut r = Regs::default();
    r.sp = STACK_TOP;
    r.pc = 0x4000_0100;
    W {
        p: Proc::new(100, SALT),
        m: Mem::new(BASE, LEN),
        e: TestEnv {
            now: 0,
            other_pid: 200,
        },
        r,
    }
}

impl W {
    fn sys(&mut self, nr: u64, args: &[u64]) -> (Sys, Result<u64, i32>) {
        self.sys_on(0, nr, args)
    }
    fn sys_on(&mut self, t: usize, nr: u64, args: &[u64]) -> (Sys, Result<u64, i32>) {
        self.r.x[16] = nr;
        for (i, a) in args.iter().enumerate() {
            self.r.x[i] = *a;
        }
        let s = syscall(&mut self.p, t, &mut self.r, &mut self.m, &self.e);
        let v = if self.r.cpsr & CPSR_C != 0 {
            Err(self.r.x[0] as i32)
        } else {
            Ok(self.r.x[0])
        };
        (s, v)
    }
    fn catch(&mut self, sig: u32, flags: u32, mask: u32) {
        let a = Action {
            handler: HANDLER + u64::from(sig),
            tramp: TRAMP,
            mask,
            flags,
        };
        self.m.put(SCRATCH, &a.encode_nsa());
        assert_eq!(self.sys(SYS_SIGACTION, &[sig.into(), SCRATCH, 0]).1, Ok(0));
    }
    fn set_mask(&mut self, how: u64, set: u32) {
        self.m.put(SCRATCH, &set.to_le_bytes());
        assert_eq!(self.sys(SYS_SIGPROCMASK, &[how, SCRATCH, 0]).1, Ok(0));
    }
    fn altstack(&mut self) {
        self.m.put(
            SCRATCH,
            &Stack {
                sp: ALT,
                size: 0x8000,
                flags: 0,
            }
            .encode(),
        );
        assert_eq!(self.sys(SYS_SIGALTSTACK, &[SCRATCH, 0]).1, Ok(0));
    }
    fn deliver(&mut self) -> Delivery {
        self.p.deliver(0, &mut self.r, &mut self.m)
    }
    /// Return from the handler whose frame is at `regs.sp`, as the libc trampoline does.
    fn sigreturn(&mut self) -> Result<u64, i32> {
        let (uctx, style, token) = (self.r.x[4], self.r.x[1], self.r.x[5]);
        let (s, v) = self.sys(SYS_SIGRETURN, &[uctx, style, token]);
        assert_eq!(s, Sys::Done);
        v
    }
}

#[test]
fn sigaction_validates_and_reports_old() {
    let mut w = world();
    assert_eq!(w.sys(SYS_SIGACTION, &[0, 0, 0]).1, Err(EINVAL));
    assert_eq!(w.sys(SYS_SIGACTION, &[32, 0, 0]).1, Err(EINVAL));
    w.m.put(
        SCRATCH,
        &Action {
            handler: HANDLER,
            ..Action::default()
        }
        .encode_nsa(),
    );
    assert_eq!(
        w.sys(SYS_SIGACTION, &[SIGKILL.into(), SCRATCH, 0]).1,
        Err(EINVAL)
    );
    assert_eq!(
        w.sys(SYS_SIGACTION, &[SIGSTOP.into(), SCRATCH, 0]).1,
        Err(EINVAL)
    );
    // Reading SIGKILL's action is fine.
    assert_eq!(
        w.sys(SYS_SIGACTION, &[SIGKILL.into(), 0, SCRATCH + 64]).1,
        Ok(0)
    );
    assert_eq!(w.sys(SYS_SIGACTION, &[SIGSEGV.into(), 8, 0]).1, Err(EFAULT));
    w.catch(
        SIGSEGV,
        SA_SIGINFO | 0x8000,
        sigbit(SIGKILL) | sigbit(SIGUSR1),
    );
    assert_eq!(
        w.sys(SYS_SIGACTION, &[SIGSEGV.into(), 0, SCRATCH + 64]).1,
        Ok(0)
    );
    // Old action: handler, mask without SIGKILL, unknown flag bits dropped.
    assert_eq!(w.m.u64(SCRATCH + 64), HANDLER + 11);
    assert_eq!(w.m.u32(SCRATCH + 72), sigbit(SIGUSR1));
    assert_eq!(w.m.u32(SCRATCH + 76), SA_SIGINFO);
}

#[test]
fn sigprocmask_how_and_cantmask() {
    let mut w = world();
    w.set_mask(
        SIG_BLOCK,
        sigbit(SIGUSR1) | sigbit(SIGKILL) | sigbit(SIGSTOP),
    );
    assert_eq!(w.p.mask(0), sigbit(SIGUSR1));
    w.set_mask(SIG_BLOCK, sigbit(SIGUSR2));
    w.set_mask(SIG_UNBLOCK, sigbit(SIGUSR1));
    assert_eq!(w.p.mask(0), sigbit(SIGUSR2));
    w.set_mask(SIG_SETMASK, sigbit(SIGALRM));
    assert_eq!(w.p.mask(0), sigbit(SIGALRM));
    w.m.put(SCRATCH, &0u32.to_le_bytes());
    assert_eq!(w.sys(SYS_SIGPROCMASK, &[7, SCRATCH, 0]).1, Err(EINVAL));
    assert_eq!(
        w.sys(SYS_PTHREAD_SIGMASK, &[SIG_BLOCK, 0, SCRATCH]).1,
        Ok(0)
    );
    assert_eq!(w.m.u32(SCRATCH), sigbit(SIGALRM));
}

#[test]
fn sigaltstack_rules() {
    let mut w = world();
    assert_eq!(w.sys(SYS_SIGALTSTACK, &[0, SCRATCH]).1, Ok(0));
    assert_eq!(w.m.u32(SCRATCH + 16), SS_DISABLE);
    w.m.put(
        SCRATCH,
        &Stack {
            sp: ALT,
            size: 0x1000,
            flags: 0,
        }
        .encode(),
    );
    assert_eq!(w.sys(SYS_SIGALTSTACK, &[SCRATCH, 0]).1, Err(ENOMEM));
    w.m.put(
        SCRATCH,
        &Stack {
            sp: ALT,
            size: 0x8000,
            flags: SS_ONSTACK,
        }
        .encode(),
    );
    assert_eq!(w.sys(SYS_SIGALTSTACK, &[SCRATCH, 0]).1, Err(EINVAL));
    w.altstack();
    assert_eq!(w.sys(SYS_SIGALTSTACK, &[0, SCRATCH + 32]).1, Ok(0));
    assert_eq!(
        (
            w.m.u64(SCRATCH + 32),
            w.m.u64(SCRATCH + 40),
            w.m.u32(SCRATCH + 48)
        ),
        (ALT, 0x8000, 0)
    );
}

fn segv(w: &mut W, addr: u64) -> FaultSignal {
    let mut f = exc::to_signal(EXC_BAD_ACCESS, KERN_INVALID_ADDRESS.into(), addr as i64);
    f.far = addr;
    f.esr = 0x9200_0006;
    w.p.fault(0, f)
}

#[test]
fn fault_frame_on_altstack() {
    let mut w = world();
    w.altstack();
    w.catch(SIGSEGV, SA_SIGINFO | SA_ONSTACK, sigbit(SIGUSR1));
    w.set_mask(SIG_SETMASK, sigbit(SIGUSR2));
    for i in 0..31 {
        w.r.x[i] = 0x1000 + i as u64;
    }
    w.r.cpsr = 0xc000_0000;
    let saved = w.r;
    assert_eq!(segv(&mut w, 0xdead_0000), FaultSignal::Posted(SIGSEGV));
    assert_eq!(
        w.deliver(),
        Delivery::Caught {
            first: SIGSEGV,
            last: SIGSEGV,
            count: 1
        }
    );

    let frame = (ALT + 0x8000 - FRAME_SIZE as u64) & !15;
    let uctx = frame + FRAME_UCONTEXT as u64;
    let mctx = frame + FRAME_MCONTEXT as u64;
    // Trampoline entry.
    assert_eq!((w.r.pc, w.r.sp), (TRAMP, frame));
    assert_eq!(
        &w.r.x[..6],
        &[HANDLER + 11, UC_FLAVOR.into(), 11, frame, uctx, uctx ^ SALT]
    );
    // siginfo
    assert_eq!(w.m.u32(frame), SIGSEGV);
    assert_eq!(w.m.u32(frame + 8), SEGV_MAPERR as u32);
    assert_eq!(w.m.u64(frame + SI_ADDR as u64), 0xdead_0000, "si_addr");
    // ucontext
    assert_eq!(w.m.u32(uctx + UC_ONSTACK as u64), 0);
    assert_eq!(w.m.u32(uctx + UC_SIGMASK as u64), sigbit(SIGUSR2));
    assert_eq!(w.m.u32(uctx + UC_STACK as u64 + 16), SS_ONSTACK);
    assert_eq!(w.m.u64(uctx + UC_MCSIZE as u64), MCONTEXT_SIZE as u64);
    assert_eq!(w.m.u64(uctx + UC_MCONTEXT as u64), mctx);
    // mcontext
    assert_eq!(w.m.u64(mctx + MC_FAR as u64), 0xdead_0000);
    assert_eq!(w.m.u32(mctx + MC_ESR as u64), 0x9200_0006);
    assert_eq!(w.m.u32(mctx + MC_EXCEPTION as u64), EXC_BAD_ACCESS);
    assert_eq!(w.m.u64(mctx + MC_X0 as u64 + 8 * 7), 0x1007);
    assert_eq!(w.m.u64(mctx + MC_FP as u64), 0x1000 + 29);
    assert_eq!(w.m.u64(mctx + MC_LR as u64), 0x1000 + 30);
    assert_eq!(w.m.u64(mctx + MC_SP as u64), STACK_TOP);
    assert_eq!(w.m.u64(mctx + MC_PC as u64), 0x4000_0100);
    assert_eq!(w.m.u32(mctx + MC_CPSR as u64), 0xc000_0000);
    // Handler mask: old | sa_mask | the signal.
    assert_eq!(
        w.p.mask(0),
        sigbit(SIGUSR2) | sigbit(SIGUSR1) | sigbit(SIGSEGV)
    );
    assert!(w.p.onstack(0));

    // The handler skips the faulting instruction, then returns.
    let pc = w.m.u64(mctx + MC_PC as u64);
    w.m.put(mctx + MC_PC as u64, &(pc + 4).to_le_bytes());
    assert_eq!(w.sigreturn(), Ok(0x1000));
    let mut want = saved;
    want.pc += 4;
    want.x[16] = w.r.x[16];
    assert_eq!(w.r.x[..16], want.x[..16]);
    assert_eq!((w.r.pc, w.r.sp, w.r.cpsr), (want.pc, want.sp, want.cpsr));
    assert_eq!(w.p.mask(0), sigbit(SIGUSR2));
    assert!(!w.p.onstack(0));
}

#[test]
fn sigreturn_rejects_bad_token_and_bad_pointer() {
    let mut w = world();
    w.catch(SIGUSR1, 0, 0);
    let _ = w.sys(SYS_KILL, &[100, SIGUSR1.into(), 1]);
    assert!(matches!(w.deliver(), Delivery::Caught { .. }));
    assert_eq!(w.r.x[1], u64::from(UC_TRAD));
    w.r.x[5] ^= 1;
    let (uctx, tok) = (w.r.x[4], w.r.x[5]);
    assert_eq!(w.sys(SYS_SIGRETURN, &[uctx, 30, tok]).1, Err(EINVAL));
    assert_eq!(w.sys(SYS_SIGRETURN, &[8, 30, 0]).1, Err(EFAULT));
    assert_eq!(
        w.sys(SYS_SIGRETURN, &[0, UC_SET_ALT_STACK.into(), 0]).1,
        Ok(0)
    );
    assert!(w.p.onstack(0));
    assert_eq!(
        w.sys(SYS_SIGRETURN, &[0, UC_RESET_ALT_STACK.into(), 0]).1,
        Ok(0)
    );
    assert!(!w.p.onstack(0));
}

#[test]
fn several_pending_nest_lowest_first() {
    // xnu bsd_ast: every deliverable signal gets a frame, lowest number first, so the
    // highest number's handler runs first and returns into the next.
    let mut w = world();
    for s in [SIGALRM, SIGUSR1, SIGUSR2] {
        w.catch(s, SA_SIGINFO, 0);
    }
    w.set_mask(
        SIG_BLOCK,
        sigbit(SIGUSR1) | sigbit(SIGUSR2) | sigbit(SIGALRM),
    );
    for s in [SIGUSR2, SIGUSR1, SIGALRM] {
        let _ = w.sys(SYS_KILL, &[100, s.into(), 1]);
    }
    assert_eq!(w.deliver(), Delivery::Nothing);
    w.m.put(
        SCRATCH,
        &(sigbit(SIGUSR1) | sigbit(SIGUSR2) | sigbit(SIGALRM)).to_le_bytes(),
    );
    let _ = w.sys(SYS_SIGPROCMASK, &[SIG_UNBLOCK, SCRATCH, 0]);
    assert_eq!(
        w.deliver(),
        Delivery::Caught {
            first: SIGALRM,
            last: SIGUSR2,
            count: 3
        }
    );
    let mut order = vec![];
    while w.r.pc == TRAMP {
        order.push(w.r.x[2] as u32);
        w.sigreturn().unwrap();
    }
    assert_eq!(order, [SIGUSR2, SIGUSR1, SIGALRM]);
    assert_eq!((w.r.pc, w.r.sp, w.p.mask(0)), (0x4000_0100, STACK_TOP, 0));
}

#[test]
fn ignore_discards_and_default_terminates() {
    let mut w = world();
    w.set_mask(SIG_BLOCK, sigbit(SIGUSR1));
    let _ = w.sys(SYS_KILL, &[100, SIGUSR1.into(), 1]);
    assert_eq!(w.p.pending(0), sigbit(SIGUSR1));
    w.m.put(
        SCRATCH,
        &Action {
            handler: SIG_IGN,
            ..Action::default()
        }
        .encode_nsa(),
    );
    let _ = w.sys(SYS_SIGACTION, &[SIGUSR1.into(), SCRATCH, 0]);
    assert_eq!(w.p.pending(0), 0, "setting SIG_IGN discards pending");
    let _ = w.sys(SYS_KILL, &[100, SIGCHLD.into(), 1]);
    assert_eq!(w.p.pending(0), 0, "default-ignore signals are not posted");
    assert_eq!(segv(&mut w, 0x10), FaultSignal::Posted(SIGSEGV));
    assert_eq!(
        w.deliver(),
        Delivery::Terminate {
            sig: SIGSEGV,
            core: true
        }
    );
    let mut w = world();
    let _ = w.sys(SYS_KILL, &[100, SIGTERM.into(), 1]);
    assert_eq!(
        w.deliver(),
        Delivery::Terminate {
            sig: SIGTERM,
            core: false
        }
    );
    let mut w = world();
    let _ = w.sys(SYS_KILL, &[100, SIGTSTP.into(), 1]);
    assert_eq!(w.deliver(), Delivery::Unsupported("sig_stop"));
}

#[test]
fn ignored_or_blocked_fault() {
    let mut w = world();
    w.m.put(
        SCRATCH,
        &Action {
            handler: SIG_IGN,
            ..Action::default()
        }
        .encode_nsa(),
    );
    let _ = w.sys(SYS_SIGACTION, &[SIGSEGV.into(), SCRATCH, 0]);
    assert_eq!(segv(&mut w, 0x10), FaultSignal::Ignored(SIGSEGV));
    let mut w = world();
    w.set_mask(SIG_BLOCK, sigbit(SIGSEGV));
    assert_eq!(segv(&mut w, 0x10), FaultSignal::Blocked(SIGSEGV));
}

#[test]
fn resethand_and_nodefer() {
    let mut w = world();
    w.catch(SIGUSR1, SA_RESETHAND | SA_NODEFER, 0);
    w.catch(SIGILL, SA_RESETHAND | SA_SIGINFO, 0);
    let _ = w.sys(SYS_KILL, &[100, SIGUSR1.into(), 1]);
    w.deliver();
    assert_eq!(w.p.action(SIGUSR1), Action::default());
    assert_eq!(w.p.mask(0), 0, "SA_NODEFER leaves the signal unmasked");
    w.sigreturn().unwrap();
    let _ = w.sys(SYS_KILL, &[100, SIGILL.into(), 1]);
    w.deliver();
    assert_eq!(
        w.p.action(SIGILL).handler,
        HANDLER + 4,
        "SIGILL stays caught"
    );
    assert_eq!(w.p.action(SIGILL).flags & SA_SIGINFO, 0);
}

#[test]
fn frame_write_fault_kills_with_sigill() {
    let mut w = world();
    w.catch(SIGUSR1, 0, 0);
    w.r.sp = 0x10; // outside user memory
    let _ = w.sys(SYS_KILL, &[100, SIGUSR1.into(), 1]);
    assert_eq!(
        w.deliver(),
        Delivery::Terminate {
            sig: SIGILL,
            core: true
        }
    );
}

#[test]
fn sigsuspend_alarm_then_eintr() {
    let mut w = world();
    w.catch(SIGALRM, 0, 0);
    w.set_mask(SIG_BLOCK, sigbit(SIGALRM));
    let mut itv = [0u8; ITIMERVAL_SIZE];
    put_timeval(&mut itv[16..], 20_000);
    w.m.put(SCRATCH, &itv);
    assert_eq!(w.sys(SYS_SETITIMER, &[ITIMER_REAL, SCRATCH, 0]).1, Ok(0));
    assert_eq!(w.p.timer_deadline(), Some(20_000));
    assert_eq!(w.sys(SYS_SIGSUSPEND, &[0]).0, Sys::Block);
    assert!(w.p.suspended(0));
    assert!(!w.p.tick(19_999));
    assert_eq!(w.p.next(0), None);
    assert!(w.p.tick(20_000));
    assert_eq!(w.p.next(0), Some(SIGALRM));
    assert_eq!(w.p.timer_deadline(), None, "one-shot");
    assert_eq!(
        w.deliver(),
        Delivery::Caught {
            first: SIGALRM,
            last: SIGALRM,
            count: 1
        }
    );
    assert_eq!(w.sigreturn(), Err(EINTR));
    assert_eq!(w.p.mask(0), sigbit(SIGALRM), "mask from before sigsuspend");
    assert!(!w.p.suspended(0));
}

#[test]
fn setitimer_errors_and_old_value() {
    let mut w = world();
    let mut itv = [0u8; ITIMERVAL_SIZE];
    put_timeval(&mut itv[0..16], 1_000);
    put_timeval(&mut itv[16..], 5_000);
    w.m.put(SCRATCH, &itv);
    assert_eq!(
        w.sys(SYS_SETITIMER, &[1, SCRATCH, 0]).0,
        Sys::Unsupported("setitimer_virtual_prof")
    );
    assert_eq!(w.sys(SYS_SETITIMER, &[3, SCRATCH, 0]).1, Err(EINVAL));
    let _ = w.sys(SYS_SETITIMER, &[ITIMER_REAL, SCRATCH, 0]);
    w.e.now = 2_000;
    assert_eq!(
        w.sys(SYS_SETITIMER, &[ITIMER_REAL, 0, SCRATCH + 64]).1,
        Ok(0)
    );
    assert_eq!((w.m.u64(SCRATCH + 64), w.m.u32(SCRATCH + 72)), (0, 1_000));
    assert_eq!((w.m.u64(SCRATCH + 80), w.m.u32(SCRATCH + 88)), (0, 3_000));
    assert!(w.p.tick(5_000));
    assert_eq!(w.p.timer_deadline(), Some(6_000), "periodic");
    itv[8..12].copy_from_slice(&1_000_000u32.to_le_bytes());
    w.m.put(SCRATCH, &itv);
    assert_eq!(
        w.sys(SYS_SETITIMER, &[ITIMER_REAL, SCRATCH, 0]).1,
        Err(EINVAL)
    );
}

#[test]
fn kill_targets() {
    let mut w = world();
    assert_eq!(w.sys(SYS_KILL, &[100, 32, 1]).1, Err(EINVAL));
    assert_eq!(w.sys(SYS_KILL, &[100, 0, 1]).1, Ok(0));
    assert_eq!(w.sys(SYS_KILL, &[201, 15, 1]).1, Err(ESRCH));
    assert_eq!(
        w.sys(SYS_KILL, &[200, 15, 1]),
        (Sys::Remote { pid: 200, sig: 15 }, Ok(0))
    );
    assert_eq!(
        w.sys(SYS_KILL, &[0, 15, 1]).0,
        Sys::Unsupported("kill_pgrp")
    );
    assert_eq!(w.p.pending(0), 0);
}

#[test]
fn process_signal_picks_unmasking_thread_and_pthread_kill_targets() {
    let mut w = world();
    let t1 = w.p.add_thread(0).unwrap();
    w.set_mask(SIG_BLOCK, sigbit(SIGUSR1));
    let _ = w.sys(SYS_KILL, &[100, SIGUSR1.into(), 1]);
    assert_eq!((w.p.pending(0), w.p.pending(t1)), (0, sigbit(SIGUSR1)));
    assert_eq!(w.sys(SYS_PTHREAD_KILL, &[0x1000, SIGUSR2.into()]).1, Ok(0));
    assert_eq!(w.p.pending(0), sigbit(SIGUSR2));
    assert_eq!(
        w.sys(SYS_PTHREAD_KILL, &[0x1005, SIGUSR2.into()]).1,
        Err(ESRCH)
    );
    assert_eq!(
        w.sys(SYS_PTHREAD_KILL, &[0x9, SIGUSR2.into()]).1,
        Err(ESRCH)
    );
    assert_eq!(w.sys(SYS_PTHREAD_KILL, &[0x1000, 40]).1, Err(EINVAL));
    // New thread inherited the creator's mask at creation (empty then).
    assert_eq!(w.p.mask(t1), 0);
    assert_eq!(w.sys(SYS_SIGPENDING, &[SCRATCH]).1, Ok(0));
    assert_eq!(w.m.u32(SCRATCH), sigbit(SIGUSR2));
}

#[test]
fn not_mine() {
    let mut w = world();
    assert_eq!(w.sys(SYS_GETPID, &[]).0, Sys::NotMine);
}

#[test]
fn sigreturn_mask_drops_kill_and_stop() {
    // A handler that rewrites uc_sigmask to all ones cannot block SIGKILL or SIGSTOP.
    let mut w = world();
    w.catch(SIGUSR1, SA_SIGINFO, 0);
    let _ = w.sys(SYS_KILL, &[100, SIGUSR1.into(), 1]);
    assert!(matches!(w.deliver(), Delivery::Caught { .. }));
    let (uctx, tok) = (w.r.x[4], w.r.x[5]);
    w.m.put(uctx + UC_SIGMASK as u64, &u32::MAX.to_le_bytes());
    assert!(matches!(
        w.sys(SYS_SIGRETURN, &[uctx, 30, tok]).0,
        Sys::Done
    ));
    assert_eq!(w.p.mask(0), !CANTMASK);
    assert_eq!(w.p.mask(0) & (sigbit(SIGKILL) | sigbit(SIGSTOP)), 0);
}
