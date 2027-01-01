//! Per-call tests: each call's served path and its refusals.

use std::cell::RefCell;

use crate::abi::{errno::*, pth, sys, ulock::*, wq::*};
use crate::env::{Ports, Threads, Tid, UserMem};
use crate::model::{Mem, Shared, DATA};
use crate::process::{Env, Outcome, Process};
use crate::stubs::ports::StubPorts;
use crate::threads::{F03Threads, Next, St};
use tirol_traps::frame::SPSR_C;
use tirol_traps::TrapFrame;

const REG: u64 = DATA + 0x100;
const TSD_OFF: u64 = 0xe0;
const PTH: u64 = DATA + 0x10000;
const WORD: u64 = DATA + 0x40;
const START: u64 = 0x4000;
const WQSTART: u64 = 0x5000;

struct K {
    t: F03Threads<16>,
    p: StubPorts<16>,
    m: RefCell<Mem>,
    proc_: Process,
    main: Tid,
}

impl K {
    fn new() -> Self {
        let mut t = F03Threads::new();
        let main = t.adopt_main(TrapFrame::new_user(0x1000, DATA + 0x1f0000));
        let mut p = StubPorts::default();
        p.thread_port(main).unwrap();
        K {
            t,
            p,
            m: RefCell::new(Mem::new()),
            proc_: Process::new(2),
            main,
        }
    }

    fn rd32(&self, va: u64) -> u32 {
        self.m.borrow().read_u32(va).unwrap()
    }
    fn wr32(&self, va: u64, v: u32) {
        self.m.borrow_mut().write_u32(va, v).unwrap()
    }
    fn rd64(&self, va: u64) -> u64 {
        self.m.borrow().read_u64(va).unwrap()
    }

    /// Issue a call as the current thread; returns the outcome and frame.
    fn call(&mut self, nr: u64, args: &[u64]) -> (Outcome, TrapFrame) {
        let cur = self.t.current();
        let mut f = *self.t.frame_mut(cur);
        f.x[16] = nr;
        f.x[..args.len()].copy_from_slice(args);
        let (mut um, mut vm) = (Shared(&self.m), Shared(&self.m));
        let mut env = Env {
            clock: &crate::model::VirtualClock(0),
            threads: &mut self.t,
            ports: &mut self.p,
            mem: &mut um,
            vm: &mut vm,
        };
        let o = self.proc_.dispatch(&mut env, &mut f);
        if o != Outcome::ThreadExit {
            *self.t.frame_mut(cur) = f;
        }
        (o, f)
    }

    fn ok(&mut self, nr: u64, args: &[u64]) -> u64 {
        let (o, f) = self.call(nr, args);
        assert_eq!(o, Outcome::Resume, "call {nr}");
        assert_eq!(f.spsr_el1 & SPSR_C, 0, "call {nr} failed with {}", f.x[0]);
        f.x[0]
    }

    fn errno(&mut self, nr: u64, args: &[u64]) -> u64 {
        let (o, f) = self.call(nr, args);
        assert_eq!(o, Outcome::Resume, "call {nr}");
        assert_ne!(
            f.spsr_el1 & SPSR_C,
            0,
            "call {nr} succeeded with {}",
            f.x[0]
        );
        f.x[0]
    }

    fn unsupported(&mut self, nr: u64, args: &[u64]) -> &'static str {
        let (o, f) = self.call(nr, args);
        assert_eq!((f.x[0], f.spsr_el1 & SPSR_C), (ENOSYS, SPSR_C));
        match o {
            Outcome::Unsupported(w) => {
                assert!(!w.is_empty() && w.len() <= 32);
                assert!(w
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_'));
                w
            }
            o => panic!("expected Unsupported, got {o:?}"),
        }
    }

    fn register(&mut self) -> u64 {
        use pth::reg::*;
        let mut m = self.m.borrow_mut();
        m.write_u64(REG + VERSION, SIZE).unwrap();
        m.write_u32(REG + TSD_OFFSET, TSD_OFF as u32).unwrap();
        m.write_u32(REG + MACH_THREAD_SELF_OFFSET, 24).unwrap();
        m.write_u64(REG + MAIN_QOS, 0xdead).unwrap();
        drop(m);
        self.ok(
            sys::BSDTHREAD_REGISTER,
            &[START, WQSTART, 0x1000, REG, SIZE, 0],
        )
    }

