//! Standalone QEMU guest for K01 (kernel/pthread). MMU off, one vCPU, EL1.
//!
//! Runs the EL0 program in `user.rs` once per seed through the real trap
//! vectors (tirol-traps) and tirol-pthread's `Process::dispatch` on F03 with
//! F04-shaped ports. SVC and timer callbacks save the live frame to
//! the scheduler and the next thread's frame and TPIDRRO_EL0 are
//! loaded before `eret`. Each seed picks a preemption rate; the kernel
//! preempts after a call with probability 1/k and takes a `swtch_pri` yield
//! with probability 1/2.
//!
//! Prints `PTHQ s=<seed> <line>` for each line the program writes and
//! `PTHQ STAT s=<seed> ...` when a seed ends; `PTHQ END` after the last seed.
//! When every thread is blocked without a deadline the kernel hangs (as a deadlocked process
//! would); the runner reports that as a timeout.
//! This is K01 evidence only, not the Tirol kernel.
#![no_std]
#![no_main]

mod user;

use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::ptr::{read_volatile, write_volatile};

use tirol_pthread::env::{Fault as MemFault, Ports, Threads, Tid, UserMem, Vm};
use tirol_pthread::process::{Env, Outcome as K01, Process};
use tirol_pthread::stubs::ports::StubPorts;
use tirol_pthread::threads::{F03Threads, Next};
use tirol_traps::arch::{install_vectors, run_user, set_supervisor};
use tirol_traps::frame::SPSR_C;
use tirol_traps::*;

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
    "2:  b guest_main",
    ".ltorg",
);

const SEEDS: u64 = 100;
/// Wait key for main after it exits while other threads drain (no user
/// address is 1).
const HALTED: u64 = 1;
/// QEMU virt RAM (-m 512M); user copies must stay inside it.
const RAM: core::ops::Range<u64> = 0x4000_0000..0x6000_0000;
const UART: usize = 0x0900_0000;

// GICv3 setup and physical timer from kernel/threads/qemu/src/main.rs.
const GICD: usize = 0x0800_0000;
const GICR_SGI: usize = 0x080A_0000 + 0x1_0000;
const TIMER_INTID: u32 = 30;
const TICK: u64 = 12500;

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

struct Counter;
impl tirol_pthread::env::Clock for Counter {
    fn now_ns(&self) -> u64 {
        let (ticks, hz): (u64, u64);
        // SAFETY: read-only architectural counter and frequency at EL1.
        unsafe {
            asm!("isb","mrs {}, cntpct_el0","mrs {}, cntfrq_el0",out(reg)ticks,out(reg)hz,options(nostack));
        }
        ticks / hz * 1_000_000_000 + (ticks % hz) * 1_000_000_000 / hz
    }
}

fn on_irq(f: &mut TrapFrame, intid: u32) -> Outcome {
    if intid != TIMER_INTID {
        return Outcome::Exit(97);
    }
    let k = k();
    k.irqs += 1;
    k.proc_.tick(&mut k.threads, &Counter);
    timer_arm(k.proc_.next_deadline().is_some());
    k.threads.preempt();
    switch(k, f, true)
}

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011 at 0x09000000; MMU off, so device memory.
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

/// copyin/copyout with the MMU off: any RAM address, any alignment.
struct RawMem;

fn range_ok(va: u64, n: u64) -> Result<(), MemFault> {
    match va.checked_add(n) {
        Some(end) if va >= RAM.start && end <= RAM.end => Ok(()),
        _ => Err(MemFault),
    }
}

impl UserMem for RawMem {
    fn read_u32(&self, va: u64) -> Result<u32, MemFault> {
        range_ok(va, 4)?;
        // SAFETY: inside RAM; unaligned reads go byte-wise via read_unaligned.
        Ok(unsafe { (va as *const u32).read_unaligned() })
    }
    fn read_u64(&self, va: u64) -> Result<u64, MemFault> {
        range_ok(va, 8)?;
        // SAFETY: as above.
        Ok(unsafe { (va as *const u64).read_unaligned() })
    }
    fn write_u32(&mut self, va: u64, v: u32) -> Result<(), MemFault> {
        range_ok(va, 4)?;
        // SAFETY: as above.
        unsafe { (va as *mut u32).write_unaligned(v) };
        Ok(())
    }
    fn write_u64(&mut self, va: u64, v: u64) -> Result<(), MemFault> {
        range_ok(va, 8)?;
        // SAFETY: as above.
        unsafe { (va as *mut u64).write_unaligned(v) };
        Ok(())
    }
}

/// No kernel-allocated stacks here: the program passes its own
/// (PTHREAD_START_CUSTOM) and runs no workqueue.
struct NoVm;

impl Vm for NoVm {
    fn map_stack(&mut self, _: u64, _: u64) -> Option<u64> {
        None
    }
    fn unmap(&mut self, _: u64, _: u64) -> bool {
        true
    }
    fn page_size(&self) -> u64 {
        0x4000
    }
}

