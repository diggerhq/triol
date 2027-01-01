//! F03 QEMU harness kernel: the real scheduler and context switch on one vCPU.
//!
//! MMU off, EL1 kernel, EL0 threads. A GICv3 EL1 physical timer interrupt
//! (INTID 30) preempts EL0. Each case runs as one "process" with a fresh
//! thread table; the trap handler switches threads by rewriting the trap frame
//! and the FP/SIMD and TLS registers, and starts the next case when a process
//! ends. Prints `F03Q` lines; `F03Q STAT` lines carry timing-dependent counts.
//!
//! Harness-only call convention (not Darwin; see README): `svc #0`, selector in
//! x16, arguments x0..x2, results x0 (value), x1 (error code, 0 = ok), x2.
//!
//! Limits: no MMU, so EL0 can touch kernel memory and the kernel reads user
//! words directly. Isolation is B01/B03's; this harness only proves scheduling
//! and state switching.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use tirol_threads::arch::{enable_fp, restore_fp, restore_tls, save_fp, save_tls};
use tirol_threads::sched::*;
use tirol_threads::state::{ThreadContext, TlsState};
use tirol_traps::arch::{install_vectors, run_user, set_irq_hook, set_supervisor};
use tirol_traps::{Callbacks, ExceptionInfo, Fault, Outcome, PanicReason, TrapContext, TrapFrame};

// Vectors, entry and return are A07's (kernel/traps); this harness only
// registers callbacks and the EL0 IRQ hook (A07-1).
global_asm!(".set ITERATIONS, 3000", include_str!("worker.S"));

global_asm!(
    ".section .text.start, \"ax\"",
    ".global _start",
    "_start:",
    "    msr daifset, #0xf",
    "    ldr x0, =__stack_top",
    "    mov sp, x0",
    "    ldr x0, =__bss_start",
    "    ldr x1, =__bss_end",
    "1:  cmp x0, x1",
    "    b.hs 2f",
    "    stp xzr, xzr, [x0], #16",
    "    b 1b",
    "2:  b kmain",
    ".ltorg",
);

unsafe extern "C" {
    static f03_worker: u8;
    static f03_worker_loop: u8;
    static f03_worker_loop_end: u8;
}

// ---- console ---------------------------------------------------------------

const UART: usize = 0x0900_0000;
struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011; MMU off, device memory. Kernel only.
            unsafe {
                while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
                write_volatile(UART as *mut u32, u32::from(b));
            }
        }
        Ok(())
    }
}
macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

fn halt() -> ! {
    loop {
        // SAFETY: park the CPU with interrupts masked.
        unsafe { asm!("msr daifset, #0xf", "wfe") };
    }
}

// ---- GICv3 and timer -------------------------------------------------------

const GICD: usize = 0x0800_0000;
const GICR_SGI: usize = 0x080A_0000 + 0x1_0000;
const TIMER_INTID: u32 = 30;
const TICK: u64 = 2000;

fn mmio_w(a: usize, v: u32) {
    // SAFETY: GIC registers of QEMU virt, device memory with the MMU off.
    unsafe { write_volatile(a as *mut u32, v) }
}
fn mmio_r(a: usize) -> u32 {
    // SAFETY: as above.
    unsafe { read_volatile(a as *const u32) }
}

fn gic_init() {
    mmio_w(GICD, (1 << 4) | (1 << 1) | 1); // ARE, EnableGrp1, EnableGrp0
    let waker = 0x080A_0000 + 0x14;
    mmio_w(waker, mmio_r(waker) & !(1 << 1));
    while mmio_r(waker) & (1 << 2) != 0 {}
    mmio_w(GICR_SGI + 0x80, mmio_r(GICR_SGI + 0x80) | 1 << TIMER_INTID); // group 1
    let prio = GICR_SGI + 0x400 + TIMER_INTID as usize;
    // SAFETY: byte-wide priority register.
    unsafe { write_volatile(prio as *mut u8, 0x80) };
    mmio_w(GICR_SGI + 0x100, 1 << TIMER_INTID); // ISENABLER0
                                                // SAFETY: ICC_SRE_EL1, ICC_PMR_EL1, ICC_IGRPEN1_EL1 at EL1.
    unsafe {
        asm!(
            "mrs {t}, S3_0_C12_C12_5", "orr {t}, {t}, #1", "msr S3_0_C12_C12_5, {t}", "isb",
            "mov {t}, #0xff", "msr S3_0_C4_C6_0, {t}",
            "mov {t}, #1", "msr S3_0_C12_C12_7, {t}", "isb",
            t = out(reg) _, options(nostack)
        );
    }
}

