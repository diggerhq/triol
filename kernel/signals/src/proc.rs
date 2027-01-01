//! Per-process signal state and delivery.
//!
//! Semantics follow xnu's `kern_sig.c` as read from source (revision in PROVENANCE.json):
//! posting discards ignored signals (`p_sigignore`), a pending signal is delivered on
//! return to user, and `bsd_ast` delivers *every* deliverable signal before the thread
//! runs: lowest number first, each pushing its own frame, so the handler of the last
//! one pushed runs first (see `tests/order.rs`). Not a Mac capture.

use crate::abi::*;
use crate::layout::*;
use crate::{Regs, UserMem, CPSR_NZCV};

/// Most threads one process may have in this model.
pub const MAX_THREADS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Default {
    Kill { core: bool },
    Ignore,
    Stop,
}

/// Default action (xnu `sigprop[]`).
pub fn default_action(sig: u32) -> Default {
    match sig {
        SIGURG | SIGCONT | SIGCHLD | SIGIO | SIGWINCH | SIGINFO => Default::Ignore,
        SIGSTOP | SIGTSTP | SIGTTIN | SIGTTOU => Default::Stop,
        SIGQUIT | SIGILL | SIGTRAP | SIGABRT | SIGEMT | SIGFPE | SIGBUS | SIGSEGV | SIGSYS => {
            Default::Kill { core: true }
        }
        _ => Default::Kill { core: false },
    }
}

/// Where a synchronous signal came from: the Mach exception that produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FaultInfo {
    pub sig: u32,
    pub si_code: i32,
    pub addr: u64,
    pub exc: u32,
    pub code: i64,
    pub subcode: i64,
    pub esr: u32,
    pub far: u64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Thread {
    live: bool,
    mask: u32,
    pending: u32,
    fault: Option<FaultInfo>,
    alt: Stack,
    onstack: bool,
    /// Mask to restore when sigsuspend is interrupted (xnu `UT_SAS_OLDMASK`).
    suspend: Option<u32>,
}

/// What [`Proc::deliver`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Nothing deliverable.
    Nothing,
    /// `count` handlers were set up; the registers now enter the last one's trampoline.
    Caught { first: u32, last: u32, count: u32 },
    /// The process dies from `sig` (default action). `core` marks a crash (report and
    /// EXC_CRASH).
    Terminate { sig: u32, core: bool },
    /// A behavior outside K03 (job-control stop).
    Unsupported(&'static str),
}

/// What [`Proc::fault`] did with a Mach exception no port handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultSignal {
    /// Posted to the faulting thread; deliver on return.
    Posted(u32),
    /// The signal is ignored: xnu `threadsignal` drops it and the thread retries.
    Ignored(u32),
    /// The signal is blocked: it stays pending and xnu retries the faulting
    /// instruction forever. The kernel reports this as unsupported instead of spinning.
    Blocked(u32),
    /// No BSD signal for this exception.
    None,
}

pub struct Proc {
    pub pid: i32,
    acts: [Action; NSIG as usize],
    threads: [Thread; MAX_THREADS],
    /// Per-process sigreturn token salt.
    salt: u64,
    /// ITIMER_REAL: (deadline, interval) in microseconds.
    itimer: Option<(u64, u64)>,
    /// The exception behind the last synchronous signal (for EXC_CRASH and the report).
    pub last_fault: Option<FaultInfo>,
}

fn valid_sig(sig: u32) -> bool {
    (1..NSIG).contains(&sig)
}

impl Proc {
    /// A process with one live thread (index 0), every action SIG_DFL, nothing masked.
    pub fn new(pid: i32, salt: u64) -> Self {
        let mut p = Self {
            pid,
            acts: [Action::default(); NSIG as usize],
            threads: [Thread::default(); MAX_THREADS],
            salt,
            itimer: None,
            last_fault: None,
        };
        p.threads[0] = Thread {
            live: true,
            alt: Stack {
                flags: SS_DISABLE,
                ..Stack::default()
            },
            ..Thread::default()
        };
        p
    }

    /// A new thread inherits the creator's mask (pthread_create), no alternate stack.
    pub fn add_thread(&mut self, from: usize) -> Option<usize> {
        let mask = self.threads.get(from).filter(|t| t.live)?.mask;
        let i = self.threads.iter().position(|t| !t.live)?;
        self.threads[i] = Thread {
            live: true,
            mask,
            alt: Stack {
                flags: SS_DISABLE,
                ..Stack::default()
            },
            ..Thread::default()
        };
        Some(i)
    }

    pub fn remove_thread(&mut self, t: usize) {
        if let Some(th) = self.threads.get_mut(t) {
            *th = Thread::default();
        }
    }

