//! Standalone QEMU probe for kernel/traps (A07). MMU off, one vCPU, EL1.
//!
//! Runs the raw EL0 probe through the real vectors and prints `TRAPQ` lines.
//! It ends with a deliberate EL1 exception that must reach the panic hook.
//! This is trap-layer evidence only; integrated hardware success is B03's.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU64, Ordering};

use tirol_traps::arch::{install_vectors, probe_addr, run_user, set_supervisor, EnterError};
use tirol_traps::frame::{SPSR_C, USER_SPSR};
use tirol_traps::probe::*;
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
    "2:  b probe_main",
    ".ltorg",
);

const UART: usize = 0x0900_0000;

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

static BASE: AtomicU64 = AtomicU64::new(0);

fn first_bad(frame: &TrapFrame, skip_x0: bool) -> Option<&'static str> {
    const NAMES: [&str; 31] = [
        "x0", "x1", "x2", "x3", "x4", "x5", "x6", "x7", "x8", "x9", "x10", "x11", "x12", "x13",
        "x14", "x15", "x16", "x17", "x18", "x19", "x20", "x21", "x22", "x23", "x24", "x25", "x26",
        "x27", "x28", "x29", "x30",
    ];
    let s = sentinels();
    let start = usize::from(skip_x0);
    (start..31)
        .find(|&n| frame.x[n] != s[n])
        .map(|n| NAMES[n])
        .or(if frame.sp_el0 != SENTINEL_SP {
            Some("sp_el0")
        } else {
            None
        })
}

fn check(imm: u16, frame: &TrapFrame, elr_off: u64, spsr: u64, skip_x0: bool) {
    let base = BASE.load(Ordering::Relaxed);
    let bad = if frame.elr_el1 != base + elr_off {
        Some("elr_el1")
    } else if frame.spsr_el1 != spsr {
        Some("spsr_el1")
    } else if skip_x0 && frame.x[0] != RESULT_X0 {
        Some("x0")
    } else {
        first_bad(frame, skip_x0)
    };
    match bad {
        None => out!("TRAPQ SVC {imm:02x} OK"),
        Some(r) => out!("TRAPQ SVC {imm:02x} BAD {r}"),
    }
}

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    match imm {
        SVC_CHECK_ENTRY => check(imm, frame, 4, USER_SPSR, false),
        SVC_CHECK_KEPT => {
            check(imm, frame, 8, USER_SPSR, false);
            frame.x[0] = RESULT_X0;
            frame.spsr_el1 |= SPSR_C;
        }
        SVC_CHECK_RESULT => check(imm, frame, 0x10, USER_SPSR | SPSR_C, true),
        SVC_FAIL => {
            out!("TRAPQ SVC 1f CARRY_LOST");
            return Outcome::Exit(99);
        }
        SVC_NO_FAULT => return Outcome::Exit(13),
        SVC_BSD if frame.x[16] == EXIT_SELECTOR => return Outcome::Exit(frame.x[0] as i32),
        other => {
            out!("TRAPQ SVC {other:02x} UNEXPECTED");
            return Outcome::Exit(98);
        }
    }
    Outcome::Resume
}

fn user_fault(_: &mut TrapFrame, _: &ExceptionInfo, fault: Fault) -> Outcome {
    Outcome::Fault(fault)
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "TRAPQ KPANIC vector={} ec={:02x} reason={:?}",
        ctx.info.vector,
        classify::esr_ec(ctx.info.esr_el1),
        reason
    );
}

static CALLBACKS: Callbacks = Callbacks {
    user_svc,
    user_fault,
    kernel_panic,
};

fn run(
    name: &str,
    entry: usize,
    regs: [u64; 31],
    sp: u64,
) -> (Result<Outcome, EnterError>, TrapFrame) {
    let base = probe_addr();
    let mut frame = TrapFrame::new_user(base + entry as u64, sp);
    frame.x = regs;
    // SAFETY: MMU off, single vCPU; the probe only executes its own words and
    // the LOAD case reads the address the kernel put in x0.
    let r = unsafe { run_user(&mut frame) };
    let _ = name;
    (r, frame)
}

#[unsafe(no_mangle)]
extern "C" fn probe_main() -> ! {
    out!("TRAPQ BEGIN");
    // SAFETY: QEMU's ELF boot enters at EL1 (virtualization=off, secure=off).
    unsafe { install_vectors() };
    set_supervisor(&CALLBACKS);
    let base = probe_addr();
    BASE.store(base, Ordering::Relaxed);

    // The assembled probe must equal the published encoding.
    // SAFETY: tirol_el0_probe is 64 bytes of text.
    let bytes = unsafe { core::slice::from_raw_parts(base as *const u32, PROBE_WORDS.len()) };
    out!(
        "TRAPQ PROBE_WORDS {}",
        if bytes == PROBE_WORDS {
            "MATCH"
        } else {
            "DIFFER"
        }
    );

    let (r, f) = run("round_trip", ENTRY_ROUND_TRIP, sentinels(), SENTINEL_SP);
    let regs = if first_bad(&f, true).is_none() && f.x[0] == RESULT_X0 {
        "KEPT"
    } else {
        "LOST"
    };
    out!(
        "TRAPQ CASE round_trip {:?} elr=+{:x} regs={}",
        r,
        f.elr_el1 - base,
        regs
    );

    let (r, f) = run("exit", ENTRY_EXIT, [0; 31], SENTINEL_SP);
    out!("TRAPQ CASE exit {:?} elr=+{:x}", r, f.elr_el1 - base);

    let (r, f) = run("brk", ENTRY_BRK, [0; 31], SENTINEL_SP);
    out!("TRAPQ CASE brk {:?} elr=+{:x}", r, f.elr_el1 - base);

    let mut regs = [0; 31];
    regs[0] = base + 1;
    let (r, f) = run("load", ENTRY_LOAD, regs, SENTINEL_SP);
    out!("TRAPQ CASE load_odd {:?} elr=+{:x}", r, f.elr_el1 - base);

    // Negative: the kernel refuses to enter anything but EL0t.
    let base_frame = TrapFrame::new_user(base, SENTINEL_SP);
    for spsr in [0x5u64, 0x10, 1 << 7] {
        let mut bad = base_frame;
        bad.spsr_el1 = spsr;
        // SAFETY: rejected before any eret.
        let r = unsafe { run_user(&mut bad) };
        out!("TRAPQ CASE spsr_{spsr:x} {:?}", r);
    }

    out!("TRAPQ KERNEL_EXCEPTION_NEXT");
    // SAFETY: deliberate EL1 exception; the trap layer must panic and halt.
    unsafe {
        if cfg!(feature = "el1-svc") {
            asm!("svc #0x80");
        } else {
            asm!("udf #0");
        }
    }
    out!("TRAPQ RETURNED_FROM_KERNEL_EXCEPTION");
    loop {
        // SAFETY: nothing else to do.
        unsafe { asm!("wfe") };
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    out!("TRAPQ RUST_PANIC");
    loop {}
}