fn timer_arm(on: bool) {
    // SAFETY: EL1 physical timer registers.
    unsafe {
        asm!("msr cntp_tval_el0, {}", in(reg) TICK, options(nostack));
        asm!("msr cntp_ctl_el0, {}", "isb", in(reg) u64::from(on), options(nostack));
    }
}

// ---- harness calls ---------------------------------------------------------

const SYS_SPAWN: u64 = 1;
const SYS_WAIT: u64 = 2;
const SYS_WAKE: u64 = 3;
const SYS_JOIN: u64 = 4;
const SYS_CANCEL: u64 = 5;
const SYS_EXIT: u64 = 6;
const SYS_YIELD: u64 = 7;
const SYS_PARK: u64 = 8;
const SYS_UNPARK: u64 = 9;
const SYS_DETACH: u64 = 10;
const SYS_EXIT_PROCESS: u64 = 11;
const SYS_TESTCANCEL: u64 = 12;
/// Harness-only probe: x0 = 1 if the thread is blocked in a ulock wait. Lets a
/// case order itself on scheduler state instead of on timer luck.
const SYS_BLOCKED_IN_ULOCK: u64 = 13;

fn err_code(e: Error) -> u64 {
    match e {
        Error::Full => 1,
        Error::NoThread => 2,
        Error::SelfJoin => 3,
        Error::Busy => 4,
        Error::Again => 5,
        Error::Canceled => 6,
        Error::NoCurrent => 7,
    }
}
const E_AGAIN: u64 = 5;
const E_CANCELED: u64 = 6;
const E_NOTHREAD: u64 = 2;
const E_FULL: u64 = 1;

// ---- kernel state ----------------------------------------------------------

const N: usize = 8;
const STACK: usize = 16 * 1024;

/// One more stack than thread slots, so the scheduler's own `Full` is reached
/// with a stack already taken: that exercises the rollback on failed spawn.
const POOL: usize = N + 1;

#[repr(C, align(16))]
struct Stacks([[u8; STACK]; POOL]);
static mut STACKS: Stacks = Stacks([[0; STACK]; POOL]);

struct Kernel {
    s: Scheduler<ThreadContext, N>,
    case: usize,
    stack_free: [bool; POOL],
    spawned: u64,
    released: u64,
    in_loop: u64,
    irqs: u64,
    failed_spawns: u64,
}

static mut K: MaybeUninit<Kernel> = MaybeUninit::uninit();

fn k() -> &'static mut Kernel {
    // SAFETY: initialised in kmain before the first EL0 entry; used only from
    // kmain and the trap handler, which run with interrupts masked on one vCPU,
    // so there is never a second live reference.
    unsafe { (*addr_of_mut!(K)).assume_init_mut() }
}

fn blank() -> ThreadContext {
    ThreadContext::new_user(0, 0, TlsState::default())
}

