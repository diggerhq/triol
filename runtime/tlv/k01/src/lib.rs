//! L01 test harness kernel (test configuration only, not Tirol's kernel).
//!
//! Runs the EL0 TLV driver (`harness/driver.c`) and the guest TLV runtime on
//! the real thread stack underneath: A07's trap vectors (`tirol-traps`), K01's
//! `Process::dispatch` (`tirol-pthread`) over F03's scheduler (`F03Threads`).
//! EL0 threads are made by `bsdthread_create`, ended by `bsdthread_terminate`
//! and joined with `ulock_wait`/`ulock_wake`, all through K01.
//!
//! What is still a stand-in here (none of it TLV):
//! - `write` (4) and `exit` (1): B-side calls no merged component serves yet;
//!   `write(1, ...)` becomes `L01 T ...` lines.
//! - `swtch_pri` (Mach trap -59) as a plain yield.
//! - `svc #0x7e` op 6: timer ticks so far, so the driver can prove preemption.
//! - The initial thread's setup (dyld/C04): TPIDRRO_EL0 = 0, as C04 expects.
//! - FP/SIMD state per thread: F03 has `save_fp`/`restore_fp` but K01's
//!   `F03Threads` does not switch it, so this kernel does, lazily.
//!
//! The timer is the EL1 physical timer (PPI 30) on a GICv3, as in F03's guest.
//! Stops from the TLV runtime (`brk #0x4c01`, reason in x16) and K01's
//! `Outcome::Unsupported` both become `T0 UNSUPPORTED <launch> <what>` records.
#![no_std]

use core::arch::asm;
use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::ptr::{addr_of, read_volatile, write_volatile};

use tirol_pthread::abi::sys;
use tirol_pthread::env::{Fault as MemFault, Threads, Tid, UserMem, Vm};
use tirol_pthread::process::{Env, Outcome as K01, Process};
use tirol_pthread::stubs::ports::StubPorts;
use tirol_pthread::threads::{F03Threads, Next};
use tirol_threads::arch::{enable_fp, restore_fp, save_fp};
use tirol_threads::state::FpState;
use tirol_traps::arch::{install_vectors, run_user, set_irq_hook, set_supervisor};
use tirol_traps::frame::SPSR_C;
use tirol_traps::*;

unsafe extern "C" {
    static __tlv_text_start: u8;
    static __tlv_text_end: u8;
    static __el0_stack_top: u8;
    fn el0_main(launch: u64);
    fn power_off() -> !;
}

const LAUNCHES: u64 = 6;
const N: usize = 16;
/// Wait key for the initial thread after `exit` while others finish.
const HALTED: u64 = 1;
/// QEMU virt RAM (-m 256M); every user copy must stay inside it.
const RAM: core::ops::Range<u64> = 0x4000_0000..0x5000_0000;
const UART: usize = 0x0900_0000;

const SYS_EXIT: u64 = 1;
const SYS_WRITE: u64 = 4;
const SYS_SWTCH_PRI: u64 = -59i64 as u64;
/// `svc #0x7e` harness op (harness/common.h CTL_TICKS).
const CTL_TICKS: u64 = 6;

/// guest/tlv.h: `brk #TLV_BRK_STOP` with the reason in x16.
const TLV_BRK_STOP: u16 = 0x4c01;
const STOPS: [&str; 5] = [
    "",
    "tlv_unregistered_image",
    "tlv_arena_full",
    "tlv_bad_key",
    "tlv_atexit_rounds",
];

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            // SAFETY: QEMU virt PL011; MMU off, so device memory.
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

// ---- K01 environment ---------------------------------------------------------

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
        // SAFETY: inside RAM, MMU off.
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

/// The driver passes its own stacks (PTHREAD_START_CUSTOM); no workqueue.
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

// ---- kernel state ------------------------------------------------------------

#[derive(Default)]
struct Counts {
    register: u64,
    create: u64,
    terminate: u64,
    ulock_wait: u64,
    ulock_wake: u64,
}