struct K {
    threads: F03Threads<16>,
    ports: StubPorts<16>,
    proc_: Process,
    seed: u64,
    rng: u64,
    k: u64,
    main: Tid,
    #[cfg(feature = "never-expire")]
    reported: bool,
    irqs: u64,
    calls: u64,
    blocks: u64,
    line: [u8; 128],
    n: usize,
}

impl K {
    fn next(&mut self) -> u64 {
        // SplitMix64.
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

struct Global(UnsafeCell<MaybeUninit<K>>);
// SAFETY: one vCPU, interrupts masked; only the boot path and the SVC/IRQ
// callback touch it, never at the same time.
unsafe impl Sync for Global {}
static G: Global = Global(UnsafeCell::new(MaybeUninit::uninit()));

fn k() -> &'static mut K {
    // SAFETY: initialised by run_seed before any user code runs.
    unsafe { (*G.0.get()).assume_init_mut() }
}

fn ok(f: &mut TrapFrame, v: u64) {
    f.spsr_el1 &= !SPSR_C;
    f.x[0] = v;
}

fn set_tpidrro(v: u64) {
    // SAFETY: EL1 write of the EL0 read-only thread register.
    unsafe { asm!("msr tpidrro_el0, {}", in(reg) v, options(nomem, nostack)) };
}

/// Save `f` for the current thread when `save`, then load whatever runs next.
fn switch(k: &mut K, f: &mut TrapFrame, save: bool) -> Outcome {
    if save {
        let t = k.threads.current();
        *k.threads.frame_mut(t) = *f;
    }
    let next = loop {
        let next = k.threads.schedule();
        if next != Next::AllBlocked || k.proc_.next_deadline().is_none() {
            break next;
        }
        // No EL0 context to take an IRQ. WFI returns with the timer pending
        // even under DAIF.I. Service it here before picking a saved frame.
        timer_arm(true);
        // SAFETY: single CPU, EL1 interrupts remain masked throughout.
        unsafe {
            asm!("wfi", options(nostack));
        }
        k.proc_.tick(&mut k.threads, &Counter);
        timer_arm(k.proc_.next_deadline().is_some());
        #[cfg(feature = "never-expire")]
        if !k.reported
            && k.proc_
                .next_deadline()
                .is_some_and(|d| d <= tirol_pthread::env::Clock::now_ns(&Counter))
            && k.threads.runnable() == 0
        {
            out!("PTHQ TIMED overdue");
            k.reported = true;
        }
    };
    match next {
        Next::Run(t) => {
            *f = *k.threads.frame_mut(t);
            set_tpidrro(k.threads.tpidrro(t));
            Outcome::Resume
        }
        Next::AllBlocked if k.threads.live() == 1 && k.threads.waiters(HALTED) == 1 => {
            // Only main is left, parked after exit(0): the seed is done.
            let ok = k.threads.runnable() == 0 && k.ports.live() == 1;
            Outcome::Exit(if ok { 0 } else { 90 })
        }
        // Live threads, none runnable, no timeouts: a real hang.
        Next::AllBlocked => {
            #[cfg(feature = "drop-waiter")]
            if k.proc_.dropped_waiter {
                out!("PTHQ DROP_WAITER all_blocked");
            }
            loop {
                // SAFETY: parks the vCPU forever.
                unsafe { asm!("wfe", options(nomem, nostack)) };
            }
        }
        Next::Empty => Outcome::Exit(91),
    }
}

fn user_svc(f: &mut TrapFrame, imm: u16) -> Outcome {
    let k = k();
    if imm != 0x80 {
        out!("PTHQ s={} FAIL svc imm {imm:#x}", k.seed);
        return Outcome::Exit(92);
    }
    k.calls += 1;
    match f.x[16] {
        user::SYS_WRITE => {
            let (buf, len) = (f.x[1], f.x[2]);
            if f.x[0] != 1 || range_ok(buf, len).is_err() {
                return Outcome::Exit(93);
            }
            for i in 0..len {
                // SAFETY: checked inside RAM.
                let c = unsafe { read_volatile((buf + i) as *const u8) };
                if c == b'\n' {
                    let s = core::str::from_utf8(&k.line[..k.n]).unwrap_or("<bad utf8>");
                    out!("PTHQ s={} {}", k.seed, s);
                    k.n = 0;
                } else if k.n < k.line.len() {
                    k.line[k.n] = c;
                    k.n += 1;
                }
            }
            ok(f, len);
        }
        user::SYS_EXIT => {
            let code = f.x[0];
            if code != 0 || k.threads.current() != k.main {
                out!("PTHQ s={} FAIL exit {code}", k.seed);
                return Outcome::Exit(94);
            }
            // Main is done; let the others finish exiting.
            k.threads.block_current(HALTED);
            return switch(k, f, true);
        }
        user::SYS_WAITERS => {
            let n = k.threads.waiters(f.x[0]);
            ok(f, n as u64);
        }
        user::SYS_YIELD => {
            ok(f, 0);
            if k.next() % 2 == 0 {
                k.threads.preempt();
                return switch(k, f, true);
            }
            return Outcome::Resume;
        }
        _ => {
            let t = k.threads.current();
            let armed = k.proc_.next_deadline().is_some();
            let r = {
                let mut env = Env {
                    clock: &Counter,
                    threads: &mut k.threads,
                    ports: &mut k.ports,
                    mem: &mut RawMem,
                    vm: &mut NoVm,
                };
                k.proc_.dispatch(&mut env, f)
            };
            match r {
                K01::Resume => {}
                K01::Blocked => {
                    k.blocks += 1;
                    if !armed && k.proc_.next_deadline().is_some() {
                        timer_arm(true);
                    }
                    return switch(k, f, true);
                }
                K01::ThreadExit => {
                    k.ports.thread_ended(t);
                    return switch(k, f, false);
                }
                K01::Unsupported(w) => {
                    out!("PTHQ s={} UNSUPPORTED {w}", k.seed);
                    return Outcome::Exit(95);
                }
                K01::NotMine => {
                    out!("PTHQ s={} FAIL call {}", k.seed, f.x[16] as i64);
                    return Outcome::Exit(96);
                }
            }
        }
    }
    if k.next() % k.k == 0 {
        k.threads.preempt();
        return switch(k, f, true);
    }
    Outcome::Resume
}

fn user_fault(f: &mut TrapFrame, _: &ExceptionInfo, fault: Fault) -> Outcome {
    out!("PTHQ s={} FAULT {:?} elr={:#x}", k().seed, fault, f.elr_el1);
    Outcome::Fault(fault)
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "PTHQ KPANIC ec={:02x} reason={:?}",
        classify::esr_ec(ctx.info.esr_el1),
        reason
    );
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc,
    user_fault,
    kernel_panic,
};