impl Kernel {
    /// Spawn with a stack from the pool. On any failure the stack goes back:
    /// ownership is unchanged after a failed spawn.
    fn spawn(&mut self, pc: u64, arg: u64, tls: u64) -> Result<Tid, Error> {
        let idx = self.stack_free.iter().position(|&f| f).ok_or(Error::Full)?;
        self.stack_free[idx] = false;
        // SAFETY: address arithmetic inside the static pool only.
        let top = unsafe { addr_of!(STACKS.0[idx]) as u64 } + STACK as u64;
        let mut ctx = ThreadContext::new_user(
            pc,
            top,
            TlsState {
                tpidr_el0: 0,
                tpidrro_el0: tls,
            },
        );
        ctx.frame.x[0] = arg;
        ctx.frame.x[1] = tls;
        let res = Resources {
            stack: idx as u64,
            tls,
        };
        match self.s.spawn(ctx, res) {
            Ok(t) => {
                self.spawned += 1;
                Ok(t)
            }
            Err(e) => {
                self.stack_free[idx] = true;
                self.failed_spawns += 1;
                Err(e)
            }
        }
    }

    fn drain(&mut self) {
        while let Some(r) = self.s.take_released() {
            let i = r.stack as usize;
            if self.stack_free[i] {
                out!("F03Q PANIC double release of stack {i}");
                halt();
            }
            self.stack_free[i] = true;
            self.released += 1;
        }
    }
}

// ---- cases -----------------------------------------------------------------

struct Case {
    name: &'static str,
    main: extern "C" fn(u64) -> !,
    timer: bool,
}

const CASES: &[Case] = &[
    Case {
        name: "preserve",
        main: u_preserve,
        timer: true,
    },
    Case {
        name: "handoff",
        main: u_handoff,
        timer: true,
    },
    Case {
        name: "wake_before_wait",
        main: u_wake_before_wait,
        timer: false,
    },
    Case {
        name: "cancel",
        main: u_cancel,
        timer: true,
    },
    Case {
        name: "capacity",
        main: u_capacity,
        timer: true,
    },
    Case {
        name: "teardown_on_fault",
        main: u_teardown,
        timer: true,
    },
    Case {
        name: "last_thread_exit",
        main: u_last_exit,
        timer: true,
    },
    Case {
        name: "deadlock",
        main: u_deadlock,
        timer: false,
    },
];

/// Load case `i` into `frame` (or finish).
fn start_case(i: usize, frame: &mut TrapFrame) {
    let kk = k();
    if i >= CASES.len() {
        timer_arm(false);
        out!("F03Q END");
        halt();
    }
    kk.s = Scheduler::new(blank(), 1);
    kk.case = i;
    kk.stack_free = [true; POOL];
    kk.spawned = 0;
    kk.released = 0;
    kk.in_loop = 0;
    kk.irqs = 0;
    kk.failed_spawns = 0;
    out!("F03Q START {}", CASES[i].name);
    let main = kk
        .spawn(CASES[i].main as usize as u64, 0, 0x7000_0000 + i as u64)
        .unwrap_or_else(|_| halt());
    match kk.s.pick() {
        Pick::Switch { load, .. } if load == main.slot => {}
        _ => halt(),
    }
    // Mains receive their own tid in x0.
    kk.s.ctx_mut(main.slot).frame.x[0] = main.raw();
    load(load_slot(main.slot), frame);
    timer_arm(CASES[i].timer);
}

fn load_slot(slot: u8) -> &'static ThreadContext {
    k().s.ctx(slot)
}

fn load(ctx: &ThreadContext, frame: &mut TrapFrame) {
    *frame = ctx.frame;
    if cfg!(feature = "break-gpr") {
        // Negative control: corrupt one callee-saved register of a worker
        // resumed inside its check loop.
        let lo = addr_of!(f03_worker_loop) as u64;
        let hi = addr_of!(f03_worker_loop_end) as u64;
        if (lo..hi).contains(&frame.elr_el1) {
            frame.x[19] ^= 1 << 40;
        }
    }
    if !cfg!(feature = "break-fp") {
        // SAFETY: FP enabled in kmain; kernel code never uses FP registers.
        unsafe { restore_fp(&ctx.fp) };
    }
    if !cfg!(feature = "break-tls") {
        restore_tls(&ctx.tls);
    }
}

fn save(ctx: &mut ThreadContext, frame: &TrapFrame) {
    ctx.frame = *frame;
    // SAFETY: as in `load`.
    unsafe { save_fp(&mut ctx.fp) };
    ctx.tls = save_tls();
}