    fn create(&mut self, i: u64) -> Tid {
        let pthread = PTH + i * 0x1000;
        let args = [
            0x6000,
            i,
            DATA + 0x110000 + i * 0x10000,
            pthread,
            pth::PTHREAD_START_CUSTOM as u64,
        ];
        assert_eq!(self.ok(sys::BSDTHREAD_CREATE, &args), pthread);
        self.t.last_spawned().unwrap()
    }

    /// Make `t` the running thread (it must be runnable).
    fn run(&mut self, t: Tid) {
        for _ in 0..32 {
            self.t.preempt();
            if self.t.schedule() == Next::Run(t) {
                return;
            }
        }
        panic!("{t:#x} not runnable: {:?}", self.t.state(t));
    }

    fn wait(&mut self, op: u32, addr: u64, v: u64) -> Outcome {
        self.call(sys::ULOCK_WAIT, &[op as u64, addr, v, 0]).0
    }
}

// ---- register / create / terminate / selfid ----------------------------------

#[test]
fn register_returns_features_and_copies_out() {
    let mut k = K::new();
    assert_eq!(k.register(), pth::TIROL_FEATURES as u64);
    assert_eq!(
        pth::TIROL_FEATURES & pth::LIBPTHREAD_REQUIRED,
        pth::LIBPTHREAD_REQUIRED
    );
    assert_eq!(k.rd64(REG + pth::reg::MAIN_QOS), 0x8ff);
    assert_eq!(k.rd32(REG + pth::reg::TSD_OFFSET), TSD_OFF as u32);
    // Once per process.
    assert_eq!(
        k.errno(
            sys::BSDTHREAD_REGISTER,
            &[START, WQSTART, 0x1000, REG, 56, 0]
        ),
        EINVAL
    );
}

#[test]
fn register_refusals() {
    let mut k = K::new();
    k.m.borrow_mut().write_u64(REG, 48).unwrap();
    assert_eq!(
        k.errno(
            sys::BSDTHREAD_REGISTER,
            &[START, WQSTART, 0x1000, REG, 56, 0]
        ),
        EINVAL,
        "version != size"
    );
    assert_eq!(
        k.errno(
            sys::BSDTHREAD_REGISTER,
            &[START, WQSTART, 0x1000, 0x10, 56, 0]
        ),
        EFAULT,
        "bad pointer"
    );
    assert_eq!(
        k.errno(
            sys::BSDTHREAD_REGISTER,
            &[START, WQSTART, 0x10_0000, REG, 56, 0]
        ),
        EINVAL,
        "huge pthsize"
    );
    assert!(k.proc_.registration().is_none());
}

#[test]
fn create_builds_the_start_frame() {
    let mut k = K::new();
    assert_eq!(
        k.errno(
            sys::BSDTHREAD_CREATE,
            &[
                0x6000,
                7,
                DATA + 0x110000,
                PTH,
                pth::PTHREAD_START_CUSTOM as u64
            ]
        ),
        EINVAL,
        "before register"
    );
    k.register();
    assert_eq!(
        k.errno(sys::BSDTHREAD_CREATE, &[0x6000, 7, DATA + 0x110000, PTH, 0]),
        EINVAL,
        "no CUSTOM"
    );
    let t = k.create(0);
    let f = *k.t.frame_mut(t);
    let port = f.x[1] as u32;
    assert_eq!((f.elr_el1, f.sp_el0), (START, DATA + 0x110000));
    assert_eq!(
        [f.x[0], f.x[2], f.x[3], f.x[4]],
        [PTH, 0x6000, 0, DATA + 0x110000]
    );
    let flags = f.x[5] as u32;
    assert_ne!(flags & pth::PTHREAD_START_TSD_BASE_SET, 0);
    assert_ne!(flags & pth::PTHREAD_START_CUSTOM, 0);
    assert_eq!(k.t.tpidrro(t), PTH + TSD_OFF);
    assert_eq!(
        k.rd64(PTH + TSD_OFF + 24),
        port as u64,
        "mach_thread_self slot"
    );
    assert_eq!(k.p.port_thread(port), Some(t));
    assert_eq!(k.t.state(t), St::Runnable);
    assert_eq!(
        k.unsupported(
            sys::BSDTHREAD_CREATE,
            &[
                0,
                0,
                0,
                PTH,
                (pth::PTHREAD_START_CUSTOM | pth::PTHREAD_START_SUSPENDED) as u64
            ]
        ),
        "bsdthread_suspended"
    );
}