struct K {
    threads: F03Threads<N>,
    ports: StubPorts<N>,
    proc_: Process,
    launch: u64,
    ticks: u64,
    /// Per-slot FP/SIMD state and the thread it belongs to.
    fp: [FpState; N],
    fp_tid: [Tid; N],
    /// Whose FP/SIMD state is in the registers now.
    fp_live: Tid,
    calls: Counts,
    end: (&'static str, u64),
    line: [u8; 160],
    n: usize,
}

struct Global(UnsafeCell<MaybeUninit<K>>);
// SAFETY: one vCPU; EL1 runs with IRQs masked, so only one trap callback
// touches it at a time.
unsafe impl Sync for Global {}
static G: Global = Global(UnsafeCell::new(MaybeUninit::uninit()));
static mut TOTAL_TICKS: u64 = 0;

fn k() -> &'static mut K {
    // SAFETY: written by `launch` before any user code runs.
    unsafe { (*G.0.get()).assume_init_mut() }
}

fn slot(t: Tid) -> usize {
    (t & 0xff) as usize % N
}

fn lib_range() -> core::ops::Range<u64> {
    // Linker-script symbols; only their addresses are used.
    addr_of!(__tlv_text_start) as u64..addr_of!(__tlv_text_end) as u64
}

fn ok(f: &mut TrapFrame, v: u64) {
    f.spsr_el1 &= !SPSR_C;
    f.x[0] = v;
}

fn hw_tpidrro(v: u64) {
    // SAFETY: EL1 write of the EL0 read-only thread register.
    unsafe { asm!("msr tpidrro_el0, {}", in(reg) v, options(nomem, nostack)) };
}

/// Make `t`'s FP/SIMD state the live one (a new thread starts from zero).
fn fp_switch(k: &mut K, t: Tid) {
    if k.fp_live == t || cfg!(feature = "break-fp-switch") {
        return;
    }
    // SAFETY: FP enabled in tlv_kmain; this kernel is soft-float.
    unsafe { save_fp(&mut k.fp[slot(k.fp_live)]) };
    let s = slot(t);
    if k.fp_tid[s] != t {
        k.fp[s] = FpState::ZERO;
        k.fp_tid[s] = t;
    }
    // SAFETY: as above.
    unsafe { restore_fp(&k.fp[s]) };
    k.fp_live = t;
}

/// Save `f` for the current thread when `save`, then load whatever runs next.
fn switch(k: &mut K, f: &mut TrapFrame, save: bool) -> Outcome {
    if save {
        let t = k.threads.current();
        *k.threads.frame_mut(t) = *f;
    }
    match k.threads.schedule() {
        Next::Run(t) => {
            fp_switch(k, t);
            *f = *k.threads.frame_mut(t);
            hw_tpidrro(k.threads.tpidrro(t));
            Outcome::Resume
        }
        // Only the initial thread is left, parked after exit: the launch ends.
        Next::AllBlocked if k.threads.live() == 1 && k.threads.waiters(HALTED) == 1 => {
            Outcome::Exit(0)
        }
        Next::AllBlocked => {
            k.end = ("DEADLOCK", k.threads.live() as u64);
            Outcome::Exit(1)
        }
        Next::Empty => {
            k.end = ("EMPTY", 0);
            Outcome::Exit(1)
        }
    }
}

fn write_lines(k: &mut K, buf: u64, len: u64) {
    for i in 0..len {
        // SAFETY: range checked by the caller; MMU off.
        let c = unsafe { read_volatile((buf + i) as *const u8) };
        if c == b'\n' {
            let s = core::str::from_utf8(&k.line[..k.n]).unwrap_or("<bad utf8>");
            out!("L01 T {s}");
            k.n = 0;
        } else if k.n < k.line.len() {
            k.line[k.n] = c;
            k.n += 1;
        }
    }
}