fn end_process(outcome: &str, frame: &mut TrapFrame) {
    let kk = k();
    timer_arm(false);
    let reaped = kk.s.teardown();
    kk.drain();
    let pool = kk.stack_free.iter().filter(|&&f| f).count();
    let clean =
        kk.s.used() == 0 && kk.s.held_resources() == 0 && kk.released == kk.spawned && pool == POOL;
    out!(
        "F03Q CASE {} {} spawned={} released={} failed_spawns={} pool={}/{} {}",
        CASES[kk.case].name,
        outcome,
        kk.spawned,
        kk.released,
        kk.failed_spawns,
        pool,
        POOL,
        if clean { "CLEAN" } else { "LEAK" }
    );
    out!(
        "F03Q STAT {} reaped={} switches={} preemptions={} irqs={} preempted_in_worker_loop={}",
        CASES[kk.case].name,
        reaped,
        kk.s.switches,
        kk.s.preemptions,
        kk.irqs,
        kk.in_loop
    );
    if CASES[kk.case].name == "last_thread_exit" {
        // The detached thread outlived main and ran to its exit.
        out!(
            "F03Q CHECK last_thread_exit detached_ran {}",
            if rd(3) == 1 { "OK" } else { "NO" }
        );
    }
    if CASES[kk.case].name == "preserve" {
        out!(
            "F03Q CHECK preserve preempted_in_worker_loop {}",
            if kk.in_loop >= 20 { "OK" } else { "LOW" }
        );
    }
    start_case(kk.case + 1, frame);
}

/// Act on `pick`: keep the current thread, load the next one, or end the
/// process.
fn dispatch(frame: &mut TrapFrame) {
    let kk = k();
    match kk.s.pick() {
        Pick::Same(_) => {}
        Pick::Switch { save: sv, load: ld } => {
            if let Some(sv) = sv {
                save(kk.s.ctx_mut(sv), frame);
            }
            load(kk.s.ctx(ld), frame);
            match kk.s.take_delivery(ld) {
                None => {}
                Some(Ok(Delivery::Woken)) => set(frame, 0, 0, 0),
                Some(Ok(Delivery::Joined(st))) => joined(frame, st),
                Some(Err(e)) => set(frame, 0, err_code(e), 0),
            }
            kk.drain();
        }
        Pick::ProcessExit => end_process("exit=0 (last thread)", frame),
        Pick::Deadlock => end_process("deadlock", frame),
    }
}

fn set(f: &mut TrapFrame, x0: u64, x1: u64, x2: u64) {
    f.x[0] = x0;
    f.x[1] = x1;
    f.x[2] = x2;
}

fn joined(f: &mut TrapFrame, st: ExitStatus) {
    match st {
        ExitStatus::Value(v) => set(f, v, 0, 0),
        ExitStatus::Canceled => set(f, 0, 0, 1),
    }
}