#[test]
fn create_undoes_on_fault_and_reports_enomem() {
    let mut k = K::new();
    k.register();
    let live = k.t.live();
    // pthread in unmapped memory: the port copyout faults.
    let args = [
        0x6000,
        0,
        DATA + 0x110000,
        0x10,
        pth::PTHREAD_START_CUSTOM as u64,
    ];
    assert_eq!(k.errno(sys::BSDTHREAD_CREATE, &args), EFAULT);
    assert_eq!((k.t.live(), k.p.live()), (live, 1));
    // F03 v0 cannot free a never-run slot; it ends when next picked.
    let main = k.main;
    k.run(main);
    for i in 0..15 {
        k.create(i);
    }
    let args = [
        0x6000,
        0,
        DATA + 0x110000,
        PTH,
        pth::PTHREAD_START_CUSTOM as u64,
    ];
    assert_eq!(k.errno(sys::BSDTHREAD_CREATE, &args), ENOMEM);
}

#[test]
fn selfid_and_terminate() {
    let mut k = K::new();
    k.register();
    let main_id = k.ok(sys::THREAD_SELFID, &[]);
    assert_eq!(main_id, k.main);
    let t = k.create(0);
    let port = k.t.frame_mut(t).x[1];
    k.run(t);
    let id = k.ok(sys::THREAD_SELFID, &[]);
    assert!(id != 0 && id != main_id);
    assert_eq!(
        k.unsupported(sys::BSDTHREAD_TERMINATE, &[0, 0, port, 5]),
        "bsdthread_terminate_sem"
    );
    assert_eq!(
        k.call(sys::BSDTHREAD_TERMINATE, &[0, 0, port, 0]).0,
        Outcome::ThreadExit
    );
    assert_eq!((k.t.live(), k.p.live()), (1, 1));
    assert_eq!(k.p.port_thread(port as u32), None);
}

// ---- ulock ---------------------------------------------------------------------

#[test]
fn ulock_wait_blocks_and_wake_returns_waiters_left() {
    let mut k = K::new();
    k.register();
    let (a, b) = (k.create(0), k.create(1));
    for t in [a, b] {
        k.run(t);
        assert_eq!(k.wait(UL_COMPARE_AND_WAIT, WORD, 0), Outcome::Blocked);
    }
    k.run(k.main);
    assert_eq!(k.t.waiters(WORD), 2);
    assert_eq!(
        k.ok(sys::ULOCK_WAKE, &[UL_COMPARE_AND_WAIT as u64, WORD, 0]),
        0
    );
    // FIFO: a first, told one waiter remains.
    assert_eq!(k.t.state(a), St::Runnable);
    assert_eq!(
        (k.t.frame_mut(a).x[0], k.t.frame_mut(a).spsr_el1 & SPSR_C),
        (1, 0)
    );
    assert_eq!(k.t.state(b), St::Blocked(WORD));
    assert_eq!(
        k.ok(sys::ULOCK_WAKE, &[UL_COMPARE_AND_WAIT as u64, WORD, 0]),
        0
    );
    assert_eq!(k.t.frame_mut(b).x[0], 0);
    assert_eq!(
        k.errno(sys::ULOCK_WAKE, &[UL_COMPARE_AND_WAIT as u64, WORD, 0]),
        ENOENT
    );
    let r = k.ok(
        sys::ULOCK_WAKE,
        &[(UL_COMPARE_AND_WAIT | ULF_NO_ERRNO) as u64, WORD, 0],
    );
    assert_eq!(r as i64, -(ENOENT as i64));
}

