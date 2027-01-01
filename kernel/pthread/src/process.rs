//! Per-process pthread kernel state and the K01 system calls.
//!
//! Register convention (A02): the call number is in x16, arguments in x0..x5;
//! success clears C and puts the result in x0, failure sets C with a positive
//! errno in x0. ulock calls with `ULF_NO_ERRNO` return `-errno` in x0 with C
//! clear, as xnu does.

mod control;
mod waits;
use crate::abi::{ctl, errno::*, pth, sys, ulock::*, wq::*};
use crate::env::{Ports, Threads, Tid, UserMem, Vm};
use tirol_traps::frame::SPSR_C;
use tirol_traps::TrapFrame;

/// Capacity of the per-address opcode table (distinct addresses with waiters).
pub const ULOCK_KEYS: usize = 64;
/// Most workqueue threads K01 keeps (the thread-request policy's cap).
pub const WQ_SLOTS: usize = 16;

/// Everything the calls touch outside this module.
pub struct Env<'a, T, P, M, V> {
    pub clock: &'a dyn crate::env::Clock,
    pub threads: &'a mut T,
    pub ports: &'a mut P,
    pub mem: &'a mut M,
    pub vm: &'a mut V,
}

/// What the trap layer does after a K01 call.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Return to the current thread with the frame as updated.
    Resume,
    /// The current thread blocked or parked; pick another. Its result is
    /// written into its saved frame when it is woken.
    Blocked,
    /// The current thread ended (bsdthread_terminate).
    ThreadExit,
    /// Not served. The frame holds C=1, x0=ENOSYS. The caller records
    /// `T0 UNSUPPORTED <launch> <what>` before resuming.
    Unsupported(&'static str),
    /// Not a K01 call number; route it elsewhere. Frame untouched.
    NotMine,
}

/// `bsdthread_register` state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registration {
    pub threadstart: u64,
    pub wqthread: u64,
    pub pthsize: u64,
    pub tsd_offset: u32,
    pub dispatch_queue_offset: u64,
    pub return_to_kernel_offset: u32,
    pub mach_thread_self_offset: u32,
    pub wq_quantum_expiry_offset: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WqThread {
    tid: Tid,
    port: u32,
    base: u64,
    len: u64,
    idle: bool,
}

/// Workqueue state: the first thread-request policy.
///
/// FIFO batches preserve the priority at request time across worker reuse.
/// A request is served by an idle (parked) workqueue thread first, else by a
/// new thread while fewer than `max_threads` exist, else it stays pending
/// until a thread returns with `WQOPS_THREAD_RETURN`. A thread that returns
/// while requests are pending is reused at once.
#[derive(Clone, Copy, Debug)]
pub struct Workq {
    pub opened: bool,
    pub pending: u32,
    pub prio: u32,
    batches: [(u32, u32); WQ_SLOTS],
    used: usize,
    pub manager_prio: u64,
    pub serialno_offset: u64,
    pub max_threads: usize,
    threads: [Option<WqThread>; WQ_SLOTS],
}

impl Workq {
    fn enqueue(&mut self, count: u32, priority: u32) -> Result<(), u64> {
        let pending = self.pending.checked_add(count).ok_or(EAGAIN)?;
        if self.used > 0 && self.batches[self.used - 1].1 == priority {
            self.batches[self.used - 1].0 += count;
        } else {
            *self.batches.get_mut(self.used).ok_or(EAGAIN)? = (count, priority);
            self.used += 1;
        }
        self.pending = pending;
        self.prio = self.batches[0].1;
        Ok(())
    }

    fn served(&mut self) {
        self.pending -= 1;
        self.batches[0].0 -= 1;
        if self.batches[0].0 == 0 {
            self.batches.copy_within(1..self.used, 0);
            self.used -= 1;
            self.prio = self.batches[0].1;
        }
    }

    fn upcall_qos(&self) -> u32 {
        // Compact pthread priorities encode a one-hot class in bits 8..13.
        // The upcall takes the tier number. Preserve K01 raw tier requests.
        let class = (self.prio >> 8) & 0x3f;
        if class.is_power_of_two() {
            class.trailing_zeros() + 1
        } else {
            self.prio & WQ_FLAG_THREAD_PRIO_MASK
        }
    }