fn user_svc(f: &mut TrapFrame, imm: u16) -> Outcome {
    let k = k();
    if lib_range().contains(&(f.elr_el1 - 4)) {
        out!("L01 K CALL_FROM_LIB {}", k.launch);
        k.end = ("FAULT", f.elr_el1);
        return Outcome::Exit(1);
    }
    if imm == 0x7e && f.x[16] == CTL_TICKS {
        ok(f, k.ticks);
        return Outcome::Resume;
    }
    if imm != 0x80 {
        k.end = ("BADSVC", u64::from(imm));
        return Outcome::Exit(1);
    }
    match f.x[16] {
        SYS_WRITE => {
            let (fd, buf, len) = (f.x[0], f.x[1], f.x[2]);
            if fd != 1 || range_ok(buf, len).is_err() {
                k.end = ("BADWRITE", buf);
                return Outcome::Exit(1);
            }
            write_lines(k, buf, len);
            ok(f, len);
            Outcome::Resume
        }
        SYS_EXIT => {
            k.end = ("END", f.x[0]);
            if k.threads.live() == 1 {
                return Outcome::Exit(0);
            }
            // Others are still on their way out (past their join gate).
            k.threads.block_current(HALTED);
            switch(k, f, true)
        }
        SYS_SWTCH_PRI => {
            ok(f, 0);
            k.threads.preempt();
            switch(k, f, true)
        }
        nr => {
            match nr {
                sys::BSDTHREAD_REGISTER => k.calls.register += 1,
                sys::BSDTHREAD_CREATE => k.calls.create += 1,
                sys::BSDTHREAD_TERMINATE => k.calls.terminate += 1,
                sys::ULOCK_WAIT => k.calls.ulock_wait += 1,
                sys::ULOCK_WAKE => k.calls.ulock_wake += 1,
                _ => {}
            }
            let t = k.threads.current();
            let r = {
                let mut env = Env {
                    threads: &mut k.threads,
                    ports: &mut k.ports,
                    mem: &mut RawMem,
                    vm: &mut NoVm,
                };
                k.proc_.dispatch(&mut env, f)
            };
            match r {
                K01::Resume => Outcome::Resume,
                K01::Blocked => switch(k, f, true),
                K01::ThreadExit => {
                    k.ports.thread_ended(t);
                    switch(k, f, false)
                }
                K01::Unsupported(w) => {
                    out!("T0 UNSUPPORTED {} {w}", k.launch);
                    k.end = ("UNSUPPORTED", nr);
                    Outcome::Exit(1)
                }
                K01::NotMine => {
                    k.end = ("BADCALL", nr);
                    Outcome::Exit(1)
                }
            }
        }
    }
}

fn user_fault(f: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
    let k = k();
    let lib = lib_range().contains(&f.elr_el1);
    match fault {
        Fault::Breakpoint(TLV_BRK_STOP) if lib && (1..STOPS.len() as u64).contains(&f.x[16]) => {
            let why = f.x[16];
            out!("T0 UNSUPPORTED {} {}", k.launch, STOPS[why as usize]);
            k.end = ("STOP", why);
        }
        Fault::Breakpoint(imm) => {
            let at = if lib { "lib" } else { "other" };
            out!("L01 K BRK {} {imm:#x} {at}", k.launch);
            k.end = ("TRAP", u64::from(imm));
        }
        _ => {
            out!(
                "L01 K FAULT {} esr={:#x} elr={:#x} far={:#x}",
                k.launch,
                info.esr_el1,
                f.elr_el1,
                info.far_el1
            );
            k.end = ("FAULT", info.esr_el1);
        }
    }
    Outcome::Exit(1)
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "L01 K PANIC esr={:#x} elr={:#x} {reason:?}",
        ctx.info.esr_el1,
        ctx.frame.elr_el1
    );
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc,
    user_fault,
    kernel_panic,
};

// ---- GICv3 and the EL1 physical timer (as kernel/threads/qemu) ----------------

const GICD: usize = 0x0800_0000;
const GICR: usize = 0x080A_0000;
const GICR_SGI: usize = GICR + 0x1_0000;
const TIMER_INTID: u32 = 30;
const SLICE: u64 = 3000;

fn mmio_w(a: usize, v: u32) {
    // SAFETY: QEMU virt GIC registers, device memory with the MMU off.
    unsafe { write_volatile(a as *mut u32, v) }
}
fn mmio_r(a: usize) -> u32 {
    // SAFETY: as above.
    unsafe { read_volatile(a as *const u32) }
}