#[test]
fn ulock_wake_all() {
    let mut k = K::new();
    k.register();
    let ts: Vec<Tid> = (0..3).map(|i| k.create(i)).collect();
    for &t in &ts {
        k.run(t);
        assert_eq!(k.wait(UL_COMPARE_AND_WAIT64, WORD, 0), Outcome::Blocked);
    }
    k.run(k.main);
    k.ok(
        sys::ULOCK_WAKE,
        &[(UL_COMPARE_AND_WAIT64 | ULF_WAKE_ALL) as u64, WORD, 0],
    );
    for &t in &ts {
        assert_eq!(k.t.state(t), St::Runnable);
    }
    assert_eq!(k.t.waiters(WORD), 0);
}

#[test]
fn ulock_wait_does_not_block_on_changed_value() {
    let mut k = K::new();
    k.wr32(WORD, 5);
    assert_eq!(
        k.ok(sys::ULOCK_WAIT, &[UL_COMPARE_AND_WAIT as u64, WORD, 4, 0]),
        0
    );
    assert_eq!(k.t.state(k.main), St::Running);
}

#[test]
fn ulock_refusals() {
    let mut k = K::new();
    k.register();
    assert_eq!(
        k.errno(
            sys::ULOCK_WAIT,
            &[UL_COMPARE_AND_WAIT as u64, WORD + 2, 0, 0]
        ),
        EINVAL,
        "misaligned"
    );
    assert_eq!(
        k.errno(sys::ULOCK_WAIT, &[UL_COMPARE_AND_WAIT as u64, 0, 0, 0]),
        EINVAL,
        "null"
    );
    assert_eq!(
        k.errno(sys::ULOCK_WAIT, &[99, WORD, 0, 0]),
        EINVAL,
        "opcode"
    );
    assert_eq!(
        k.errno(
            sys::ULOCK_WAIT,
            &[(UL_COMPARE_AND_WAIT | ULF_WAKE_ALL) as u64, WORD, 0, 0]
        ),
        EINVAL,
        "wake flag on wait"
    );
    assert_eq!(
        k.errno(sys::ULOCK_WAIT, &[UL_COMPARE_AND_WAIT as u64, 0x10, 0, 0]),
        EFAULT
    );
    let r = k.ok(
        sys::ULOCK_WAIT,
        &[(UL_COMPARE_AND_WAIT | ULF_NO_ERRNO) as u64, WORD + 2, 0, 0],
    );
    assert_eq!(r as i64, -(EINVAL as i64));
    assert_eq!(
        k.unsupported(
            sys::ULOCK_WAIT,
            &[UL_COMPARE_AND_WAIT_SHARED as u64, WORD, 0, 0]
        ),
        "ulock_shared"
    );
    k.wr32(WORD, 1);
    assert_eq!(
        k.ok(sys::ULOCK_WAIT, &[UL_COMPARE_AND_WAIT as u64, WORD, 0, 100]),
        0
    );
}

#[test]
fn ulock_opcode_mismatch_is_edom() {
    let mut k = K::new();
    k.register();
    let a = k.create(0);
    k.run(a);
    assert_eq!(k.wait(UL_COMPARE_AND_WAIT, WORD, 0), Outcome::Blocked);
    k.run(k.main);
    assert_eq!(
        k.errno(sys::ULOCK_WAIT, &[UL_COMPARE_AND_WAIT64 as u64, WORD, 0, 0]),
        EDOM
    );
}