fn run_seed(seed: u64) -> bool {
    // SAFETY: no user code is running; this (re)initialises the state.
    unsafe {
        (*G.0.get()).write(K {
            threads: F03Threads::new(),
            ports: StubPorts::default(),
            proc_: Process::new(4),
            seed,
            rng: seed,
            k: 0,
            main: 0,
            #[cfg(feature = "never-expire")]
            reported: false,
            irqs: 0,
            calls: 0,
            blocks: 0,
            line: [0; 128],
            n: 0,
        });
    }
    let k = k();
    k.k = 2 + k.next() % 32;

    // Stand-in for dyld/libpthread main-thread setup (not K01): main's
    // pthread_t, TSD base and thread port.
    let me = user::pth_addr(user::THREADS);
    let mut f = TrapFrame::new_user(user::main as usize as u64, user::main_stack_top());
    f.x[0] = me;
    f.x[1] = seed;
    k.main = k.threads.adopt_main(f);
    let tsd = me + user::TSD_OFF;
    k.threads.set_tpidrro(k.main, tsd);
    let port = k.ports.thread_port(k.main).unwrap();
    let mut m = RawMem;
    let _ = m.write_u64(tsd, me);
    let _ = m.write_u64(tsd + user::MTS_SLOT * 8, port as u64);
    set_tpidrro(tsd);

    // SAFETY: MMU off, one vCPU; the program only touches its own statics
    // and the stacks it passes to bsdthread_create.
    let r = unsafe { run_user(&mut f) };
    timer_arm(false);
    let k = self::k();
    out!(
        "PTHQ STAT s={seed} k={} calls={} switches={} blocks={} timer_irqs={} result={:?}",
        k.k,
        k.calls,
        k.threads.switches(),
        k.blocks,
        k.irqs,
        r
    );
    matches!(r, Ok(Outcome::Exit(0)))
}

#[unsafe(no_mangle)]
extern "C" fn guest_main() -> ! {
    out!("PTHQ BEGIN seeds={SEEDS}");
    // SAFETY: QEMU's ELF boot enters at EL1 (virtualization=off, secure=off).
    unsafe { install_vectors() };
    set_supervisor(&CALLBACKS);
    tirol_traps::arch::set_irq_hook(on_irq);
    gic_init();
    let mut pass = 0;
    for seed in 0..SEEDS {
        if run_seed(seed) {
            pass += 1;
        } else {
            break;
        }
    }
    out!("PTHQ END pass={pass}");
    loop {
        // SAFETY: nothing else to do.
        unsafe { asm!("wfe") };
    }
}

#[panic_handler]
fn panic(p: &core::panic::PanicInfo<'_>) -> ! {
    out!("PTHQ RUST_PANIC {p}");
    loop {}
}
