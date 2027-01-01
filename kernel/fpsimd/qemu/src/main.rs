//! Standalone QEMU harness for kernel/fpsimd (B08). MMU off, one vCPU, EL1.
//!
//! Uses the A07 trap layer unchanged (vectors, `run_user`, callbacks) and wraps
//! every supervisor callback in `tirol_fpsimd::arch::preserve`. Inside the
//! wrapper the trap path deliberately overwrites the whole FP/SIMD file
//! (`fpq_scribble`), standing in for kernel code or another task that uses it,
//! so EL0 state survives only through a correct save and restore.
//!
//! Cases (transcript `FPQ ...`, exact match with expect/pass.txt):
//! - `regs_p0`, `regs_p1`: EL0 probe loads V0..V31, FPCR, FPSR from a pattern,
//!   traps (svc 0x20: kernel checks what `save` captured, then scribbles), stores
//!   everything back and traps again (svc 0x21: kernel compares all 34 values).
//! - `c_main`: a clang -O2 C program (user/main.c) with scalar FP, SIMD vectors,
//!   FPCR rounding and FPSR flags across traps; prints its own `FPQ U` lines.
//! - `fpen_el1_only`: the same probe with CPACR_EL1.FPEN = 0b01 must end with
//!   `Unsupported(FpSimd)` (EC 0x07) at its first FP instruction.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::ptr::{read_volatile, write_volatile};

use tirol_fpsimd::arch::{fpen, preserve, set_fpen, start_task};
use tirol_fpsimd::{pattern, FpState, Fpen};
use tirol_traps::arch::{install_vectors, run_user, set_supervisor, EnterError};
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
    "2:  b harness_main",
    ".ltorg",
);

// EL0 register probe. x0 = want (FpState), x1 = got (FpState).
// Trap-path scribble: every V register 0xa5.., FPCR = FPSR = 0.
global_asm!(
    ".arch_extension fp",
    ".arch_extension simd",
    ".section .text.fpq, \"ax\"",
    ".balign 16",
    ".globl fpq_probe",
    "fpq_probe:",
    "    ldp q0, q1, [x0, #0]",
    "    ldp q2, q3, [x0, #32]",
    "    ldp q4, q5, [x0, #64]",
    "    ldp q6, q7, [x0, #96]",
    "    ldp q8, q9, [x0, #128]",
    "    ldp q10, q11, [x0, #160]",
    "    ldp q12, q13, [x0, #192]",
    "    ldp q14, q15, [x0, #224]",
    "    ldp q16, q17, [x0, #256]",
    "    ldp q18, q19, [x0, #288]",
    "    ldp q20, q21, [x0, #320]",
    "    ldp q22, q23, [x0, #352]",
    "    ldp q24, q25, [x0, #384]",
    "    ldp q26, q27, [x0, #416]",
    "    ldp q28, q29, [x0, #448]",
    "    ldp q30, q31, [x0, #480]",
    "    ldr x2, [x0, #512]",
    "    msr fpcr, x2",
    "    ldr x2, [x0, #520]",
    "    msr fpsr, x2",
    "    svc #0x20",
    "    stp q0, q1, [x1, #0]",
    "    stp q2, q3, [x1, #32]",
    "    stp q4, q5, [x1, #64]",
    "    stp q6, q7, [x1, #96]",
    "    stp q8, q9, [x1, #128]",
    "    stp q10, q11, [x1, #160]",
    "    stp q12, q13, [x1, #192]",
    "    stp q14, q15, [x1, #224]",
    "    stp q16, q17, [x1, #256]",
    "    stp q18, q19, [x1, #288]",
    "    stp q20, q21, [x1, #320]",
    "    stp q22, q23, [x1, #352]",
    "    stp q24, q25, [x1, #384]",
    "    stp q26, q27, [x1, #416]",
    "    stp q28, q29, [x1, #448]",
    "    stp q30, q31, [x1, #480]",
    "    mrs x2, fpcr",
    "    str x2, [x1, #512]",
    "    mrs x2, fpsr",
    "    str x2, [x1, #520]",
    "    svc #0x21",
    "    mov x0, #0",
    "    mov x16, #1",
    "    svc #0x80",
    "    udf #2",
    ".globl fpq_scribble",
    "fpq_scribble:",
    "    .irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
    "    movi v\\n\\().16b, #0xa5",
    "    .endr",
    "    msr fpcr, xzr",
    "    msr fpsr, xzr",
    "    ret",
    ".text",
);

unsafe extern "C" {
    static fpq_probe: u8;
    fn fpq_scribble();
}

static USER_IMAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/user.bin"));
const USER_BASE: usize = 0x4100_0000;
const USER_SIZE: usize = 0x10_0000;
const UART: usize = 0x0900_0000;
const SVC_SAVED: u16 = 0x20;
const SVC_STORED: u16 = 0x21;
const SVC_BSD: u16 = 0x80;

struct Console;

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        s.bytes().for_each(putb);
        Ok(())
    }
}

fn putb(b: u8) {
    // SAFETY: QEMU virt PL011 at 0x09000000; MMU off, so device memory.
    unsafe {
        while read_volatile((UART + 0x18) as *const u32) & (1 << 5) != 0 {}
        write_volatile(UART as *mut u32, u32::from(b));
    }
}

macro_rules! out {
    ($($t:tt)*) => {{ let _ = writeln!(Console, $($t)*); }};
}

/// Single-vCPU global: touched only by harness_main and the trap callbacks it
/// causes, never concurrently.
struct Global<T>(UnsafeCell<T>);
// SAFETY: one vCPU, no interrupts; see above.
unsafe impl<T> Sync for Global<T> {}
impl<T> Global<T> {
    #[allow(clippy::mut_from_ref)]
    fn get(&self) -> &mut T {
        // SAFETY: callers never hold two references at once (sequential code).
        unsafe { &mut *self.0.get() }
    }
}

