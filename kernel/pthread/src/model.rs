//! Seeded host model: small multi-threaded user programs run against the real
//! K01 calls on F03 with a port stand-in, one vCPU, with seeded preemption.
//!
//! User code is a tiny load/store ISA whose whole thread state is the
//! [`TrapFrame`]: `x0..x30`, `sp_el0`, the pc in `elr_el1` and the C flag in
//! `spsr_el1`. `Svc` traps exactly as `svc #0x80` does: the number in x16,
//! ELR already past the instruction, the result in x0 and C. So a woken
//! waiter, a reused workqueue thread or a new thread resumes only from what
//! the kernel left in its frame. Each instruction is one atomic step
//! (`Cas32`, `Swp32` and `Fadd32` model LDAXR/STLXR loops that succeed), and
//! the scheduler may preempt after any step.
//!
//! The mutex is an os_unfair_lock-style word on `UL_UNFAIR_LOCK` (owner
//! port name, bit 0 clear when there may be waiters), the condition variable
//! a sequence word on `UL_COMPARE_AND_WAIT`, join an exit gate word the
//! exiting thread sets and wakes, and thread-specific data a slot at
//! TPIDRRO_EL0. Output lines model `write(1, ...)`.

use std::cell::RefCell;
use std::fmt::Write as _;

use crate::abi::{pth, sys, ulock::*, wq::*};
use crate::env::{Fault, Ports, Threads, Tid, UserMem, Vm};
use crate::process::{Env, Outcome, Process};
use crate::stubs::ports::StubPorts;
use crate::threads::{F03Threads, Next};
use tirol_traps::frame::SPSR_C;
use tirol_traps::TrapFrame;

// ---- user address space ------------------------------------------------------

pub const PAGE: u64 = 16 * 1024;
const TEXT: u64 = 0x1_0000_0000;
pub const DATA: u64 = 0x2_0000_0000;
const DATA_LEN: u64 = 0x20_0000;
const VM_BASE: u64 = 0x3_0000_0000;

const MUTEX: u64 = DATA;
const COND: u64 = DATA + 4;
const TURN: u64 = DATA + 8;
const COUNTER: u64 = DATA + 12;
const JOBS: u64 = DATA + 16;
const REG: u64 = DATA + 0x100;

const PTHSIZE: u64 = 0x1000;
const TSD_OFF: u64 = 0xe0;
/// libpthread `_PTHREAD_TSD_SLOT_MACH_THREAD_SELF`.
const MTS_SLOT: u64 = 3;
/// The pthread_key_t the program uses.
const KEY: u64 = 10;
const GATE: u64 = 0x10;

pub const THREADS: u64 = 8;
pub const ITERS: u64 = 50;
pub const WQ_JOBS: u64 = 6;
pub const WQ_POOL: usize = 4;

const fn pth_addr(i: u64) -> u64 {
    DATA + 0x10000 + i * 0x1000
}
const fn stack_top(i: u64) -> u64 {
    DATA + 0x110000 + i * 0x10000
}
const MAIN: u64 = THREADS; // index of main's pthread and stack

/// Mapped regions; `guard` bytes at the base are inaccessible.
struct Region {
    base: u64,
    guard: u64,
    data: Vec<u8>,
}

pub struct Mem {
    regions: Vec<Region>,
    next: u64,
}

impl Default for Mem {
    fn default() -> Self {
        Self::new()
    }
}

impl Mem {
    pub fn new() -> Self {
        let mut m = Mem {
            regions: Vec::new(),
            next: VM_BASE,
        };
        m.regions.push(Region {
            base: DATA,
            guard: 0,
            data: vec![0; DATA_LEN as usize],
        });
        m
    }
    fn at(&self, va: u64, n: u64) -> Result<(usize, usize), Fault> {
        for (i, r) in self.regions.iter().enumerate() {
            let end = r.base + r.data.len() as u64;
            if va >= r.base + r.guard && va.checked_add(n).is_some_and(|e| e <= end) {
                return Ok((i, (va - r.base) as usize));
            }
        }
        Err(Fault)
    }
    pub fn mapped(&self) -> usize {
        self.regions.len()
    }
}

impl UserMem for Mem {
    fn read_u32(&self, va: u64) -> Result<u32, Fault> {
        let (i, o) = self.at(va, 4)?;
        Ok(u32::from_le_bytes(
            self.regions[i].data[o..o + 4].try_into().unwrap(),
        ))
    }
    fn read_u64(&self, va: u64) -> Result<u64, Fault> {
        let (i, o) = self.at(va, 8)?;
        Ok(u64::from_le_bytes(
            self.regions[i].data[o..o + 8].try_into().unwrap(),
        ))
    }
    fn write_u32(&mut self, va: u64, v: u32) -> Result<(), Fault> {
        let (i, o) = self.at(va, 4)?;
        self.regions[i].data[o..o + 4].copy_from_slice(&v.to_le_bytes());
        Ok(())
    }
    fn write_u64(&mut self, va: u64, v: u64) -> Result<(), Fault> {
        let (i, o) = self.at(va, 8)?;
        self.regions[i].data[o..o + 8].copy_from_slice(&v.to_le_bytes());
        Ok(())
    }
}