fn call(f: &mut TrapFrame) {
    let kk = k();
    let (a0, a1, a2) = (f.x[0], f.x[1], f.x[2]);
    let tid = Tid::from_raw(a0).unwrap_or(Tid { slot: 0, gen: 0 });
    let blocking = |f: &mut TrapFrame, r: Result<Call, Error>| match r {
        Ok(Call::Blocked) => {}
        Ok(Call::Done(Delivery::Woken)) => set(f, 0, 0, 0),
        Ok(Call::Done(Delivery::Joined(st))) => joined(f, st),
        Err(e) => set(f, 0, err_code(e), 0),
    };
    let unit = |f: &mut TrapFrame, r: Result<(), Error>| match r {
        Ok(()) => set(f, 0, 0, 0),
        Err(e) => set(f, 0, err_code(e), 0),
    };
    match f.x[16] {
        SYS_SPAWN => match kk.spawn(a0, a1, a2) {
            Ok(t) => set(f, t.raw(), 0, 0),
            Err(e) => set(f, 0, err_code(e), 0),
        },
        SYS_WAIT => {
            // Compare and block in one step: interrupts are masked here.
            // SAFETY: MMU off; the harness passes 8-aligned RAM addresses.
            let now = unsafe { read_volatile(a0 as *const u64) };
            let r = kk.s.ulock_wait(a0, now == a1);
            blocking(f, r)
        }
        SYS_WAKE => {
            let n = kk.s.ulock_wake(a0, a1 != 0);
            set(f, n as u64, 0, 0)
        }
        SYS_JOIN => {
            let r = kk.s.join(tid);
            blocking(f, r)
        }
        SYS_CANCEL => unit(f, kk.s.cancel(tid)),
        SYS_EXIT => {
            let st = if a1 != 0 {
                ExitStatus::Canceled
            } else {
                ExitStatus::Value(a0)
            };
            let _ = kk.s.exit(st);
        }
        SYS_YIELD => unit(f, kk.s.yield_now()),
        SYS_PARK => {
            let r = kk.s.park();
            blocking(f, r)
        }
        SYS_UNPARK => unit(f, kk.s.unpark(tid)),
        SYS_DETACH => unit(f, kk.s.detach(tid)),
        SYS_TESTCANCEL => unit(f, kk.s.testcancel()),
        SYS_BLOCKED_IN_ULOCK => {
            let live = (tid.slot as usize) < N && kk.s.tid(tid.slot) == tid;
            let b = live && matches!(kk.s.state(tid.slot), State::Blocked(Wait::Ulock(_)));
            set(f, b as u64, 0, 0)
        }
        SYS_EXIT_PROCESS => {
            let mut b = [0u8; 24];
            let s = fmt_exit(&mut b, a0);
            return end_process(s, f);
        }
        other => {
            out!("F03Q UNSUPPORTED call {other}");
            return end_process("fault=unsupported_call", f);
        }
    }
    dispatch(f)
}

fn fmt_exit(buf: &mut [u8; 24], v: u64) -> &str {
    let mut w = Buf { b: buf, n: 0 };
    let _ = write!(w, "exit={v}");
    let n = w.n;
    core::str::from_utf8(&buf[..n]).unwrap_or("exit=?")
}

struct Buf<'a> {
    b: &'a mut [u8; 24],
    n: usize,
}
impl Write for Buf<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &c in s.as_bytes() {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        Ok(())
    }
}

/// `svc #imm` from EL0 (A07 supervisor). Harness calls are `svc #0`.
fn on_svc(f: &mut TrapFrame, imm: u16) -> Outcome {
    if imm == 0 {
        call(f)
    } else {
        user_fault(f, 0x15)
    }
    Outcome::Resume
}

fn on_fault(f: &mut TrapFrame, info: &ExceptionInfo, _: Fault) -> Outcome {
    user_fault(f, info.esr_el1 >> 26);
    Outcome::Resume
}

/// An EL0 exception (EC `ec`) that is not a harness call.
fn user_fault(f: &mut TrapFrame, ec: u64) {
    out!("F03Q FAULT ec={ec:02x}");
    end_process("fault", f)
}

/// EL0 IRQ hook: A07 has acknowledged `intid` and ends it after we return.
fn on_irq(f: &mut TrapFrame, intid: u32) -> Outcome {
    let kk = k();
    if intid == TIMER_INTID {
        kk.irqs += 1;
        timer_arm(true);
        let (lo, hi) = (
            addr_of!(f03_worker_loop) as u64,
            addr_of!(f03_worker_loop_end) as u64,
        );
        let preempt = kk.s.tick();
        if preempt && (lo..hi).contains(&f.elr_el1) {
            kk.in_loop += 1;
        }
    }
    dispatch(f);
    Outcome::Resume
}

fn on_panic(ctx: &TrapContext, reason: PanicReason) {
    let (esr, elr, far) = (ctx.info.esr_el1, ctx.frame.elr_el1, ctx.info.far_el1);
    out!("F03Q PANIC kernel exception esr={esr:x} elr={elr:x} far={far:x} {reason:?}");
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc: on_svc,
    user_fault: on_fault,
    kernel_panic: on_panic,
};