    pub fn live(&self, t: usize) -> bool {
        self.threads.get(t).is_some_and(|x| x.live)
    }
    pub fn mask(&self, t: usize) -> u32 {
        self.threads[t].mask
    }
    pub fn pending(&self, t: usize) -> u32 {
        self.threads[t].pending
    }
    pub fn onstack(&self, t: usize) -> bool {
        self.threads[t].onstack
    }
    pub fn action(&self, sig: u32) -> Action {
        self.acts[sig as usize]
    }
    pub fn token(&self, uctx: u64) -> u64 {
        uctx ^ self.salt
    }

    fn ignored(&self, sig: u32) -> bool {
        let a = &self.acts[sig as usize];
        a.handler == SIG_IGN || (a.handler == SIG_DFL && default_action(sig) == Default::Ignore)
    }

    // ------------------------------------------------------------ sigaction & masks

    /// sigaction: returns the old action. `new` is already copied in.
    pub fn sigaction(&mut self, sig: u32, new: Option<Action>) -> Result<Action, i32> {
        if !valid_sig(sig) || (new.is_some() && CANTMASK & sigbit(sig) != 0) {
            return Err(EINVAL);
        }
        let old = self.acts[sig as usize];
        if let Some(mut a) = new {
            a.mask &= !CANTMASK;
            a.flags &= SA_KEPT;
            if a.handler == SIG_DFL || a.handler == SIG_IGN {
                a.tramp = 0;
            }
            self.acts[sig as usize] = a;
            if self.ignored(sig) {
                // setsigvec: an ignored signal is discarded from every pending set.
                for th in self.threads.iter_mut() {
                    th.pending &= !sigbit(sig);
                }
            }
        }
        Ok(old)
    }

    /// sigprocmask / __pthread_sigmask on thread `t`. Returns the old mask.
    pub fn sigprocmask(&mut self, t: usize, how: u64, set: Option<u32>) -> Result<u32, i32> {
        let th = &mut self.threads[t];
        let old = th.mask;
        if let Some(s) = set {
            let s = s & !CANTMASK;
            th.mask = match how {
                SIG_BLOCK => old | s,
                SIG_UNBLOCK => old & !s,
                SIG_SETMASK => s,
                _ => return Err(EINVAL),
            };
        }
        Ok(old)
    }

    /// sigaltstack. Returns the old stack (with SS_ONSTACK while running on it).
    pub fn sigaltstack(&mut self, t: usize, new: Option<Stack>) -> Result<Stack, i32> {
        let th = &mut self.threads[t];
        let mut old = th.alt;
        if th.onstack {
            old.flags |= SS_ONSTACK;
        }
        if let Some(n) = new {
            if n.flags & !SS_DISABLE != 0 {
                return Err(EINVAL);
            }
            if th.onstack {
                return Err(EPERM);
            }
            if n.flags & SS_DISABLE != 0 {
                th.alt.flags = SS_DISABLE;
                return Ok(old);
            }
            if n.size < MINSIGSTKSZ {
                return Err(ENOMEM);
            }
            th.alt = Stack {
                sp: n.sp,
                size: n.size,
                flags: 0,
            };
        }
        Ok(old)
    }

    // ------------------------------------------------------------ posting

    /// Post a thread-directed signal (__pthread_kill, synchronous faults). Returns
    /// whether it is now pending.
    pub fn post_thread(&mut self, t: usize, sig: u32) -> bool {
        if !valid_sig(sig) || !self.live(t) || self.ignored(sig) {
            return false;
        }
        self.threads[t].pending |= sigbit(sig);
        true
    }

    /// Post a process-directed signal (kill, timers): the first thread that does not
    /// block it, else the first live thread (xnu `psignal_internal`).
    pub fn post_process(&mut self, sig: u32) -> bool {
        let b = sigbit(sig);
        let live = |t: &Thread| t.live;
        let t = self
            .threads
            .iter()
            .position(|t| t.live && t.mask & b == 0)
            .or_else(|| self.threads.iter().position(live));
        match t {
            Some(t) => self.post_thread(t, sig),
            None => false,
        }
    }

    /// A Mach exception no port handled becomes a signal on the faulting thread.
    pub fn fault(&mut self, t: usize, f: FaultInfo) -> FaultSignal {
        if f.sig == 0 {
            return FaultSignal::None;
        }
        self.last_fault = Some(f);
        if self.ignored(f.sig) {
            return FaultSignal::Ignored(f.sig);
        }
        let th = &mut self.threads[t];
        th.fault = Some(f);
        th.pending |= sigbit(f.sig);
        if th.mask & sigbit(f.sig) != 0 {
            return FaultSignal::Blocked(f.sig);
        }
        FaultSignal::Posted(f.sig)
    }