    pub fn live(&self) -> usize {
        self.threads.iter().flatten().count()
    }
    pub fn idle(&self) -> usize {
        self.threads.iter().flatten().filter(|t| t.idle).count()
    }
    fn find(&self, tid: Tid) -> Option<usize> {
        self.threads
            .iter()
            .position(|t| t.is_some_and(|t| t.tid == tid))
    }
}

pub struct Process {
    #[cfg(feature = "drop-waiter")]
    pub dropped_waiter: bool,
    reg: Option<Registration>,
    keys: [Option<(u64, u32)>; ULOCK_KEYS],
    waits: [Option<waits::Waiter>; ULOCK_KEYS],
    overrides: [Option<control::Override>; ULOCK_KEYS],
    policies: [Option<control::Policy>; ULOCK_KEYS],
    credits: [(u32, u32); ULOCK_KEYS],
    pub wq: Workq,
}

fn result(f: &mut TrapFrame, r: Result<u64, u64>) -> Outcome {
    match r {
        Ok(v) => ok(f, v),
        Err(e) => err(f, e),
    }
    Outcome::Resume
}
fn ok(f: &mut TrapFrame, v: u64) {
    f.spsr_el1 &= !SPSR_C;
    f.x[0] = v;
    f.x[1] = 0;
}

fn err(f: &mut TrapFrame, e: u64) {
    f.spsr_el1 |= SPSR_C;
    f.x[0] = e;
    f.x[1] = 0;
}

fn unsupported(f: &mut TrapFrame, what: &'static str) -> Outcome {
    err(f, ENOSYS);
    Outcome::Unsupported(what)
}

/// ulock error: `-errno` with C clear under `ULF_NO_ERRNO`.
fn ulerr(f: &mut TrapFrame, flags: u32, e: u64) -> Outcome {
    if flags & ULF_NO_ERRNO != 0 {
        ok(f, (e as i64).wrapping_neg() as u64);
    } else {
        err(f, e);
    }
    Outcome::Resume
}

/// What a ulock opcode means here.
struct Op {
    size: u64,
    unfair: bool,
}

fn ulock_op(opcode: u32) -> Result<Op, Option<&'static str>> {
    match opcode {
        UL_COMPARE_AND_WAIT => Ok(Op {
            size: 4,
            unfair: false,
        }),
        UL_UNFAIR_LOCK => Ok(Op {
            size: 4,
            unfair: true,
        }),
        UL_COMPARE_AND_WAIT64 => Ok(Op {
            size: 8,
            unfair: false,
        }),
        // Shared variants key by memory object, not address: needs a shared
        // memory model (no multi-process yet).
        UL_COMPARE_AND_WAIT_SHARED | UL_COMPARE_AND_WAIT64_SHARED | UL_UNFAIR_LOCK64_SHARED => {
            Err(Some("ulock_shared"))
        }
        _ => Err(None),
    }
}

impl Default for Process {
    fn default() -> Self {
        Self::new(4)
    }
}

impl Process {
    /// `max_wq_threads` is the workqueue pool cap (at most [`WQ_SLOTS`]).
    pub fn new(max_wq_threads: usize) -> Self {
        assert!(max_wq_threads > 0 && max_wq_threads <= WQ_SLOTS);
        Self {
            #[cfg(feature = "drop-waiter")]
            dropped_waiter: false,
            reg: None,
            keys: [None; ULOCK_KEYS],
            waits: [None; ULOCK_KEYS],
            overrides: [None; ULOCK_KEYS],
            policies: [None; ULOCK_KEYS],
            credits: [(0, 0); ULOCK_KEYS],
            wq: Workq {
                opened: false,
                pending: 0,
                prio: 0,
                batches: [(0, 0); WQ_SLOTS],
                used: 0,
                manager_prio: 0,
                serialno_offset: 0,
                max_threads: max_wq_threads,
                threads: [None; WQ_SLOTS],
            },
        }
    }

    pub fn registration(&self) -> Option<Registration> {
        self.reg
    }