#[test]
fn unfair_lock_owner_checks() {
    let mut k = K::new();
    k.register();
    let a = k.create(0);
    let a_port = k.t.frame_mut(a).x[1] as u32;
    // Owner a, waiters bit clear: main waits.
    k.wr32(WORD, a_port & !1);
    assert_eq!(
        k.wait(UL_UNFAIR_LOCK, WORD, (a_port & !1) as u64),
        Outcome::Blocked
    );
    k.run(a);
    k.ok(sys::ULOCK_WAKE, &[UL_UNFAIR_LOCK as u64, WORD, 0]);
    assert_eq!(k.t.state(k.main), St::Runnable);
    // An owner word naming no thread: EOWNERDEAD, no block.
    k.wr32(WORD, 0x7f03);
    assert_eq!(
        k.errno(sys::ULOCK_WAIT, &[UL_UNFAIR_LOCK as u64, WORD, 0x7f03, 0]),
        EOWNERDEAD
    );
}

#[test]
fn ulock_wake_thread_is_unsupported_on_f03_v0() {
    // F03 v0 has no targeted wake, so ULF_WAKE_THREAD is reported, not faked.
    let mut k = K::new();
    k.register();
    let (a, b) = (k.create(0), k.create(1));
    let b_port = k.t.frame_mut(b).x[1];
    for t in [a, b] {
        k.run(t);
        assert_eq!(k.wait(UL_COMPARE_AND_WAIT, WORD, 0), Outcome::Blocked);
    }
    k.run(k.main);
    assert_eq!(
        k.unsupported(
            sys::ULOCK_WAKE,
            &[(UL_COMPARE_AND_WAIT | ULF_WAKE_THREAD) as u64, WORD, b_port]
        ),
        "ulock_wake_thread"
    );
    assert_eq!(
        (k.t.state(a), k.t.state(b)),
        (St::Blocked(WORD), St::Blocked(WORD)),
        "nobody woken"
    );
    // Argument checks still come first.
    assert_eq!(
        k.errno(
            sys::ULOCK_WAKE,
            &[
                (UL_COMPARE_AND_WAIT | ULF_WAKE_THREAD | ULF_WAKE_ALL) as u64,
                WORD,
                b_port
            ]
        ),
        EINVAL
    );
}

// ---- workqueue -----------------------------------------------------------------

fn kr(k: &mut K, op: u32, n: u64) -> u64 {
    k.ok(sys::WORKQ_KERNRETURN, &[op as u64, 0, n, 0x15])
}

#[test]
fn workq_requires_register_and_open() {
    let mut k = K::new();
    assert_eq!(k.errno(sys::WORKQ_OPEN, &[]), EINVAL);
    k.register();
    assert_eq!(
        k.errno(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_QUEUE_REQTHREADS as u64, 0, 1, 0]
        ),
        EINVAL
    );
    k.ok(sys::WORKQ_OPEN, &[]);
    assert_eq!(
        k.errno(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_QUEUE_REQTHREADS as u64, 0, 0, 0]
        ),
        EINVAL
    );
    assert_eq!(
        k.errno(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_SHOULD_NARROW as u64, 0, 0, 0]
        ),
        EINVAL,
        "not a wq thread"
    );
    assert_eq!(
        k.errno(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_THREAD_RETURN as u64, 0, 0, 0]
        ),
        EINVAL,
        "not a wq thread"
    );
    assert_eq!(k.errno(sys::WORKQ_KERNRETURN, &[0x8000, 0, 0, 0]), EINVAL);
    assert_eq!(
        k.unsupported(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_THREAD_KEVENT_RETURN as u64, 0, 0, 0]
        ),
        "workq_kevent_return"
    );
    assert_eq!(
        k.unsupported(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_SETUP_DISPATCH as u64, 0, 0, 0]
        ),
        "workq_setup_dispatch"
    );
}