impl Vm for Mem {
    fn map_stack(&mut self, len: u64, guard: u64) -> Option<u64> {
        if len % PAGE != 0 || guard > len {
            return None;
        }
        let base = self.next;
        self.next += len + PAGE;
        self.regions.push(Region {
            base,
            guard,
            data: vec![0; len as usize],
        });
        Some(base)
    }
    fn unmap(&mut self, va: u64, len: u64) -> bool {
        let n = self.regions.len();
        self.regions
            .retain(|r| !(r.base == va && r.data.len() as u64 == len));
        n != self.regions.len()
    }
    fn page_size(&self) -> u64 {
        PAGE
    }
}

// ---- user ISA ------------------------------------------------------------------

type R = u8;
const SP: R = 31;

#[derive(Clone, Copy, Debug)]
#[allow(clippy::enum_variant_names)]
enum I {
    Li(R, u64),
    La(R, &'static str),
    Mov(R, R),
    AddI(R, R, i64),
    ShlI(R, R, u32),
    Add(R, R, R),
    AndI(R, R, u64),
    Ld32(R, R, i64),
    St32(R, R, i64),
    Ld64(R, R, i64),
    St64(R, R, i64),
    /// rd = old [ra]; if old == re then [ra] = rn. One atomic step.
    Cas32(R, R, R, R),
    /// rd = old [ra]; [ra] = rs.
    Swp32(R, R, R),
    /// rd = old [ra]; [ra] += imm.
    Fadd32(R, R, u32),
    /// rd = TPIDRRO_EL0.
    Mrs(R),
    B(&'static str),
    Beq(R, R, &'static str),
    Bne(R, R, &'static str),
    Bz(R, &'static str),
    Bnz(R, &'static str),
    /// Branch if x as i64 < 0 (a ULF_NO_ERRNO error).
    Bneg(R, &'static str),
    /// Branch if C is set (errno return).
    Bcs(&'static str),
    Bl(&'static str),
    Blr(R),
    Ret,
    Push(R),
    Pop(R),
    Waiters(R, u64),
    Svc,
    /// Write a line; `{d}`/`{x}` take the listed registers in order.
    Out(&'static str, R, R),
    Fail(&'static str),
    /// Process exit (main only).
    Halt,
}

struct Prog {
    code: Vec<I>,
    labels: Vec<(&'static str, usize)>,
}

impl Prog {
    fn new() -> Self {
        Prog {
            code: Vec::new(),
            labels: Vec::new(),
        }
    }
    fn l(&mut self, name: &'static str) -> &mut Self {
        assert!(self.find(name).is_none(), "duplicate label {name}");
        self.labels.push((name, self.code.len()));
        self
    }
    fn i(&mut self, i: I) -> &mut Self {
        self.code.push(i);
        self
    }
    fn find(&self, name: &str) -> Option<usize> {
        self.labels.iter().find(|l| l.0 == name).map(|l| l.1)
    }
    fn addr(&self, name: &str) -> u64 {
        TEXT + 4 * self.find(name).unwrap_or_else(|| panic!("no label {name}")) as u64
    }
    fn svc(&mut self, nr: u64) -> &mut Self {
        self.i(I::Li(16, nr)).i(I::Svc)
    }
}

use I::*;

/// lock, unlock, cond_wait, cond_broadcast, thread start and the failure
/// label, shared by both programs.
fn runtime(p: &mut Prog) {
    // lock(x0 = lock word). Uses x9..x15.
    p.l("lock")
        .i(Mov(15, 0))
        .i(Mrs(9))
        .i(Ld64(10, 9, (MTS_SLOT * 8) as i64))
        .i(Li(12, 0));
    p.l("lock_try")
        .i(Cas32(11, 15, 12, 10))
        .i(Beq(11, 12, "lock_got"));
    p.l("lock_cont").i(AndI(13, 11, 1)).i(Bz(13, "lock_wait"));
    p.i(AndI(13, 11, !1))
        .i(Cas32(14, 15, 11, 13))
        .i(Bne(14, 11, "lock_reload"))
        .i(Mov(11, 13));
    p.l("lock_wait")
        .i(Li(0, (UL_UNFAIR_LOCK | ULF_NO_ERRNO) as u64))
        .i(Mov(1, 15))
        .i(Mov(2, 11))
        .i(Li(3, 0))
        .svc(sys::ULOCK_WAIT)
        .i(Bneg(0, "fail_lock"))
        // After sleeping, take the lock marked "maybe waiters".
        .i(AndI(10, 10, !1))
        .i(B("lock_try"));
    p.l("lock_reload")
        .i(Ld32(11, 15, 0))
        .i(Bz(11, "lock_try"))
        .i(B("lock_cont"));
    p.l("lock_got").i(Ret);

    // unlock(x0 = lock word).
    p.l("unlock")
        .i(Mov(15, 0))
        .i(Li(12, 0))
        .i(Swp32(11, 15, 12))
        .i(Bz(11, "fail_unlock"));
    p.i(AndI(13, 11, 1)).i(Bnz(13, "unlock_done"));
    p.i(Li(0, (UL_UNFAIR_LOCK | ULF_NO_ERRNO) as u64))
        .i(Mov(1, 15))
        .i(Li(2, 0))
        .svc(sys::ULOCK_WAKE)
        .i(Li(9, (-2i64) as u64)) // -ENOENT: the waiter already left
        .i(Beq(0, 9, "unlock_done"))
        .i(Bnz(0, "fail_wake"));
    p.l("unlock_done").i(Ret);

    // cond_wait(x0 = cond, x1 = mutex held).
    p.l("cond_wait")
        .i(Push(30))
        .i(Push(21))
        .i(Push(22))
        .i(Push(23))
        .i(Mov(21, 0))
        .i(Mov(22, 1))
        .i(Ld32(23, 21, 0))
        .i(Mov(0, 22))
        .i(Bl("unlock"))
        .i(Li(0, (UL_COMPARE_AND_WAIT | ULF_NO_ERRNO) as u64))
        .i(Mov(1, 21))
        .i(Mov(2, 23))
        .i(Li(3, 0))
        .svc(sys::ULOCK_WAIT)
        .i(Bneg(0, "fail_cond"))
        .i(Mov(0, 22))
        .i(Bl("lock"))
        .i(Pop(23))
        .i(Pop(22))
        .i(Pop(21))
        .i(Pop(30))
        .i(Ret);

    // cond_broadcast(x0 = cond) / wake_all(x0 = word): bump, wake everyone.
    p.l("cond_broadcast").i(Fadd32(9, 0, 1));
    p.l("wake_all")
        .i(Mov(1, 0))
        .i(Li(
            0,
            (UL_COMPARE_AND_WAIT | ULF_WAKE_ALL | ULF_NO_ERRNO) as u64,
        ))
        .i(Li(2, 0))
        .svc(sys::ULOCK_WAKE)
        .i(Li(9, (-2i64) as u64))
        .i(Beq(0, 9, "wake_done"))
        .i(Bnz(0, "fail_wake"));
    p.l("wake_done").i(Ret);

    // _pthread_start(x0 self, x1 kport, x2 fun, x3 arg, x4 stack, x5 flags).
    p.l("thread_start")
        .i(Li(9, pth::PTHREAD_START_TSD_BASE_SET as u64))
        .i(AndI(10, 5, pth::PTHREAD_START_TSD_BASE_SET as u64))
        .i(Bne(9, 10, "fail_start"))
        .i(Mrs(9))
        .i(AddI(10, 0, TSD_OFF as i64))
        .i(Bne(9, 10, "fail_tsd"))
        .i(Ld64(10, 9, (MTS_SLOT * 8) as i64))
        .i(Bne(10, 1, "fail_port"))
        .i(St64(0, 9, 0)) // TSD[0] = self
        .i(Mov(0, 3))
        .i(Blr(2))
        // Exit: open the join gate, wake joiners, terminate with the port.
        .i(Mrs(9))
        .i(Ld64(19, 9, 0))
        .i(Ld64(20, 9, (MTS_SLOT * 8) as i64))
        .i(Li(10, 1))
        .i(St32(10, 19, GATE as i64))
        .i(AddI(0, 19, GATE as i64))
        .i(Bl("wake_all"))
        .i(Li(0, 0))
        .i(Li(1, 0))
        .i(Mov(2, 20))
        .i(Li(3, 0))
        .svc(sys::BSDTHREAD_TERMINATE)
        .i(Fail("bsdthread_terminate returned"));

    // register(): fill the registration struct and register.
    p.l("register")
        .i(Li(9, REG))
        .i(Li(10, pth::reg::SIZE))
        .i(St64(10, 9, pth::reg::VERSION as i64))
        .i(Li(10, TSD_OFF))
        .i(St32(10, 9, pth::reg::TSD_OFFSET as i64))
        .i(Li(10, MTS_SLOT * 8))
        .i(St32(10, 9, pth::reg::MACH_THREAD_SELF_OFFSET as i64))
        .i(La(0, "thread_start"))
        .i(La(1, "wq_start"))
        .i(Li(2, PTHSIZE))
        .i(Li(3, REG))
        .i(Li(4, pth::reg::SIZE))
        .i(Li(5, 0))
        .svc(sys::BSDTHREAD_REGISTER)
        .i(Bcs("fail_register"))
        .i(Mov(9, 0))
        .i(Out("register features={x}", 9, 0))
        .i(Ret);

    for (l, m) in [
        ("fail_lock", "lock wait error"),
        ("fail_unlock", "unlock of a free lock"),
        ("fail_wake", "ulock_wake error"),
        ("fail_cond", "cond wait error"),
        ("fail_start", "start flags lack TSD_BASE_SET"),
        ("fail_tsd", "TPIDRRO_EL0 is not self+tsd_offset"),
        ("fail_port", "mach_thread_self slot is not the thread port"),
        ("fail_register", "bsdthread_register failed"),
        ("fail", "program check failed"),
    ] {
        p.l(l).i(Fail(m));
    }
}

// The harness observes enqueue before issuing the competing call. The
// seed changes both the preemption rate and the elapsed time per step.
fn probes(cancel: bool) -> Prog {
    use crate::abi::{ctl, errno::*};
    let mut p = Prog::new();
    p.l("main").i(Bl("register"));
    if !cancel {
        p.i(Li(0, ctl::SET_SELF))
            .i(Li(1, 0x4ff))
            .i(Li(2, 0))
            .i(Li(3, ctl::QOS))
            .svc(sys::BSDTHREAD_CTL)
            .i(Bcs("fail"))
            .i(Li(0, ctl::GET_QOS))
            .i(Li(1, 0))
            .svc(sys::BSDTHREAD_CTL)
            .i(Bcs("fail"))
            .i(Li(9, 0x4ff))
            .i(Bne(0, 9, "fail"))
            .i(Li(0, 1))
            .i(Li(1, MUTEX))
            .i(Li(2, 0))
            .i(Li(3, 3))
            .svc(sys::ULOCK_WAIT)
            .i(Bcs("expired"))
            .i(Fail("timed wait succeeded without wake"));
        p.l("expired")
            .i(Li(9, ETIMEDOUT))
            .i(Bne(0, 9, "fail"))
            .i(Li(0, 7))
            .i(Li(1, 0))
            .i(Li(2, 1))
            .i(Li(3, 1))
            .i(Li(4, 0))
            .i(Li(5, 330))
            .svc(sys::SEMWAIT_SIGNAL)
            .i(Bcs("sem_expired"))
            .i(Fail("semwait succeeded without signal"));
        p.l("sem_expired").i(Li(9, ETIMEDOUT)).i(Bne(0, 9, "fail"));
    }
    p.i(La(0, "peer"))
        .i(Li(1, 0))
        .i(Li(2, stack_top(0)))
        .i(Li(3, pth_addr(0)))
        .i(Li(4, pth::PTHREAD_START_CUSTOM as u64))
        .svc(sys::BSDTHREAD_CREATE)
        .i(Bcs("fail"))
        .i(Li(19, TURN));
    p.l("observe")
        .i(Waiters(9, MUTEX))
        .i(Bnz(9, "compete"))
        .i(Ld32(10, 19, 0))
        .i(Bz(10, "observe"));
    p.l("compete");
    if cancel {
        p.i(Li(9, pth_addr(0) + TSD_OFF))
            .i(Ld64(0, 9, (MTS_SLOT * 8) as i64))
            .svc(sys::PTHREAD_MARKCANCEL)
            .i(Bcs("fail_cancel"))
            .i(Li(20, EINTR));
    } else {
        p.i(Li(0, (ULF_NO_ERRNO | 1) as u64))
            .i(Li(1, MUTEX))
            .i(Li(2, 0))
            .svc(sys::ULOCK_WAKE)
            .i(Li(20, 0))
            .i(Bz(0, "join_peer"))
            .i(Li(9, ENOENT.wrapping_neg()))
            .i(Bne(0, 9, "fail"))
            .i(Li(20, ETIMEDOUT));
    }
    p.l("join_peer")
        .i(Ld32(10, 19, 0))
        .i(Bz(10, "join_peer"))
        .i(AddI(10, 10, -1))
        .i(Bne(10, 20, if cancel { "fail_cancel" } else { "fail" }))
        .i(Out(
            if cancel {
                "cancel EINTR"
            } else {
                "timed semwait qos race"
            },
            0,
            0,
        ))
        .i(Halt);
    p.l("peer")
        .i(Li(0, 1))
        .i(Li(1, MUTEX))
        .i(Li(2, 0))
        .i(Li(3, if cancel { 100_000 } else { 1000 }))
        .svc(sys::ULOCK_WAIT2)
        .i(Bcs("error"))
        .i(Bnz(0, "fail"))
        .i(B("publish"));
    p.l("error").i(Bz(0, "fail"));
    p.l("publish")
        .i(AddI(9, 0, 1))
        .i(Li(10, TURN))
        .i(St32(9, 10, 0))
        .i(Ret);
    p.l("fail_cancel")
        .i(Fail("cancel: blocked waiter did not return EINTR"));
    p.l("wq_start").i(Fail("unexpected upcall"));
    runtime(&mut p);
    p
}

/// Eight pthreads: a mutex-protected counter, a condition-variable turnstile
/// that prints in thread order, thread-specific data, and join.
fn pthread8() -> Prog {
    let mut p = Prog::new();
    p.l("main")
        .i(Bl("register"))
        .i(Mrs(9))
        .i(Li(10, 0xb00))
        .i(St64(10, 9, (KEY * 8) as i64))
        .i(Li(19, 0));
    p.l("create")
        .i(La(0, "worker"))
        .i(Mov(1, 19))
        .i(ShlI(9, 19, 16))
        .i(Li(2, stack_top(0)))
        .i(Add(2, 2, 9))
        .i(ShlI(9, 19, 12))
        .i(Li(3, pth_addr(0)))
        .i(Add(3, 3, 9))
        .i(Li(4, pth::PTHREAD_START_CUSTOM as u64))
        .svc(sys::BSDTHREAD_CREATE)
        .i(Bcs("fail"))
        .i(Bne(0, 3, "fail"))
        .i(AddI(19, 19, 1))
        .i(Li(9, THREADS))
        .i(Bne(19, 9, "create"))
        .i(Li(19, 0));
    p.l("join")
        .i(ShlI(9, 19, 12))
        .i(Li(20, pth_addr(0) + GATE))
        .i(Add(20, 20, 9));
    p.l("join_wait")
        .i(Ld32(9, 20, 0))
        .i(Bnz(9, "joined"))
        .i(Li(0, (UL_COMPARE_AND_WAIT | ULF_NO_ERRNO) as u64))
        .i(Mov(1, 20))
        .i(Li(2, 0))
        .i(Li(3, 0))
        .svc(sys::ULOCK_WAIT)
        .i(Bneg(0, "fail"))
        .i(B("join_wait"));
    p.l("joined")
        .i(AddI(19, 19, 1))
        .i(Li(9, THREADS))
        .i(Bne(19, 9, "join"))
        .i(Li(9, COUNTER))
        .i(Ld32(10, 9, 0))
        .i(Out("joined={d} counter={d}", 19, 10))
        .i(Mrs(9))
        .i(Ld64(10, 9, (KEY * 8) as i64))
        .i(Out("main tsd={x}", 10, 0))
        .i(Halt);

    // worker(x0 = index)
    p.l("worker")
        .i(Push(30))
        .i(Mov(19, 0))
        .svc(sys::THREAD_SELFID)
        .i(Bcs("fail"))
        .i(Bz(0, "fail"))
        .i(Mrs(20))
        .i(AddI(9, 19, 0xa000))
        .i(St64(9, 20, (KEY * 8) as i64))
        .i(Li(24, ITERS));
    p.l("count")
        .i(Li(0, MUTEX))
        .i(Bl("lock"))
        .i(Li(9, COUNTER))
        .i(Ld32(10, 9, 0))
        .i(AddI(10, 10, 1))
        .i(St32(10, 9, 0))
        .i(Li(0, MUTEX))
        .i(Bl("unlock"))
        .i(AddI(24, 24, -1))
        .i(Bnz(24, "count"))
        .i(Li(0, MUTEX))
        .i(Bl("lock"));
    p.l("turn")
        .i(Li(9, TURN))
        .i(Ld32(10, 9, 0))
        .i(Beq(10, 19, "mine"))
        .i(Li(0, COND))
        .i(Li(1, MUTEX))
        .i(Bl("cond_wait"))
        .i(B("turn"));
    p.l("mine")
        .i(Mrs(20))
        .i(Ld64(9, 20, (KEY * 8) as i64))
        .i(Out("thread {d} tsd={x}", 19, 9))
        .i(Li(9, TURN))
        .i(Ld32(10, 9, 0))
        .i(AddI(10, 10, 1))
        .i(St32(10, 9, 0))
        .i(Li(0, COND))
        .i(Bl("cond_broadcast"))
        .i(Li(0, MUTEX))
        .i(Bl("unlock"))
        .i(Pop(30))
        .i(Ret);
    p.l("wq_start").i(Fail("unexpected workqueue thread"));
    runtime(&mut p);
    p
}

/// A workqueue pool: main requests six threads with a pool of four; each
/// upcall counts one job under the mutex, wakes main and returns.
fn workq() -> Prog {
    let mut p = Prog::new();
    p.l("main")
        .i(Bl("register"))
        .svc(sys::WORKQ_OPEN)
        .i(Bcs("fail"))
        .i(Li(0, WQOPS_QUEUE_REQTHREADS as u64))
        .i(Li(1, 0))
        .i(Li(2, WQ_JOBS))
        .i(Li(3, 0x15))
        .svc(sys::WORKQ_KERNRETURN)
        .i(Bcs("fail"));
    p.l("wait")
        .i(Li(19, JOBS))
        .i(Ld32(9, 19, 0))
        .i(Li(10, WQ_JOBS))
        .i(Beq(9, 10, "done"))
        .i(Li(0, (UL_COMPARE_AND_WAIT | ULF_NO_ERRNO) as u64))
        .i(Mov(1, 19))
        .i(Mov(2, 9))
        .i(Li(3, 0))
        .svc(sys::ULOCK_WAIT)
        .i(Bneg(0, "fail"))
        .i(B("wait"));
    p.l("done").i(Out("jobs={d}", 9, 0)).i(Halt);

    // _pthread_wqthread(x0 self, x1 kport, x2 stackbottom, x3 kevents,
    // x4 flags, x5 nkevents)
    p.l("wq_start")
        .i(Li(9, WQ_FLAG_THREAD_TSD_BASE_SET as u64))
        .i(AndI(10, 4, WQ_FLAG_THREAD_TSD_BASE_SET as u64))
        .i(Bne(9, 10, "fail_start"))
        .i(Mrs(9))
        .i(AddI(10, 0, TSD_OFF as i64))
        .i(Bne(9, 10, "fail_tsd"))
        .i(St64(0, 9, 0))
        .i(St64(1, 9, (MTS_SLOT * 8) as i64))
        .i(Li(0, MUTEX))
        .i(Bl("lock"))
        .i(Li(9, JOBS))
        .i(Ld32(10, 9, 0))
        .i(AddI(10, 10, 1))
        .i(St32(10, 9, 0))
        .i(Li(0, MUTEX))
        .i(Bl("unlock"))
        .i(Li(0, JOBS))
        .i(Bl("wake_all"))
        .i(Li(0, WQOPS_THREAD_RETURN as u64))
        .i(Li(1, 0))
        .i(Li(2, 0))
        .svc(sys::WORKQ_KERNRETURN)
        .i(Fail("workq thread_return returned"));
    p.l("worker").i(Fail("unexpected pthread"));
    runtime(&mut p);
    p
}

// ---- machine -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Pthread8,
    Workq,
    Timed,
    Cancel,
}

impl Scenario {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pthread8" => Some(Self::Pthread8),
            "timed" => Some(Self::Timed),
            "cancel" => Some(Self::Cancel),
            "workq" => Some(Self::Workq),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// main exited and every kernel-side invariant held.
    Done,
    /// No progress: every live thread blocked, or the step budget ran out.
    Timeout(&'static str),
    Fail(String),
    Unsupported(&'static str),
}

#[derive(Clone, Debug)]
pub struct Run {
    pub verdict: Verdict,
    pub out: String,
    pub steps: u64,
    pub switches: u64,
    pub blocks: u64,
}

/// Wait key main parks on after it exits (not a user address).
const HALTED: u64 = 1;

pub const STEP_BUDGET: u64 = 2_000_000;

/// SplitMix64.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

pub struct VirtualClock(pub u64);
impl crate::env::Clock for VirtualClock {
    fn now_ns(&self) -> u64 {
        self.0
    }
}
struct Machine {
    clock: VirtualClock,
    prog: Prog,
    threads: F03Threads<16>,
    ports: StubPorts<32>,
    mem: RefCell<Mem>,
    proc_: Process,
    out: String,
    blocks: u64,
}

enum Step {
    Go,
    Halt,
    Stop(Verdict),
}

fn u(f: &TrapFrame, r: R) -> u64 {
    if r == SP {
        f.sp_el0
    } else {
        f.x[r as usize]
    }
}

impl Machine {
    fn exec(&mut self, t: Tid) -> Step {
        let mut f = *self.threads.frame_mut(t);
        let pc = f.elr_el1.wrapping_sub(TEXT) / 4;
        let Some(&ins) = self
            .prog
            .code
            .get(pc as usize)
            .filter(|_| f.elr_el1 >= TEXT)
        else {
            return Step::Stop(Verdict::Fail(format!("bad pc {:#x}", f.elr_el1)));
        };
        let next = f.elr_el1 + 4;
        f.elr_el1 = next;
        let fault = |va: u64| Step::Stop(Verdict::Fail(format!("user fault at {va:#x}")));
        macro_rules! mem {
            ($e:expr, $va:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(Fault) => return fault($va),
                }
            };
        }
        let target = |l: &str| self.prog.addr(l);
        match ins {
            Li(d, v) => f.x[d as usize] = v,
            La(d, l) => f.x[d as usize] = target(l),
            Mov(d, s) => f.x[d as usize] = u(&f, s),
            AddI(d, s, v) => f.x[d as usize] = u(&f, s).wrapping_add(v as u64),
            ShlI(d, s, v) => f.x[d as usize] = u(&f, s) << v,
            Add(d, a, b) => f.x[d as usize] = u(&f, a).wrapping_add(u(&f, b)),
            AndI(d, s, v) => f.x[d as usize] = u(&f, s) & v,
            Ld32(d, b, o) => {
                let va = u(&f, b).wrapping_add(o as u64);
                f.x[d as usize] = mem!(self.mem.borrow().read_u32(va), va) as u64;
            }
            St32(s, b, o) => {
                let va = u(&f, b).wrapping_add(o as u64);
                mem!(self.mem.borrow_mut().write_u32(va, u(&f, s) as u32), va);
            }
            Ld64(d, b, o) => {
                let va = u(&f, b).wrapping_add(o as u64);
                f.x[d as usize] = mem!(self.mem.borrow().read_u64(va), va);
            }
            St64(s, b, o) => {
                let va = u(&f, b).wrapping_add(o as u64);
                mem!(self.mem.borrow_mut().write_u64(va, u(&f, s)), va);
            }
            Cas32(d, a, e, n) => {
                let va = u(&f, a);
                let old = mem!(self.mem.borrow().read_u32(va), va);
                if old == u(&f, e) as u32 {
                    mem!(self.mem.borrow_mut().write_u32(va, u(&f, n) as u32), va);
                }
                f.x[d as usize] = old as u64;
            }
            Swp32(d, a, s) => {
                let va = u(&f, a);
                let old = mem!(self.mem.borrow().read_u32(va), va);
                mem!(self.mem.borrow_mut().write_u32(va, u(&f, s) as u32), va);
                f.x[d as usize] = old as u64;
            }
            Fadd32(d, a, v) => {
                let va = u(&f, a);
                let old = mem!(self.mem.borrow().read_u32(va), va);
                mem!(self.mem.borrow_mut().write_u32(va, old.wrapping_add(v)), va);
                f.x[d as usize] = old as u64;
            }
            Mrs(d) => f.x[d as usize] = self.threads.tpidrro(t),
            B(l) => f.elr_el1 = target(l),
            Beq(a, b, l) => {
                if u(&f, a) == u(&f, b) {
                    f.elr_el1 = target(l)
                }
            }
            Bne(a, b, l) => {
                if u(&f, a) != u(&f, b) {
                    f.elr_el1 = target(l)
                }
            }
            Bz(a, l) => {
                if u(&f, a) == 0 {
                    f.elr_el1 = target(l)
                }
            }
            Bnz(a, l) => {
                if u(&f, a) != 0 {
                    f.elr_el1 = target(l)
                }
            }
            Bneg(a, l) => {
                if (u(&f, a) as i64) < 0 {
                    f.elr_el1 = target(l)
                }
            }
            Bcs(l) => {
                if f.spsr_el1 & SPSR_C != 0 {
                    f.elr_el1 = target(l)
                }
            }
            Bl(l) => {
                f.x[30] = next;
                f.elr_el1 = target(l);
            }
            Blr(r) => {
                f.x[30] = next;
                f.elr_el1 = u(&f, r);
            }
            Ret => f.elr_el1 = f.x[30],
            Push(r) => {
                let v = u(&f, r);
                f.sp_el0 = f.sp_el0.wrapping_sub(16);
                mem!(self.mem.borrow_mut().write_u64(f.sp_el0, v), f.sp_el0);
            }
            Pop(r) => {
                let v = mem!(self.mem.borrow().read_u64(f.sp_el0), f.sp_el0);
                f.x[r as usize] = v;
                f.sp_el0 = f.sp_el0.wrapping_add(16);
            }
            Out(fmt, a, b) => {
                let mut regs = [u(&f, a), u(&f, b)].into_iter();
                let mut s = fmt;
                while let Some(i) = s.find('{') {
                    self.out.push_str(&s[..i]);
                    let v = regs.next().unwrap_or(0);
                    match &s[i..i + 3] {
                        "{d}" => write!(self.out, "{v}").unwrap(),
                        _ => write!(self.out, "{v:#x}").unwrap(),
                    }
                    s = &s[i + 3..];
                }
                self.out.push_str(s);
                self.out.push('\n');
            }
            Fail(m) => return Step::Stop(Verdict::Fail(format!("thread {t:#x}: {m}"))),
            Halt => {
                *self.threads.frame_mut(t) = f;
                return Step::Halt;
            }
            Waiters(r, key) => f.x[r as usize] = self.threads.waiters(key) as u64,
            Svc => return self.svc(t, f),
        }
        *self.threads.frame_mut(t) = f;
        Step::Go
    }

    fn svc(&mut self, t: Tid, mut f: TrapFrame) -> Step {
        let nr = f.x[16];
        let outcome = {
            let (mut um, mut vm) = (Shared(&self.mem), Shared(&self.mem));
            let mut env = Env {
                clock: &self.clock,
                threads: &mut self.threads,
                ports: &mut self.ports,
                mem: &mut um,
                vm: &mut vm,
            };
            self.proc_.dispatch(&mut env, &mut f)
        };
        match outcome {
            Outcome::Resume => *self.threads.frame_mut(t) = f,
            Outcome::Blocked => {
                self.blocks += 1;
                *self.threads.frame_mut(t) = f;
            }
            Outcome::ThreadExit => self.ports.thread_ended(t),
            Outcome::Unsupported(w) => return Step::Stop(Verdict::Unsupported(w)),
            Outcome::NotMine => {
                return Step::Stop(Verdict::Fail(format!("call {nr} is not a K01 call")))
            }
        }
        Step::Go
    }

    /// Kernel-side state after main exits.
    fn check_end(&self, s: Scenario) -> Result<(), String> {
        match s {
            Scenario::Pthread8 | Scenario::Timed | Scenario::Cancel => {
                if self.threads.live() != 1 || self.threads.runnable() != 0 {
                    return Err(format!("{} threads live after join", self.threads.live()));
                }
                if self.ports.live() != 1 {
                    return Err(format!(
                        "{} thread ports live after join",
                        self.ports.live()
                    ));
                }
            }
            Scenario::Workq => {
                let wq = &self.proc_.wq;
                if wq.pending != 0 {
                    return Err(format!("{} requests still pending", wq.pending));
                }
                if wq.live() > WQ_POOL {
                    return Err(format!(
                        "{} workqueue threads over a pool of {WQ_POOL}",
                        wq.live()
                    ));
                }
                if wq.live() != wq.idle() {
                    return Err("a workqueue thread is busy after all jobs".into());
                }
            }
        }
        Ok(())
    }
}

/// One address space seen as both [`UserMem`] and [`Vm`]: `Env` takes the two
/// roles as separate borrows.
pub(crate) struct Shared<'a>(pub(crate) &'a RefCell<Mem>);
impl UserMem for Shared<'_> {
    fn read_u32(&self, va: u64) -> Result<u32, Fault> {
        self.0.borrow().read_u32(va)
    }
    fn read_u64(&self, va: u64) -> Result<u64, Fault> {
        self.0.borrow().read_u64(va)
    }
    fn write_u32(&mut self, va: u64, v: u32) -> Result<(), Fault> {
        self.0.borrow_mut().write_u32(va, v)
    }
    fn write_u64(&mut self, va: u64, v: u64) -> Result<(), Fault> {
        self.0.borrow_mut().write_u64(va, v)
    }
}
impl Vm for Shared<'_> {
    fn map_stack(&mut self, len: u64, guard: u64) -> Option<u64> {
        self.0.borrow_mut().map_stack(len, guard)
    }
    fn unmap(&mut self, va: u64, len: u64) -> bool {
        self.0.borrow_mut().unmap(va, len)
    }
    fn page_size(&self) -> u64 {
        PAGE
    }
}

pub fn expected(s: Scenario) -> String {
    let mut e = String::new();
    writeln!(e, "register features={:#x}", pth::TIROL_FEATURES).unwrap();
    match s {
        Scenario::Pthread8 => {
            for i in 0..THREADS {
                writeln!(e, "thread {i} tsd={:#x}", 0xa000 + i).unwrap();
            }
            writeln!(e, "joined={THREADS} counter={}", THREADS * ITERS).unwrap();
            writeln!(e, "main tsd=0xb00").unwrap();
        }
        Scenario::Timed => writeln!(e, "timed semwait qos race").unwrap(),
        Scenario::Cancel => writeln!(e, "cancel EINTR").unwrap(),
        Scenario::Workq => writeln!(e, "jobs={WQ_JOBS}").unwrap(),
    }
    e
}

/// Run one scenario with one seed. Preemption happens after any user step
/// with probability 1/k, k drawn from the seed in 2..=33.
pub fn run(s: Scenario, seed: u64) -> Run {
    let prog = match s {
        Scenario::Pthread8 => pthread8(),
        Scenario::Workq => workq(),
        Scenario::Timed | Scenario::Cancel => probes(s == Scenario::Cancel),
    };
    let mut m = Machine {
        clock: VirtualClock(seed),
        threads: F03Threads::new(),
        ports: StubPorts::default(),
        mem: RefCell::new(Mem::new()),
        proc_: Process::new(WQ_POOL),
        out: String::new(),
        blocks: 0,
        prog,
    };
    let mut rng = Rng(seed);
    let k = 2 + rng.next() % 32;

    // Stand-in for dyld/libpthread main-thread setup (not K01): main's
    // pthread, TSD base and thread port.
    let mut f = TrapFrame::new_user(m.prog.addr("main"), stack_top(MAIN));
    f.x[0] = pth_addr(MAIN);
    let main = m.threads.adopt_main(f);
    let tsd = pth_addr(MAIN) + TSD_OFF;
    m.threads.set_tpidrro(main, tsd);
    let port = m.ports.thread_port(main).unwrap();
    m.mem.get_mut().write_u64(tsd, pth_addr(MAIN)).unwrap();
    m.mem
        .get_mut()
        .write_u64(tsd + MTS_SLOT * 8, port as u64)
        .unwrap();

    let mut steps = 0;
    let verdict = loop {
        if steps == STEP_BUDGET {
            break Verdict::Timeout("step budget");
        }
        if matches!(s, Scenario::Timed | Scenario::Cancel) {
            m.clock.0 += 1 + rng.next() % 100;
            m.proc_.tick(&mut m.threads, &m.clock);
        }
        let t = match m.threads.schedule() {
            Next::AllBlocked if m.proc_.next_deadline().is_some() => {
                m.clock.0 = m.proc_.next_deadline().unwrap();
                m.proc_.tick(&mut m.threads, &m.clock);
                if m.threads.runnable() == 0 {
                    break Verdict::Timeout("deadline did not fire");
                }
                continue;
            }
            Next::Run(t) => t,
            Next::AllBlocked => break Verdict::Timeout("all threads blocked"),
            Next::Empty => break Verdict::Fail("no threads left before main exit".into()),
        };
        steps += 1;
        match m.exec(t) {
            Step::Go => {}
            Step::Halt => {
                // Let threads past their join gate or job finish exiting:
                // main waits on a key nobody wakes while the rest drain.
                m.threads.block_current(HALTED);
                loop {
                    if steps == STEP_BUDGET {
                        break;
                    }
                    let Next::Run(t) = m.threads.schedule() else {
                        break;
                    };
                    steps += 1;
                    match m.exec(t) {
                        Step::Go => {}
                        Step::Halt => unreachable!("only main halts"),
                        Step::Stop(v) => return finish(m, v, steps),
                    }
                }
                break match m.check_end(s) {
                    Ok(()) => Verdict::Done,
                    Err(e) => Verdict::Fail(e),
                };
            }
            Step::Stop(v) => break v,
        }
        if rng.next() % k == 0 {
            m.threads.preempt();
        }
    };
    finish(m, verdict, steps)
}

fn finish(m: Machine, verdict: Verdict, steps: u64) -> Run {
    Run {
        verdict,
        out: m.out,
        steps,
        switches: m.threads.switches(),
        blocks: m.blocks,
    }
}