    /// Serve one call for the current thread. `f` is the current thread's
    /// live frame; `x16` holds the number.
    pub fn dispatch<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
    ) -> Outcome {
        let a = [f.x[0], f.x[1], f.x[2], f.x[3], f.x[4], f.x[5]];
        match f.x[16] {
            sys::BSDTHREAD_REGISTER => self.register(env, f, a),
            sys::BSDTHREAD_CREATE => self.create(env, f, a),
            sys::BSDTHREAD_TERMINATE => self.terminate(env, f, a),
            sys::THREAD_SELFID => {
                ok(f, env.threads.current());
                Outcome::Resume
            }
            sys::ULOCK_WAIT => {
                self.ulock_wait(env, f, a[0] as u32, a[1], a[2], a[3] as u32 as u64 * 1000)
            }
            sys::ULOCK_WAIT2 => self.ulock_wait(env, f, a[0] as u32, a[1], a[2], a[3]),
            sys::ULOCK_WAKE => self.ulock_wake(env, f, a[0] as u32, a[1], a[2]),
            sys::WORKQ_OPEN => {
                if self.reg.is_none() {
                    err(f, EINVAL);
                } else {
                    self.wq.opened = true;
                    ok(f, 0);
                }
                Outcome::Resume
            }
            sys::WORKQ_KERNRETURN => self.kernreturn(env, f, a),
            sys::BSDTHREAD_CTL => result(f, self.control(env.threads.current(), env.ports, a)),
            sys::PTHREAD_KILL => unsupported(f, "pthread_kill"),
            sys::PTHREAD_SIGMASK => unsupported(f, "pthread_sigmask"),
            sys::DISABLE_THREADSIGNAL => unsupported(f, "disable_threadsignal"),
            sys::PTHREAD_MARKCANCEL => result(f, self.mark(env.threads, env.ports, a[0] as u32)),
            sys::PTHREAD_CANCELED => result(f, self.canceled(env.threads.current(), a[0] as u32)),
            sys::SEMWAIT_SIGNAL => self.semwait(env, f, a),
            _ => Outcome::NotMine,
        }
    }

    // ---- bsdthread_register ------------------------------------------------

    fn register<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
        a: [u64; 6],
    ) -> Outcome {
        use pth::reg::*;
        let (threadstart, wqthread) = (a[0], a[1]);
        let pthsize = a[2] as u32 as i32;
        let (data, data_size, dq_offset) = (a[3], a[4], a[5]);
        if pthsize < 0 || pthsize as u64 > pth::MAX_PTHREAD_SIZE {
            err(f, EINVAL);
            return Outcome::Resume;
        }
        let pthsize = pthsize as u64;
        let mut r = Registration {
            threadstart,
            wqthread,
            pthsize,
            dispatch_queue_offset: dq_offset,
            ..Registration::default()
        };
        let mut sz = 0;
        if data != 0 {
            if data_size < 8 {
                err(f, EINVAL);
                return Outcome::Resume;
            }
            sz = data_size.min(SIZE);
            let m = &*env.mem;
            let rd32 = |off: u64| {
                if off + 4 <= sz {
                    m.read_u32(data + off)
                } else {
                    Ok(0)
                }
            };
            let rd64 = |off: u64| {
                if off + 8 <= sz {
                    m.read_u64(data + off)
                } else {
                    Ok(0)
                }
            };
            let read = (|| {
                let version = rd64(VERSION)?;
                Ok::<_, crate::env::Fault>((
                    version,
                    rd64(DISPATCH_QUEUE_OFFSET)?,
                    rd32(TSD_OFFSET)?,
                    rd32(RETURN_TO_KERNEL_OFFSET)?,
                    rd32(MACH_THREAD_SELF_OFFSET)?,
                    rd32(WQ_QUANTUM_EXPIRY_OFFSET)?,
                ))
            })();
            let Ok((version, dq, tsd, rtk, mts, wqe)) = read else {
                err(f, EFAULT);
                return Outcome::Resume;
            };
            if version != data_size {
                err(f, EINVAL);
                return Outcome::Resume;
            }
            r.dispatch_queue_offset = dq;
            r.tsd_offset = tsd;
            r.return_to_kernel_offset = rtk;
            r.mach_thread_self_offset = mts;
            r.wq_quantum_expiry_offset = wqe;
        }
        if self.reg.is_some() {
            err(f, EINVAL);
            return Outcome::Resume;
        }
        // Offsets must leave one 8-byte TSD slot inside the pthread_t.
        let max = if pthsize >= 8 && (r.tsd_offset as u64) <= pthsize - 8 {
            pthsize - r.tsd_offset as u64 - 8
        } else {
            r.tsd_offset = 0;
            0
        };
        if r.dispatch_queue_offset > max {
            r.dispatch_queue_offset = 0;
        }
        for o in [
            &mut r.return_to_kernel_offset,
            &mut r.mach_thread_self_offset,
            &mut r.wq_quantum_expiry_offset,
        ] {
            if *o as u64 > max {
                *o = 0;
            }
        }
        if data != 0 {
            let m = &mut *env.mem;
            let mut put = || {
                let w64 = |m: &mut M, off: u64, v: u64| {
                    if off + 8 <= sz {
                        m.write_u64(data + off, v)
                    } else {
                        Ok(())
                    }
                };
                let w32 = |m: &mut M, off: u64, v: u32| {
                    if off + 4 <= sz {
                        m.write_u32(data + off, v)
                    } else {
                        Ok(())
                    }
                };
                w64(m, VERSION, SIZE)?;
                // Unspecified: no main-thread QoS on one vCPU.
                w64(m, MAIN_QOS, ctl::DEFAULT as u64)?;
                // No hint: libpthread allocates stacks itself with mmap.
                w64(m, STACK_ADDR_HINT, 0)?;
                w32(m, MUTEX_DEFAULT_POLICY, 0)?;
                w32(m, TSD_OFFSET, r.tsd_offset)
            };
            if put().is_err() {
                err(f, EINVAL);
                return Outcome::Resume;
            }
        }
        self.reg = Some(r);
        ok(f, pth::TIROL_FEATURES as u64);
        Outcome::Resume
    }

    // ---- bsdthread_create / terminate ---------------------------------------

    fn create<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
        a: [u64; 6],
    ) -> Outcome {
        use pth::*;
        let (func, arg, stack, pthread) = (a[0], a[1], a[2], a[3]);
        let mut flags = a[4] as u32;
        let Some(r) = self.reg else {
            err(f, EINVAL);
            return Outcome::Resume;
        };
        if flags & PTHREAD_START_CUSTOM == 0 {
            err(f, EINVAL);
            return Outcome::Resume;
        }
        if flags & PTHREAD_START_SUSPENDED != 0 {
            return unsupported(f, "bsdthread_suspended");
        }
        // PTHREAD_START_SETSCHED / QOSCLASS: accepted; one vCPU with a FIFO
        // run queue has no priorities to apply them to.
        let mut tpidrro = 0;
        if r.tsd_offset != 0 {
            tpidrro = pthread.wrapping_add(r.tsd_offset as u64);
            flags |= PTHREAD_START_TSD_BASE_SET;
        }
        let mut nf = TrapFrame::new_user(r.threadstart, stack);
        nf.x[0] = pthread;
        nf.x[2] = func;
        nf.x[3] = arg;
        nf.x[4] = stack;
        nf.x[5] = flags as u64;
        let Some(tid) = env.threads.spawn(nf, tpidrro) else {
            err(f, ENOMEM);
            return Outcome::Resume;
        };
        let Some(port) = env.ports.thread_port(tid) else {
            env.threads.discard(tid);
            err(f, EAGAIN);
            return Outcome::Resume;
        };
        env.threads.frame_mut(tid).x[1] = port as u64;
        if r.tsd_offset != 0 && r.mach_thread_self_offset != 0 {
            let slot = tpidrro.wrapping_add(r.mach_thread_self_offset as u64);
            if env.mem.write_u64(slot, port as u64).is_err() {
                env.threads.discard(tid);
                env.ports.deallocate(port);
                err(f, EFAULT);
                return Outcome::Resume;
            }
        }
        if flags & pth::PTHREAD_START_QOSCLASS != 0
            && self
                .set_priority(tid, flags & pth::PTHREAD_START_QOSCLASS_MASK)
                .is_err()
        {
            env.threads.discard(tid);
            env.ports.deallocate(port);
            err(f, ENOMEM);
            return Outcome::Resume;
        }
        ok(f, pthread);
        Outcome::Resume
    }

    fn terminate<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
        a: [u64; 6],
    ) -> Outcome {
        let (stack, size, port, sem) = (a[0], a[1], a[2] as u32, a[3] as u32);
        if sem != 0 {
            // Signalling a Mach semaphore on exit needs F04 semaphores.
            return unsupported(f, "bsdthread_terminate_sem");
        }
        let me = env.threads.current();
        if let Some(i) = self.wq.find(me) {
            let t = self.wq.threads[i].take().unwrap();
            env.vm.unmap(t.base, t.len);
        } else if stack != 0 && size != 0 {
            // A failed unmap is ignored, as xnu does.
            env.vm.unmap(stack, size);
        }
        if port != 0 {
            env.ports.deallocate(port);
        }
        self.forget(me);
        env.threads.exit_current();
        Outcome::ThreadExit
    }

    // ---- ulock ----------------------------------------------------------------

    fn key_opcode(&mut self, threads: &impl Threads, addr: u64) -> Option<u32> {
        let mut found = None;
        for k in self.keys.iter_mut() {
            if let Some((a, op)) = *k {
                if threads.waiters(a) == 0 {
                    *k = None;
                } else if a == addr {
                    found = Some(op);
                }
            }
        }
        found
    }

    fn ulock_wait<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
        operation: u32,
        addr: u64,
        value: u64,
        timeout: u64,
    ) -> Outcome {
        let opcode = operation & UL_OPCODE_MASK;
        let flags = operation & !UL_OPCODE_MASK;
        if flags & ULF_WAIT_MASK != flags {
            return ulerr(f, flags, EINVAL);
        }
        let op = match ulock_op(opcode) {
            Ok(op) => op,
            Err(Some(what)) => return unsupported(f, what),
            Err(None) => return ulerr(f, flags, EINVAL),
        };
        if addr == 0 || addr & (op.size - 1) != 0 {
            return ulerr(f, flags, EINVAL);
        }
        let existing = self.key_opcode(&*env.threads, addr);
        if existing.is_some_and(|o| o != opcode) {
            return ulerr(f, flags, EDOM);
        }
        let cur = if op.size == 4 {
            env.mem.read_u32(addr).map(|v| v as u64)
        } else {
            env.mem.read_u64(addr)
        };
        let Ok(cur) = cur else {
            return ulerr(f, flags, EFAULT);
        };
        let want = if op.size == 4 {
            value as u32 as u64
        } else {
            value
        };
        if cur != want {
            // Changed: do not block; report the other waiters.
            ok(f, env.threads.waiters(addr) as u64);
            return Outcome::Resume;
        }
        if op.unfair {
            let name = (cur as u32) | 0x3;
            if name != u32::MAX && env.ports.port_thread(name).is_none() {
                return ulerr(f, flags, EOWNERDEAD);
            }
        }
        let deadline = if flags & ULF_DEADLINE != 0 {
            if timeout <= env.clock.now_ns() {
                return ulerr(f, flags, ETIMEDOUT);
            }
            Some(timeout)
        } else if timeout != 0 {
            Some(env.clock.now_ns().saturating_add(timeout))
        } else {
            None
        };
        if existing.is_none() {
            let Some(slot) = self.keys.iter_mut().find(|k| k.is_none()) else {
                return ulerr(f, flags, ENOMEM);
            };
            *slot = Some((addr, opcode));
        }
        self.block(env.threads, f, addr, flags, deadline)
    }

    fn ulock_wake<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
        operation: u32,
        addr: u64,
        wake_value: u64,
    ) -> Outcome {
        let opcode = operation & UL_OPCODE_MASK;
        let flags = operation & !UL_OPCODE_MASK;
        let op = match ulock_op(opcode) {
            Ok(op) => op,
            Err(Some(what)) => return unsupported(f, what),
            Err(None) => return ulerr(f, flags, EINVAL),
        };
        if flags & ULF_WAKE_MASK != flags
            || (flags & ULF_WAKE_THREAD != 0 && (flags & ULF_WAKE_ALL != 0 || op.unfair))
            || (flags & ULF_WAKE_ALLOW_NON_OWNER != 0 && !op.unfair)
            || addr == 0
            || addr & (op.size - 1) != 0
        {
            return ulerr(f, flags, EINVAL);
        }
        if flags & ULF_WAKE_THREAD != 0 && !env.threads.targeted_wake() {
            // F03 v0 wakes only the oldest waiter.
            return unsupported(f, "ulock_wake_thread");
        }
        let only = if flags & ULF_WAKE_THREAD != 0 {
            match env.ports.port_thread(wake_value as u32) {
                Some(t) if t != env.threads.current() => Some(t),
                _ => return ulerr(f, flags, ESRCH),
            }
        } else {
            None
        };
        if env.threads.waiters(addr) == 0 {
            return ulerr(f, flags, ENOENT);
        }
        if cfg!(feature = "drop-waiter") {
            // NEGATIVE CONTROL: claim success, wake nobody.
            #[cfg(feature = "drop-waiter")]
            {
                self.dropped_waiter = true;
            }
            ok(f, 0);
            return Outcome::Resume;
        }
        let all = flags & ULF_WAKE_ALL != 0;
        let mut woke = 0;
        while let Some(t) = self.wake(env.threads, addr, only) {
            woke += 1;
            // Each woken waiter returns the waiters still left behind it.
            let left = env.threads.waiters(addr) as u64;
            ok(env.threads.frame_mut(t), left);
            if !all {
                break;
            }
        }
        if woke == 0 {
            // ULF_WAKE_THREAD named a thread that is not waiting here.
            return ulerr(f, flags, ENOENT);
        }
        ok(f, 0);
        Outcome::Resume
    }

    // ---- workqueue ----------------------------------------------------------

    fn kernreturn<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
        a: [u64; 6],
    ) -> Outcome {
        let (options, arg2, arg3) = (a[0] as u32, a[2] as u32 as i32, a[3] as u32);
        if self.reg.is_none() {
            err(f, EINVAL);
            return Outcome::Resume;
        }
        match options {
            WQOPS_QUEUE_NEWSPISUPP => {
                self.wq.serialno_offset = arg2 as u32 as u64;
                ok(f, 0);
            }
            WQOPS_QUEUE_REQTHREADS => {
                if !self.wq.opened || arg2 <= 0 || arg2 > u16::MAX as i32 {
                    err(f, EINVAL);
                    return Outcome::Resume;
                }
                let priority = if arg3 == 0 {
                    self.qos(env.threads.current())
                } else {
                    arg3
                };
                if let Err(e) = self.wq.enqueue(arg2 as u32, priority) {
                    err(f, e);
                    return Outcome::Resume;
                }
                self.serve_requests(env);
                ok(f, 0);
            }
            WQOPS_SET_EVENT_MANAGER_PRIORITY => {
                // Recorded only: there is no event manager thread until K04.
                self.wq.manager_prio = a[2];
                ok(f, 0);
            }
            WQOPS_SHOULD_NARROW => {
                if self.wq.find(env.threads.current()).is_none() {
                    err(f, EINVAL);
                } else {
                    // Policy: never narrow; the pool cap already bounds it.
                    ok(f, 0);
                }
            }
            WQOPS_THREAD_RETURN => return self.thread_return(env, f),
            WQOPS_QUEUE_REQTHREADS2 => return unsupported(f, "workq_reqthreads2"),
            WQOPS_THREAD_KEVENT_RETURN => return unsupported(f, "workq_kevent_return"),
            WQOPS_THREAD_WORKLOOP_RETURN => return unsupported(f, "workq_workloop_return"),
            WQOPS_SETUP_DISPATCH => return unsupported(f, "workq_setup_dispatch"),
            _ => err(f, EINVAL),
        }
        Outcome::Resume
    }

    fn upcall_frame(&self, t: &WqThread, reuse: bool) -> (TrapFrame, u64) {
        let r = self.reg.unwrap_or_default();
        let guard = t.len - (pth::PTH_DEFAULT_STACKSIZE + pth::PTHREAD_T_OFFSET + r.pthsize);
        let stack_bottom = t.base + guard;
        let self_ = stack_bottom + pth::PTH_DEFAULT_STACKSIZE + pth::PTHREAD_T_OFFSET;
        let top = self_ & !15;
        let mut flags = WQ_FLAG_THREAD_NEWSPI | WQ_FLAG_THREAD_PRIO_QOS | self.wq.upcall_qos();
        let mut tpidrro = 0;
        if r.tsd_offset != 0 {
            tpidrro = self_ + r.tsd_offset as u64;
            flags |= WQ_FLAG_THREAD_TSD_BASE_SET;
        }
        if reuse {
            flags |= WQ_FLAG_THREAD_REUSE;
        }
        let mut f = TrapFrame::new_user(r.wqthread, top);
        f.x[0] = self_;
        f.x[1] = t.port as u64;
        f.x[2] = stack_bottom;
        f.x[3] = 0; // no kevent list (K04)
        f.x[4] = flags as u64;
        f.x[5] = 0;
        (f, tpidrro)
    }

    /// Hand pending requests to idle threads, then to new ones up to the cap.
    fn serve_requests<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
    ) {
        while self.wq.pending > 0 {
            if let Some(i) = self
                .wq
                .threads
                .iter()
                .position(|t| t.is_some_and(|t| t.idle))
            {
                let mut t = self.wq.threads[i].unwrap();
                if self.set_priority(t.tid, self.wq.prio).is_err() {
                    return;
                }
                t.idle = false;
                self.wq.threads[i] = Some(t);
                let (nf, _) = self.upcall_frame(&t, true);
                *env.threads.frame_mut(t.tid) = nf;
                env.threads.unpark(t.tid);
                self.wq.served();
                continue;
            }
            if self.wq.live() >= self.wq.max_threads {
                return;
            }
            let Some(i) = self.wq.threads.iter().position(|t| t.is_none()) else {
                return;
            };
            if !self.spawn_wq(env, i) {
                return;
            }
            self.wq.served();
        }
    }

    fn spawn_wq<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        i: usize,
    ) -> bool {
        let r = self.reg.unwrap_or_default();
        let page = env.vm.page_size();
        let body = pth::PTH_DEFAULT_STACKSIZE + pth::PTHREAD_T_OFFSET + r.pthsize;
        // Round the whole mapping to pages; the slack goes below the stack as
        // extra guard so that self + pthsize ends the mapping.
        let len = (page + body).div_ceil(page) * page;
        let Some(base) = env.vm.map_stack(len, len - body) else {
            return false;
        };
        let mut t = WqThread {
            tid: 0,
            port: 0,
            base,
            len,
            idle: false,
        };
        let (nf, tpidrro) = self.upcall_frame(&t, false);
        let Some(tid) = env.threads.spawn(nf, tpidrro) else {
            env.vm.unmap(base, len);
            return false;
        };
        let Some(port) = env.ports.thread_port(tid) else {
            env.threads.discard(tid);
            env.vm.unmap(base, len);
            return false;
        };
        if self.set_priority(tid, self.wq.prio).is_err() {
            env.ports.deallocate(port);
            env.threads.discard(tid);
            env.vm.unmap(base, len);
            return false;
        }
        t.tid = tid;
        t.port = port;
        env.threads.frame_mut(tid).x[1] = port as u64;
        self.wq.threads[i] = Some(t);
        true
    }

    fn thread_return<T: Threads, P: Ports, M: UserMem, V: Vm>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
    ) -> Outcome {
        let me = env.threads.current();
        let Some(i) = self.wq.find(me) else {
            err(f, EINVAL);
            return Outcome::Resume;
        };
        let t = self.wq.threads[i].unwrap();
        if self.wq.pending > 0 {
            self.set_priority(me, self.wq.prio)
                .expect("existing worker");
            let (nf, _) = self.upcall_frame(&t, true);
            self.wq.served();
            *f = nf;
            return Outcome::Resume;
        }
        self.wq.threads[i] = Some(WqThread { idle: true, ..t });
        env.threads.park_current();
        Outcome::Blocked
    }
}