#[test]
fn workq_pool_cap_reuse_and_park() {
    let mut k = K::new();
    k.register();
    k.ok(sys::WORKQ_OPEN, &[]);
    kr(&mut k, WQOPS_QUEUE_REQTHREADS, 3);
    // Pool of two: two threads, one request pending.
    assert_eq!((k.proc_.wq.live(), k.proc_.wq.pending), (2, 1));
    let w = k.t.last_spawned().unwrap();
    let f = *k.t.frame_mut(w);
    let self_ = f.x[0];
    assert_eq!(f.elr_el1, WQSTART);
    assert_eq!(f.sp_el0, self_ & !15);
    assert_eq!(
        f.x[2] + pth::PTH_DEFAULT_STACKSIZE + pth::PTHREAD_T_OFFSET,
        self_
    );
    let flags = f.x[4] as u32;
    assert_eq!(
        flags & (WQ_FLAG_THREAD_NEWSPI | WQ_FLAG_THREAD_TSD_BASE_SET | WQ_FLAG_THREAD_REUSE),
        WQ_FLAG_THREAD_NEWSPI | WQ_FLAG_THREAD_TSD_BASE_SET
    );
    assert_eq!(flags & WQ_FLAG_THREAD_PRIO_MASK, 0x15);
    assert_eq!(k.t.tpidrro(w), self_ + TSD_OFF);
    // The pthread_t and stack are mapped; the guard is not.
    k.m.borrow_mut().write_u64(self_ + 0x1000 - 8, 1).unwrap();
    k.m.borrow_mut().write_u64(f.x[2], 1).unwrap();
    assert!(k.m.borrow_mut().write_u64(f.x[2] - 8, 1).is_err());

    k.run(w);
    assert_eq!(
        k.ok(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_SHOULD_NARROW as u64, 0, 0, 0]
        ),
        0
    );
    // Pending request: returned thread is reused at once with REUSE.
    let (o, f) = k.call(
        sys::WORKQ_KERNRETURN,
        &[WQOPS_THREAD_RETURN as u64, 0, 0, 0],
    );
    assert_eq!(o, Outcome::Resume);
    assert_eq!((f.elr_el1, f.x[0]), (WQSTART, self_));
    assert_ne!(f.x[4] as u32 & WQ_FLAG_THREAD_REUSE, 0);
    assert_eq!(k.proc_.wq.pending, 0);
    // Nothing pending: it parks.
    assert_eq!(
        k.call(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_THREAD_RETURN as u64, 0, 0, 0]
        )
        .0,
        Outcome::Blocked
    );
    assert_eq!((k.t.state(w), k.proc_.wq.idle()), (St::Parked, 1));
    // A new request goes to the idle thread, not a new one.
    k.run(k.main);
    kr(&mut k, WQOPS_QUEUE_REQTHREADS, 1);
    assert_eq!(
        (k.t.state(w), k.proc_.wq.live(), k.proc_.wq.idle()),
        (St::Runnable, 2, 0)
    );
    assert_ne!(k.t.frame_mut(w).x[4] as u32 & WQ_FLAG_THREAD_REUSE, 0);
    // A workqueue thread that terminates releases its mapping.
    let maps = k.m.borrow().mapped();
    k.run(w);
    let port = k.t.frame_mut(w).x[1];
    assert_eq!(
        k.call(sys::BSDTHREAD_TERMINATE, &[0, 0, port, 0]).0,
        Outcome::ThreadExit
    );
    assert_eq!((k.m.borrow().mapped(), k.proc_.wq.live()), (maps - 1, 1));
}

// ---- routing ---------------------------------------------------------------------

#[test]
fn unserved_neighbours_are_unsupported_and_others_not_mine() {
    let mut k = K::new();
    for (nr, w) in [
        (sys::PTHREAD_KILL, "pthread_kill"),
        (sys::PTHREAD_SIGMASK, "pthread_sigmask"),
        (sys::DISABLE_THREADSIGNAL, "disable_threadsignal"),
    ] {
        assert_eq!(k.unsupported(nr, &[]), w);
    }
    let (o, f) = k.call(4, &[7]);
    assert_eq!((o, f.x[0]), (Outcome::NotMine, 7));
}

// ---- the model -------------------------------------------------------------------

#[test]
fn model_scenarios_pass_a_few_seeds() {
    use crate::model::{expected, run, Scenario, Verdict};
    for s in [Scenario::Pthread8, Scenario::Workq] {
        for seed in 1..=5 {
            let r = run(s, seed);
            if cfg!(feature = "drop-waiter") {
                assert!(matches!(r.verdict, Verdict::Timeout(_)) || r.verdict == Verdict::Done);
            } else {
                assert_eq!(r.verdict, Verdict::Done, "{s:?} seed {seed}");
                assert_eq!(r.out, expected(s));
                assert!(r.blocks > 0, "seed {seed} never contended");
            }
        }
    }
}