    /// Lowest deliverable signal on `t` (SIGKILL/SIGSTOP are never masked).
    pub fn next(&self, t: usize) -> Option<u32> {
        let th = &self.threads[t];
        let d = th.pending & !(th.mask & !CANTMASK);
        (d != 0).then(|| d.trailing_zeros() + 1)
    }

    // ------------------------------------------------------------ sigsuspend & timer

    /// sigsuspend: swap the mask; the caller blocks until [`Proc::next`] is Some.
    pub fn sigsuspend(&mut self, t: usize, mask: u32) {
        let th = &mut self.threads[t];
        th.suspend = Some(th.mask);
        th.mask = mask & !CANTMASK;
    }

    /// Whether `t` sits in sigsuspend.
    pub fn suspended(&self, t: usize) -> bool {
        self.threads[t].suspend.is_some()
    }

    /// setitimer(ITIMER_REAL): returns the old (remaining, interval).
    pub fn setitimer(&mut self, now: u64, value: u64, interval: u64) -> (u64, u64) {
        let old = self
            .itimer
            .map(|(d, i)| (d.saturating_sub(now), i))
            .unwrap_or((0, 0));
        self.itimer = (value != 0).then(|| (now.saturating_add(value), interval));
        old
    }

    pub fn timer_deadline(&self) -> Option<u64> {
        self.itimer.map(|(d, _)| d)
    }

    pub fn timer_interval(&self) -> u64 {
        self.itimer.map_or(0, |(_, i)| i)
    }

    /// Post SIGALRM if the real timer expired. Returns whether it fired.
    pub fn tick(&mut self, now: u64) -> bool {
        let Some((d, i)) = self.itimer else {
            return false;
        };
        if now < d {
            return false;
        }
        self.itimer = if i == 0 {
            None
        } else {
            let late = (now - d) / i + 1;
            Some((d.saturating_add(late.saturating_mul(i)), i))
        };
        self.post_process(SIGALRM);
        true
    }

    // ------------------------------------------------------------ delivery

    /// Deliver everything deliverable on `t` before it returns to user mode.
    pub fn deliver(&mut self, t: usize, regs: &mut Regs, mem: &mut impl UserMem) -> Delivery {
        let mut caught = Delivery::Nothing;
        while let Some(sig) = self.next(t) {
            let th = &mut self.threads[t];
            th.pending &= !sigbit(sig);
            let fault = th.fault.filter(|f| f.sig == sig);
            if fault.is_some() {
                th.fault = None;
            }
            let act = self.acts[sig as usize];
            match act.handler {
                SIG_IGN => continue,
                SIG_DFL => match default_action(sig) {
                    Default::Ignore => continue,
                    Default::Stop => return Delivery::Unsupported("sig_stop"),
                    Default::Kill { core } => return Delivery::Terminate { sig, core },
                },
                _ => {}
            }
            let th = &mut self.threads[t];
            let retmask = th.suspend.take().unwrap_or(th.mask);
            if !self.sendsig(t, sig, &act, fault, retmask, regs, mem) {
                // xnu sendsig `bad:` the frame could not be written: SIGILL, default.
                return Delivery::Terminate {
                    sig: SIGILL,
                    core: true,
                };
            }
            let th = &mut self.threads[t];
            th.mask |= act.mask;
            if act.flags & SA_NODEFER == 0 {
                th.mask |= sigbit(sig);
            }
            th.mask &= !CANTMASK;
            if act.flags & SA_RESETHAND != 0 {
                // xnu keeps SIGILL and SIGTRAP caught under SA_RESETHAND.
                let a = &mut self.acts[sig as usize];
                if sig != SIGILL && sig != SIGTRAP {
                    *a = Action::default();
                } else {
                    a.flags &= !(SA_SIGINFO | SA_NODEFER | SA_RESETHAND);
                }
            }
            caught = match caught {
                Delivery::Caught { first, count, .. } => Delivery::Caught {
                    first,
                    last: sig,
                    count: count + 1,
                },
                _ => Delivery::Caught {
                    first: sig,
                    last: sig,
                    count: 1,
                },
            };
        }
        caught
    }