static TASK: Global<FpState> = Global(UnsafeCell::new(FpState::INITIAL));
static WANT: Global<FpState> = Global(UnsafeCell::new(FpState::INITIAL));
static GOT: Global<FpState> = Global(UnsafeCell::new(FpState::INITIAL));

/// Save, run `f` with the FP/SIMD file scribbled, restore. The `no-preserve`
/// negative control scribbles without the save/restore around it.
fn trap_path<R>(f: impl FnOnce(&FpState) -> R) -> R {
    if cfg!(feature = "no-preserve") {
        // SAFETY: EL1, FPEN = 0b11 (set by start_task).
        unsafe { fpq_scribble() };
        return f(&FpState::INITIAL);
    }
    // SAFETY: EL1 trap path with FPEN = 0b11, before this task's eret.
    unsafe {
        preserve(TASK.get(), |saved| {
            fpq_scribble();
            f(saved)
        })
    }
}

fn user_svc(frame: &mut TrapFrame, imm: u16) -> Outcome {
    trap_path(|saved| match imm {
        SVC_SAVED => {
            match saved.first_diff(WANT.get()) {
                None => out!("FPQ SAVE OK"),
                Some(r) => out!("FPQ SAVE BAD {r}"),
            }
            Outcome::Resume
        }
        SVC_STORED => {
            match GOT.get().first_diff(WANT.get()) {
                None => out!("FPQ KEPT all 34"),
                Some(r) => out!("FPQ LOST {r}"),
            }
            Outcome::Resume
        }
        SVC_BSD => bsd(frame),
        other => {
            out!("FPQ SVC {other:02x} UNEXPECTED");
            Outcome::Exit(98)
        }
    })
}

/// The three Darwin BSD calls the C program uses: exit(1), write(4), getpid(20).
fn bsd(frame: &mut TrapFrame) -> Outcome {
    let ret = match frame.x[16] {
        1 => return Outcome::Exit(frame.x[0] as i32),
        4 => {
            let (buf, len) = (frame.x[1] as usize, frame.x[2] as usize);
            if buf < USER_BASE || len > USER_SIZE || buf + len > USER_BASE + USER_SIZE {
                return Outcome::Exit(97);
            }
            for i in 0..len {
                // SAFETY: inside the user window checked above; MMU off.
                putb(unsafe { read_volatile((buf + i) as *const u8) });
            }
            len as u64
        }
        20 => 1,
        n => {
            out!("FPQ BSD {n} UNEXPECTED");
            return Outcome::Exit(96);
        }
    };
    frame.x[0] = ret;
    frame.spsr_el1 &= !SPSR_C;
    Outcome::Resume
}

fn user_fault(_: &mut TrapFrame, _: &ExceptionInfo, fault: Fault) -> Outcome {
    trap_path(|_| Outcome::Fault(fault))
}

fn kernel_panic(ctx: &TrapContext, reason: PanicReason) {
    out!(
        "FPQ KPANIC vector={} ec={:02x} reason={:?}",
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

fn enter(pc: u64, sp: u64, x0: u64, x1: u64) -> Result<Outcome, EnterError> {
    let mut frame = TrapFrame::new_user(pc, sp);
    frame.x[0] = x0;
    frame.x[1] = x1;
    // SAFETY: MMU off, single vCPU; the user code touches only its own image,
    // its stack and the WANT/GOT buffers it is given.
    unsafe { run_user(&mut frame) }
}

fn probe(name: &str, seed: u8, fpen_override: Option<Fpen>) {
    *WANT.get() = pattern(seed);
    *GOT.get() = FpState::INITIAL;
    // SAFETY: EL1, before entering the task.
    unsafe {
        start_task(TASK.get());
        if let Some(f) = fpen_override {
            set_fpen(f);
        }
    }
    let pc = core::ptr::addr_of!(fpq_probe) as u64;
    let r = enter(
        pc,
        (USER_BASE + USER_SIZE) as u64,
        WANT.get() as *const _ as u64,
        GOT.get() as *const _ as u64,
    );
    out!("FPQ CASE {name} {r:?}");
}

#[unsafe(no_mangle)]
extern "C" fn harness_main() -> ! {
    out!("FPQ BEGIN");
    // SAFETY: QEMU's ELF boot enters at EL1 (virtualization=off, secure=off).
    unsafe { install_vectors() };
    set_supervisor(&CALLBACKS);
    // SAFETY: EL1 reads.
    out!("FPQ FPEN at boot {:?}", unsafe { fpen() });

    probe("regs_p0", 0, None);
    probe("regs_p1", 1, None);

    // Load the C program into its window (the tail stays zero: BSS and stack).
    // SAFETY: the window is RAM the harness image does not use (see link.ld).
    unsafe {
        core::ptr::write_bytes(USER_BASE as *mut u8, 0, USER_SIZE);
        core::ptr::copy_nonoverlapping(USER_IMAGE.as_ptr(), USER_BASE as *mut u8, USER_IMAGE.len());
        asm!("dsb sy", "ic iallu", "dsb sy", "isb", options(nostack));
        start_task(TASK.get());
        out!("FPQ FPEN for task {:?}", fpen());
    }
    let r = enter(USER_BASE as u64, (USER_BASE + USER_SIZE) as u64, 0, 0);
    out!("FPQ CASE c_main {r:?}");

    probe("fpen_el1_only", 0, Some(Fpen::El1Only));

    out!("FPQ END");
    loop {
        // SAFETY: nothing else to do.
        unsafe { asm!("wfe") };
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    out!("FPQ RUST_PANIC");
    loop {}
}