#[test]
fn deadlines_target_only_due_waiters() {
    let mut k = K::new();
    k.register();
    let a = k.create(0);
    let b = k.create(1);
    k.run(a);
    assert_eq!(
        k.call(sys::ULOCK_WAIT, &[1, WORD, 0, 2]).0,
        Outcome::Blocked
    );
    k.run(b);
    assert_eq!(
        k.call(sys::ULOCK_WAIT2, &[1 | ULF_NO_ERRNO as u64, WORD, 0, 1999])
            .0,
        Outcome::Blocked
    );
    k.run(k.main);
    k.proc_.tick(&mut k.t, &crate::model::VirtualClock(1998));
    assert_eq!(k.t.waiters(WORD), 2);
    k.proc_.tick(&mut k.t, &crate::model::VirtualClock(1999));
    assert_eq!(k.t.waiters(WORD), 1);
    let f = k.t.frame_mut(b);
    assert_eq!((f.x[0], f.spsr_el1 & SPSR_C), (ETIMEDOUT.wrapping_neg(), 0));
    assert_eq!(k.ok(sys::ULOCK_WAKE, &[1, WORD, 0]), 0);
    k.proc_.tick(&mut k.t, &crate::model::VirtualClock(2000));
    assert_eq!(k.t.frame_mut(a).x[0], 0);
    assert_eq!(k.proc_.next_deadline(), None);
    assert_eq!(k.errno(sys::ULOCK_WAKE, &[1, WORD, 0]), ENOENT);
}

#[test]
fn semwait_signal_credit_and_interrupt() {
    let mut k = K::new();
    k.register();
    let a = k.create(0);
    let port = k.t.frame_mut(a).x[1];
    k.run(a);
    assert_eq!(
        k.call(sys::SEMWAIT_SIGNAL, &[8, 9, 0, 0, 0, 0]).0,
        Outcome::Blocked
    );
    k.run(k.main);
    assert_eq!(k.ok(sys::SEMWAIT_SIGNAL, &[9, 8, 0, 0, 0, 0]), 0);
    assert_eq!(k.t.frame_mut(a).x[0], 0);
    k.run(a);
    assert_eq!(
        k.call(sys::SEMWAIT_SIGNAL, &[8, 0, 1, 1, 1, 0]).0,
        Outcome::Blocked
    );
    k.run(k.main);
    k.ok(sys::PTHREAD_MARKCANCEL, &[port]);
    assert_eq!(k.proc_.next_deadline(), None);
    k.run(a);
    let f = k.t.frame_mut(a);
    assert_eq!((f.x[0], f.spsr_el1 & SPSR_C), (EINTR, SPSR_C));
    k.ok(sys::PTHREAD_CANCELED, &[0]);
    assert_eq!(k.errno(sys::PTHREAD_CANCELED, &[0]), EINVAL);
    k.ok(sys::PTHREAD_CANCELED, &[2]);
    k.ok(sys::PTHREAD_MARKCANCEL, &[port]);
    assert_eq!(k.errno(sys::PTHREAD_CANCELED, &[0]), EINVAL);
    k.ok(sys::PTHREAD_CANCELED, &[1]);
    assert_eq!(k.errno(sys::ULOCK_WAIT, &[1, WORD, 0, 0]), EINTR);
    k.ok(sys::PTHREAD_CANCELED, &[0]);
    assert_eq!(
        k.errno(sys::SEMWAIT_SIGNAL, &[9, 0, 1, 1, 0, 1_000_000_000]),
        EINVAL
    );
}