fn gic_init() {
    mmio_w(GICD, (1 << 4) | (1 << 1) | 1); // ARE, EnableGrp1, EnableGrp0
    let waker = GICR + 0x14;
    mmio_w(waker, mmio_r(waker) & !(1 << 1));
    while mmio_r(waker) & (1 << 2) != 0 {}
    mmio_w(GICR_SGI + 0x80, mmio_r(GICR_SGI + 0x80) | 1 << TIMER_INTID); // group 1
                                                                         // SAFETY: byte-wide priority register.
    unsafe { write_volatile((GICR_SGI + 0x400 + TIMER_INTID as usize) as *mut u8, 0x80) };
    mmio_w(GICR_SGI + 0x100, 1 << TIMER_INTID); // ISENABLER0
                                                // SAFETY: ICC_SRE_EL1.SRE, ICC_PMR_EL1, ICC_IGRPEN1_EL1 at EL1.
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
        asm!("msr cntp_tval_el0, {}", in(reg) SLICE, options(nostack));
        asm!("msr cntp_ctl_el0, {}", "isb", in(reg) u64::from(on), options(nostack));
    }
}

/// EL0 IRQ: A07 acknowledged `intid` and ends it after this returns.
fn on_irq(f: &mut TrapFrame, intid: u32) -> Outcome {
    if intid != TIMER_INTID {
        return Outcome::Resume;
    }
    let k = k();
    k.ticks += 1;
    // SAFETY: single vCPU, IRQs masked at EL1.
    unsafe { TOTAL_TICKS += 1 };
    timer_arm(true);
    k.threads.preempt();
    switch(k, f, true)
}

// ---- launches ------------------------------------------------------------------

fn launch(n: u64) {
    // SAFETY: no user code runs; this (re)initialises the kernel state.
    unsafe {
        (*G.0.get()).write(K {
            threads: F03Threads::new(),
            ports: StubPorts::default(),
            proc_: Process::new(4),
            launch: n,
            ticks: 0,
            fp: [FpState::ZERO; N],
            fp_tid: [0; N],
            fp_live: 0,
            calls: Counts::default(),
            end: ("NOEND", 0),
            line: [0; 160],
            n: 0,
        });
    }
    let k = k();
    out!("L01 K START {n}");
    // Stand-in for dyld/C04: the initial thread, TPIDRRO_EL0 = 0.
    let sp = addr_of!(__el0_stack_top) as u64;
    let mut f = TrapFrame::new_user(el0_main as usize as u64, sp);
    f.x[0] = n;
    let main = k.threads.adopt_main(f);
    k.threads.set_tpidrro(main, 0);
    hw_tpidrro(0);
    k.fp_tid[slot(main)] = main;
    k.fp_live = main;
    // SAFETY: FP enabled; every launch starts from a clean FP/SIMD file.
    unsafe { restore_fp(&FpState::ZERO) };
    timer_arm(true);
    // SAFETY: MMU off, one vCPU; frame targets EL0t at the driver's entry.
    let r = unsafe { run_user(&mut f) };
    timer_arm(false);
    let k = self::k();
    if !matches!(r, Ok(Outcome::Exit(_))) {
        out!("L01 K RESULT {n} {r:?}");
    }
    let (what, v) = k.end;
    out!("L01 K {what} {n} {v:#x}");
    if n == 1 {
        let c = &k.calls;
        out!(
            "L01 K K01 {n} bsdthread_register {} bsdthread_create {} bsdthread_terminate {} live {}",
            c.register,
            c.create,
            c.terminate,
            k.threads.live()
        );
    }
}

#[unsafe(no_mangle)]
extern "C" fn tlv_kmain() -> ! {
    out!("L01 K BOOT");
    // SAFETY: QEMU enters the ELF at EL1 (virtualization=off, secure=off).
    unsafe {
        install_vectors();
        enable_fp();
    }
    set_supervisor(&CALLBACKS);
    set_irq_hook(on_irq);
    gic_init();
    for n in 1..=LAUNCHES {
        launch(n);
    }
    // SAFETY: read after the last launch.
    let t = unsafe { TOTAL_TICKS };
    out!("L01 K PREEMPTED {}", if t > 0 { "yes" } else { "no" });
    out!("L01 K END");
    // SAFETY: PSCI SYSTEM_OFF in boot.S.
    unsafe { power_off() }
}

#[panic_handler]
fn panic(p: &core::panic::PanicInfo<'_>) -> ! {
    out!("L01 K RUST_PANIC {p}");
    // SAFETY: as above.
    unsafe { power_off() }
}