    #[allow(clippy::too_many_arguments)]
    fn sendsig(
        &mut self,
        t: usize,
        sig: u32,
        act: &Action,
        fault: Option<FaultInfo>,
        retmask: u32,
        regs: &mut Regs,
        mem: &mut impl UserMem,
    ) -> bool {
        let th = &mut self.threads[t];
        let was_on = th.onstack;
        let use_alt = act.flags & SA_ONSTACK != 0 && th.alt.flags & SS_DISABLE == 0 && !was_on;
        let top = if use_alt {
            match th.alt.sp.checked_add(th.alt.size) {
                Some(v) => v,
                None => return false,
            }
        } else {
            regs.sp
        };
        let Some(frame) = top.checked_sub(FRAME_SIZE as u64).map(|f| f & !15) else {
            return false;
        };
        let mut b = [0u8; FRAME_SIZE];
        let mut info = SigInfo {
            signo: sig,
            ..SigInfo::default()
        };
        if let Some(f) = fault {
            info.code = f.si_code;
            info.addr = f.addr;
            #[cfg(feature = "planted-si-addr")]
            {
                info.addr += 8;
            }
        }
        b[..SIGINFO_SIZE].copy_from_slice(&info.encode());
        let u = FRAME_UCONTEXT;
        put32(&mut b, u + UC_ONSTACK, u32::from(was_on));
        put32(&mut b, u + UC_SIGMASK, retmask);
        let mut st = th.alt;
        if was_on || use_alt {
            st.flags |= SS_ONSTACK;
        }
        b[u + UC_STACK..u + UC_STACK + STACK_SIZE].copy_from_slice(&st.encode());
        put64(&mut b, u + UC_LINK, 0);
        put64(&mut b, u + UC_MCSIZE, MCONTEXT_SIZE as u64);
        put64(&mut b, u + UC_MCONTEXT, frame + FRAME_MCONTEXT as u64);
        let m = FRAME_MCONTEXT;
        if let Some(f) = fault {
            put64(&mut b, m + MC_FAR, f.far);
            put32(&mut b, m + MC_ESR, f.esr);
            put32(&mut b, m + MC_EXCEPTION, f.exc);
        }
        for i in 0..29 {
            put64(&mut b, m + MC_X0 + i * 8, regs.x[i]);
        }
        put64(&mut b, m + MC_FP, regs.x[29]);
        put64(&mut b, m + MC_LR, regs.x[30]);
        put64(&mut b, m + MC_SP, regs.sp);
        put64(&mut b, m + MC_PC, regs.pc);
        put32(&mut b, m + MC_CPSR, regs.cpsr as u32);
        if !mem.write(frame, &b) {
            return false;
        }
        if use_alt {
            th.onstack = true;
        }
        let uctx = frame + FRAME_UCONTEXT as u64;
        regs.x[0] = act.handler;
        regs.x[1] = u64::from(if act.flags & SA_SIGINFO != 0 {
            UC_FLAVOR
        } else {
            UC_TRAD
        });
        regs.x[2] = u64::from(sig);
        regs.x[3] = frame;
        regs.x[4] = uctx;
        regs.x[5] = uctx ^ self.salt;
        regs.sp = frame;
        regs.pc = act.tramp;
        regs.cpsr &= !CPSR_NZCV;
        true
    }

    /// sigreturn(uctx, infostyle, token). `Ok(true)`: registers restored (do not touch
    /// x0 or the carry flag). `Ok(false)`: a plain successful return (the alternate
    /// stack infostyles only move the on-stack flag).
    pub fn sigreturn(
        &mut self,
        t: usize,
        regs: &mut Regs,
        mem: &mut impl UserMem,
        uctx: u64,
        infostyle: u32,
        token: u64,
    ) -> Result<bool, i32> {
        match infostyle {
            UC_SET_ALT_STACK => {
                self.threads[t].onstack = true;
                return Ok(false);
            }
            UC_RESET_ALT_STACK => {
                self.threads[t].onstack = false;
                return Ok(false);
            }
            _ => {}
        }
        let mut u = [0u8; UCONTEXT_SIZE];
        if !mem.read(uctx, &mut u) {
            return Err(EFAULT);
        }
        let mut m = [0u8; MCONTEXT_SIZE];
        if !mem.read(get64(&u, UC_MCONTEXT), &mut m) {
            return Err(EFAULT);
        }
        if token != uctx ^ self.salt {
            return Err(EINVAL);
        }
        let th = &mut self.threads[t];
        th.onstack = get32(&u, UC_ONSTACK) & 1 != 0;
        th.mask = get32(&u, UC_SIGMASK) & !CANTMASK;
        for i in 0..29 {
            regs.x[i] = get64(&m, MC_X0 + i * 8);
        }
        regs.x[29] = get64(&m, MC_FP);
        regs.x[30] = get64(&m, MC_LR);
        regs.sp = get64(&m, MC_SP);
        regs.pc = get64(&m, MC_PC);
        regs.cpsr = (regs.cpsr & !CPSR_NZCV) | (u64::from(get32(&m, MC_CPSR)) & CPSR_NZCV);
        Ok(true)
    }
}