#[test]
fn qos_overrides_and_workq_inheritance() {
    use crate::abi::ctl::*;
    let mut k = K::new();
    k.register();
    let port = k.p.thread_port(k.main).unwrap() as u64;
    k.ok(
        sys::BSDTHREAD_CTL,
        &[SET_SELF, 0x4ff, 77, QOS | VOUCHER | FIXED],
    );
    assert!(k.proc_.fixed_priority(k.main));
    for (q, r) in [(0x8ff, 42), (0x10ff, 43)] {
        k.ok(sys::BSDTHREAD_CTL, &[QOS_OVERRIDE_START, port, q, r]);
        assert_eq!(k.ok(sys::BSDTHREAD_CTL, &[GET_QOS, port]), q);
    }
    k.ok(sys::BSDTHREAD_CTL, &[QOS_OVERRIDE_END, port, 43, 0]);
    assert_eq!(k.ok(sys::BSDTHREAD_CTL, &[GET_QOS, port]), 0x8ff);
    k.ok(sys::WORKQ_OPEN, &[]);
    k.ok(
        sys::WORKQ_KERNRETURN,
        &[WQOPS_QUEUE_REQTHREADS as u64, 0, 1, 0],
    );
    let w = k.t.last_spawned().unwrap();
    assert_eq!(k.proc_.qos(w), 0x8ff);
    assert_eq!(k.t.frame_mut(w).x[4] & 0xfff, 4);
    k.ok(sys::BSDTHREAD_CTL, &[QOS_OVERRIDE_RESET, 0, 0, 0]);
    k.ok(sys::BSDTHREAD_CTL, &[SET_SELF, 0, 0, TIMESHARE]);
    assert!(!k.proc_.fixed_priority(k.main));
    assert_eq!(k.proc_.qos(k.main), 0x4ff);
    assert_eq!(k.ok(sys::BSDTHREAD_CTL, &[QOS_MAX_PARALLELISM, 0, 1, 0]), 1);
    assert_eq!(
        k.errno(sys::BSDTHREAD_CTL, &[SET_SELF, 0, 0, FIXED | TIMESHARE]),
        EINVAL
    );
    assert_eq!(k.errno(sys::PTHREAD_MARKCANCEL, &[0]), ESRCH);
}

#[test]
fn queued_requests_snapshot_priority() {
    let mut k = K::new();
    k.register();
    k.ok(sys::WORKQ_OPEN, &[]);
    for (n, priority) in [(3, 0x20ff), (1, 0x4ff)] {
        k.ok(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_QUEUE_REQTHREADS as u64, 0, n, priority],
        );
    }
    let w = k.t.last_spawned().unwrap();
    k.run(w);
    for (tier, priority) in [(6, 0x20ff), (3, 0x4ff)] {
        let (o, f) = k.call(
            sys::WORKQ_KERNRETURN,
            &[WQOPS_THREAD_RETURN as u64, 0, 0, 0],
        );
        assert_eq!(o, Outcome::Resume);
        assert_eq!(f.x[4] & 0xfff, tier);
        assert_eq!(k.proc_.qos(w), priority);
    }
}

#[test]
fn expiry_then_late_wake_does_not_replace_errno() {
    let mut k = K::new();
    k.register();
    let a = k.create(0);
    k.run(a);
    assert_eq!(
        k.call(sys::ULOCK_WAIT, &[1, WORD, 0, 7]).0,
        Outcome::Blocked
    );
    k.run(k.main);
    assert_eq!(k.proc_.next_deadline(), Some(7000));
    k.proc_.tick(&mut k.t, &crate::model::VirtualClock(6999));
    assert_eq!(k.t.waiters(WORD), 1);
    k.proc_.tick(&mut k.t, &crate::model::VirtualClock(7000));
    assert_eq!(k.errno(sys::ULOCK_WAKE, &[1, WORD, 0]), ENOENT);
    let f = k.t.frame_mut(a);
    assert_eq!((f.x[0], f.spsr_el1 & SPSR_C), (ETIMEDOUT, SPSR_C));
    assert_eq!(k.t.runnable(), 1);
    // Reuse the key immediately with a different opcode.
    assert_eq!(
        k.call(sys::ULOCK_WAIT2, &[5, WORD, 0, 1]).0,
        Outcome::Blocked
    );
}