#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    out!("F03Q BEGIN");
    // SAFETY: QEMU enters at EL1; vectors are 2 KiB aligned by the stub.
    unsafe {
        install_vectors();
        enable_fp();
        (*addr_of_mut!(K)).write(Kernel {
            s: Scheduler::new(blank(), 1),
            case: 0,
            stack_free: [true; POOL],
            spawned: 0,
            released: 0,
            in_loop: 0,
            irqs: 0,
            failed_spawns: 0,
        });
    }
    set_supervisor(&CALLBACKS);
    set_irq_hook(on_irq);
    gic_init();
    let mut frame = TrapFrame::new_user(0, 0);
    start_case(0, &mut frame);
    loop {
        // SAFETY: frame targets EL0t (kernel-owned SPSR) at a harness entry
        // point; MMU off, see the module limits. Every callback resumes, so
        // run_user only returns for what A07 does not pass to a callback.
        match unsafe { run_user(&mut frame) } {
            Ok(Outcome::Unsupported(u)) => {
                out!("F03Q UNSUPPORTED {u:?}");
                end_process("fault=unsupported", &mut frame)
            }
            other => {
                out!("F03Q PANIC run_user {other:?}");
                halt()
            }
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    out!("F03Q PANIC rust");
    halt()
}

// ---- EL0 side --------------------------------------------------------------
// Everything below runs at EL0. It only uses harness calls and the shared
// words; it never touches the console or kernel state.

#[inline(always)]
fn sys(n: u64, a0: u64, a1: u64, a2: u64) -> (u64, u64, u64) {
    let (r0, r1, r2);
    // SAFETY: harness call; the kernel preserves every other register.
    unsafe {
        asm!("svc #0", inlateout("x0") a0 => r0, inlateout("x1") a1 => r1,
             inlateout("x2") a2 => r2, in("x16") n, options(nostack));
    }
    (r0, r1, r2)
}

/// After a call that never returns to this thread: returning is a kernel
/// bug, so fault instead of running on.
fn not_returned() -> ! {
    // SAFETY: deliberate undefined instruction at EL0; the kernel ends the
    // process and reports `fault`, which no expected transcript contains.
    unsafe { asm!("udf #0xf03", options(noreturn)) }
}

fn exit_process(code: u64) -> ! {
    sys(SYS_EXIT_PROCESS, code, 0, 0);
    not_returned()
}

fn exit_thread(v: u64) -> ! {
    sys(SYS_EXIT, v, 0, 0);
    not_returned()
}

fn exit_canceled() -> ! {
    sys(SYS_EXIT, 0, 1, 0);
    not_returned()
}

static mut WORDS: [u64; 8] = [0; 8];

fn word(i: usize) -> *mut u64 {
    // SAFETY: index within the static array.
    unsafe { addr_of_mut!(WORDS[i]) }
}
fn rd(i: usize) -> u64 {
    // SAFETY: aligned shared word; one vCPU.
    unsafe { read_volatile(word(i)) }
}
fn wr(i: usize, v: u64) {
    // SAFETY: as above.
    unsafe { write_volatile(word(i), v) }
}

/// `while word != want { wait }`. Returns (blocked, again) counts, or Err on
/// cancellation.
fn wait_until(i: usize, want: u64) -> Result<(u64, u64), ()> {
    let (mut blocked, mut again) = (0, 0);
    loop {
        let v = rd(i);
        if v == want {
            return Ok((blocked, again));
        }
        let (_, e, _) = sys(SYS_WAIT, word(i) as u64, v, 0);
        match e {
            0 => blocked += 1,
            E_AGAIN => again += 1,
            E_CANCELED => return Err(()),
            _ => exit_thread(900 + e),
        }
    }
}

fn spawn(f: extern "C" fn(u64) -> !, arg: u64, tls: u64) -> (u64, u64) {
    let (t, e, _) = sys(SYS_SPAWN, f as usize as u64, arg, tls);
    (t, e)
}

fn join(t: u64) -> (u64, u64, u64) {
    sys(SYS_JOIN, t, 0, 0)
}

fn worker_pc() -> u64 {
    addr_of!(f03_worker) as u64
}

extern "C" fn u_preserve(_: u64) -> ! {
    let mut tids = [0u64; 3];
    for (i, t) in tids.iter_mut().enumerate() {
        let (tid, e, _) = sys(
            SYS_SPAWN,
            worker_pc(),
            0x1111_0000 + i as u64 * 0x10_0001,
            0x6000_0000 + 0x100 * i as u64,
        );
        if e != 0 {
            exit_process(10 + e);
        }
        *t = tid;
    }
    let mut worst = 0;
    for t in tids {
        let (v, e, _) = join(t);
        if e != 0 {
            exit_process(20 + e);
        }
        if v != 0 && worst == 0 {
            worst = v / 100 * 100;
        }
    }
    exit_process(worst)
}

const ROUNDS: u64 = 300;

extern "C" fn u_handoff_peer(_: u64) -> ! {
    for r in 0..ROUNDS {
        if wait_until(0, 2 * r + 1).is_err() {
            exit_canceled();
        }
        wr(0, 2 * r + 2);
        sys(SYS_WAKE, word(0) as u64, 0, 0);
    }
    exit_thread(ROUNDS)
}

extern "C" fn u_handoff(_: u64) -> ! {
    wr(0, 0);
    let (t, e) = spawn(u_handoff_peer, 0, 0x6100_0000);
    if e != 0 {
        exit_process(10 + e);
    }
    let mut blocked = 0;
    for r in 0..ROUNDS {
        match wait_until(0, 2 * r) {
            Ok((b, _)) => blocked += b,
            Err(()) => exit_process(30),
        }
        wr(0, 2 * r + 1);
        sys(SYS_WAKE, word(0) as u64, 0, 0);
    }
    let (v, e, _) = join(t);
    if e != 0 || v != ROUNDS {
        exit_process(40);
    }
    // Peer's last store: every round trip completed in order.
    if rd(0) != 2 * ROUNDS {
        exit_process(50);
    }
    // At least some waits must really have blocked (handoff, not spinning).
    exit_process(if blocked > 0 { 0 } else { 60 })
}

extern "C" fn u_wbw_waker(_: u64) -> ! {
    wr(1, 1);
    let (n, _, _) = sys(SYS_WAKE, word(1) as u64, 0, 0);
    exit_thread(n) // 0: nobody was waiting yet
}

extern "C" fn u_wbw_unparker(main: u64) -> ! {
    let (_, e, _) = sys(SYS_UNPARK, main, 0, 0);
    exit_thread(e)
}

extern "C" fn u_wake_before_wait(me_tid: u64) -> ! {
    // Timer off: the order below is exact.
    wr(1, 0);
    let (t, _) = spawn(u_wbw_waker, 0, 0x6200_0000);
    sys(SYS_YIELD, 0, 0, 0); // waker stores 1 and wakes nobody, then exits
    let (_, e, _) = sys(SYS_WAIT, word(1) as u64, 0, 0); // expected 0, word is 1
    if e != E_AGAIN {
        exit_process(1);
    }
    if join(t) != (0, 0, 0) {
        exit_process(2);
    }
    // Park permit: unpark arrives before park.
    if sys(SYS_TESTCANCEL, 0, 0, 0).1 != 0 {
        exit_process(3);
    }
    let (t2, _) = spawn(u_wbw_unparker, me_tid, 0x6200_0100);
    sys(SYS_YIELD, 0, 0, 0);
    let (_, e, _) = sys(SYS_PARK, 0, 0, 0);
    if e != 0 {
        exit_process(4);
    }
    if join(t2) != (0, 0, 0) {
        exit_process(5);
    }
    exit_process(0)
}

extern "C" fn u_blocker(_: u64) -> ! {
    match wait_until(2, 1) {
        Ok(_) => exit_thread(77),
        Err(()) => exit_canceled(),
    }
}

extern "C" fn u_cancel_first(_: u64) -> ! {
    // Gate on a yield loop: yield is not a cancellation point, so however the
    // timer interleaves us with main, the cancel is pending before testcancel.
    while rd(5) == 0 {
        sys(SYS_YIELD, 0, 0, 0);
    }
    let (_, e, _) = sys(SYS_TESTCANCEL, 0, 0, 0);
    if e == E_CANCELED {
        exit_canceled();
    }
    exit_thread(78)
}

extern "C" fn u_cancel(_: u64) -> ! {
    wr(2, 0);
    // Interrupt a blocked thread.
    let (t1, _) = spawn(u_blocker, 0, 0x6300_0000);
    // Cancel only once t1 is blocked in its wait. A cancel that lands before
    // the wait is seen at the wait's own cancellation point instead, which
    // would hide a cancel that fails to interrupt a blocked thread.
    while sys(SYS_BLOCKED_IN_ULOCK, t1, 0, 0).0 != 1 {
        sys(SYS_YIELD, 0, 0, 0);
    }
    sys(SYS_CANCEL, t1, 0, 0);
    if join(t1) != (0, 0, 1) {
        exit_process(1);
    }
    if join(t1).1 != E_NOTHREAD {
        exit_process(2);
    }
    // Deferred: canceled before it ever ran, observed at its first point.
    wr(5, 0);
    let (t2, _) = spawn(u_cancel_first, 0, 0x6300_0100);
    sys(SYS_CANCEL, t2, 0, 0);
    wr(5, 1);
    if join(t2) != (0, 0, 1) {
        exit_process(3);
    }
    exit_process(0)
}

extern "C" fn u_parker(_: u64) -> ! {
    loop {
        let (_, e, _) = sys(SYS_PARK, 0, 0, 0);
        if e == E_CANCELED {
            exit_canceled();
        }
    }
}

extern "C" fn u_capacity(_: u64) -> ! {
    for i in 0..(N as u64 - 1) {
        if spawn(u_parker, 0, 0x6400_0000 + i).1 != 0 {
            exit_process(1);
        }
    }
    if spawn(u_parker, 0, 0x6400_00ff).1 != E_FULL {
        exit_process(2);
    }
    // The table is still usable: the process ends with everything released.
    exit_process(0)
}

extern "C" fn u_faulter(_: u64) -> ! {
    sys(SYS_YIELD, 0, 0, 0);
    // SAFETY: deliberate undefined instruction at EL0.
    unsafe { asm!("udf #3") };
    exit_thread(0)
}

extern "C" fn u_teardown(_: u64) -> ! {
    wr(2, 0);
    let (t1, _) = spawn(u_blocker, 0, 0x6500_0000);
    spawn(u_parker, 0, 0x6500_0100);
    spawn(u_faulter, 0, 0x6500_0200);
    join(t1);
    exit_process(99)
}

/// Detached thread: blocks on word 6 until main has detached it, so it is
/// live at detach whatever the timer does, then outlives main.
extern "C" fn u_late(_: u64) -> ! {
    if wait_until(6, 1).is_err() {
        exit_canceled();
    }
    for _ in 0..3 {
        sys(SYS_YIELD, 0, 0, 0);
    }
    wr(3, 1);
    exit_thread(4)
}

extern "C" fn u_last_exit(_: u64) -> ! {
    wr(3, 0);
    wr(6, 0);
    let (t, _) = spawn(u_late, 0, 0x6600_0000);
    sys(SYS_DETACH, t, 0, 0);
    // Open the gate only after detach: the thread cannot have exited yet.
    wr(6, 1);
    sys(SYS_WAKE, word(6) as u64, 0, 0);
    exit_thread(3)
}

extern "C" fn u_deadlock(_: u64) -> ! {
    wr(4, 0);
    let _ = wait_until(4, 1);
    exit_process(1)
}
