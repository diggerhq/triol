//! Bare-metal glue: vector table, dispatcher symbol and EL0 entry.
//!
//! Unsafe rationale, kept in one place:
//! - Ownership: the trap context lives on the kernel stack between the vector
//!   slot and `eret`; only the dispatcher borrows it, exclusively, for the
//!   duration of one call. `run_user` borrows the caller's frame for the whole
//!   user run and writes the final registers back before returning.
//! - Exceptions: the kernel runs on SP_EL1 with exceptions at EL1 fatal. A
//!   kernel exception halts after the supervisor's panic hook; a second one
//!   inside that hook halts without calling it again.
//! - Concurrency: single vCPU (contract v0). The kernel runs with IRQs
//!   masked (PSTATE.I is set on every exception entry and only an eret to
//!   EL0 clears it), so an IRQ is only ever taken from EL0 and never nests.
//!   Shared state is the installed supervisor and IRQ hook pointers (atomic).

use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

use crate::classify::{Origin, Outcome, Vector};
use crate::dispatch::{handle_with, Callbacks, IrqController, IrqHook, NoSupervisor, WithIrq};
use crate::frame::*;

global_asm!(
    include_str!("entry.S"),
    ctx_size = const CTX_SIZE,
    frame_size = const FRAME_SIZE,
    off_x30 = const OFF_X30,
    off_sp_el0 = const OFF_SP_EL0,
    off_elr = const OFF_ELR_EL1,
    off_spsr = const OFF_SPSR_EL1,
    ctx_info = const CTX_OFF_INFO,
    info_esr = const INFO_OFF_ESR,
    info_far = const INFO_OFF_FAR,
    info_vector = const INFO_OFF_VECTOR,
    info_sp_el1 = const INFO_OFF_SP_EL1,
    tag_panic = const 4,
    break_restore = const cfg!(feature = "break-restore") as u32,
);

unsafe extern "C" {
    static tirol_trap_vectors: u8;
    static tirol_el0_probe: u8;
    fn tirol_enter_user(frame: *mut TrapFrame) -> u64;
    fn tirol_trap_halt() -> !;
}

static SUPERVISOR: AtomicPtr<Callbacks> = AtomicPtr::new(core::ptr::null_mut());
static PANICKING: AtomicBool = AtomicBool::new(false);
/// `IrqHook` as usize; 0 = none.
static IRQ_HOOK: AtomicUsize = AtomicUsize::new(0);

/// Register the hook every later EL0 IRQ is routed to (F03's scheduler tick).
/// The trap layer acknowledges the interrupt (ICC_IAR1_EL1) before calling it
/// and ends it (ICC_EOIR1_EL1) after it returns; the hook re-arms its own
/// source. It may replace the whole frame; see `Supervisor::user_irq`.
pub fn set_irq_hook(hook: IrqHook) {
    IRQ_HOOK.store(hook as usize, Ordering::Release);
}

fn irq_hook() -> Option<IrqHook> {
    match IRQ_HOOK.load(Ordering::Acquire) {
        0 => None,
        // SAFETY: only set_irq_hook stores a non-zero value, and it stores a
        // valid `IrqHook`; fn pointers and usize have the same size here.
        raw => Some(unsafe { core::mem::transmute::<usize, IrqHook>(raw) }),
    }
}

/// GICv3 CPU interface, group 1, through the system registers (ICC_SRE_EL1.SRE
/// must be set by whoever configures the GIC).
pub struct Gicv3;

impl IrqController for Gicv3 {
    fn ack(&mut self) -> u32 {
        let intid: u64;
        // SAFETY: ICC_IAR1_EL1 read at EL1; acknowledges one interrupt.
        unsafe { asm!("mrs {}, S3_0_C12_C12_0", out(reg) intid, options(nomem, nostack)) };
        intid as u32 & 0x00ff_ffff
    }
    fn eoi(&mut self, intid: u32) {
        // SAFETY: ICC_EOIR1_EL1 write of an INTID returned by `ack`.
        unsafe {
            asm!("msr S3_0_C12_C12_1, {}", "isb", in(reg) u64::from(intid), options(nomem, nostack))
        };
    }
}

/// Install the supervisor used by every later trap.
pub fn set_supervisor(callbacks: &'static Callbacks) {
    SUPERVISOR.store(
        callbacks as *const Callbacks as *mut Callbacks,
        Ordering::Release,
    );
}

pub fn vectors_addr() -> u64 {
    core::ptr::addr_of!(tirol_trap_vectors) as u64
}

/// Address of the assembled EL0 probe (64 bytes, see `probe::PROBE_WORDS`).
pub fn probe_addr() -> u64 {
    core::ptr::addr_of!(tirol_el0_probe) as u64
}

/// Point VBAR_EL1 at this crate's vectors.
///
/// # Safety
/// Must run at EL1. Replaces whatever vectors were installed before.
pub unsafe fn install_vectors() {
    // SAFETY: caller guarantees EL1; the table is 2 KiB aligned by entry.S.
    unsafe { asm!("msr vbar_el1, {}", "isb", in(reg) vectors_addr(), options(nostack)) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterError {
    NotEl1,
    NotSpx,
    VectorsNotInstalled,
    /// SPSR would not eret to EL0t AArch64 or sets bits other than NZCV.
    BadSpsr,
}

/// Run `frame` at EL0 until a trap ends the run. On return `frame` holds the
/// final user registers (ELR_EL1 at the faulting or post-SVC instruction).
///
/// # Safety
/// The caller must ensure the user PC and any memory the user code touches are
/// safe to expose to EL0 (with the MMU on: mapped user-accessible, and kernel
/// memory not). No other code may use SP_EL0 meanwhile.
pub unsafe fn run_user(frame: &mut TrapFrame) -> Result<Outcome, EnterError> {
    let (el, spsel, vbar): (u64, u64, u64);
    // SAFETY: reads of EL1-accessible registers, no side effects.
    unsafe {
        asm!("mrs {}, CurrentEL", out(reg) el, options(nomem, nostack));
        if el != 4 {
            return Err(EnterError::NotEl1);
        }
        asm!("mrs {}, SPSel", out(reg) spsel, options(nomem, nostack));
        asm!("mrs {}, vbar_el1", out(reg) vbar, options(nomem, nostack));
    }
    if spsel & 1 != 1 {
        return Err(EnterError::NotSpx);
    }
    if vbar != vectors_addr() {
        return Err(EnterError::VectorsNotInstalled);
    }
    if !frame.targets_el0_a64() || frame.spsr_el1 & !SPSR_NZCV_MASK != USER_SPSR {
        return Err(EnterError::BadSpsr);
    }
    // SAFETY: checks above; the frame is exclusively borrowed and 16-aligned by
    // its type. The assembly returns only with a terminal, non-panic outcome.
    let raw = unsafe { tirol_enter_user(frame) };
    match Outcome::decode(raw) {
        Some(out) if out != Outcome::Resume && out != Outcome::KernelPanic => Ok(out),
        // SAFETY: an impossible encoding means the trap path is broken.
        _ => unsafe { tirol_trap_halt() },
    }
}

/// Called by `entry.S` with the context it built on the kernel stack.
#[unsafe(no_mangle)]
extern "C" fn tirol_trap_dispatch(ctx: *mut TrapContext) -> u64 {
    let kernel_origin = !matches!(
        Vector::from_index(
            // SAFETY: entry.S passes the context it just filled; reading one field.
            unsafe { (*ctx).info.vector }
        ),
        Some(Vector {
            origin: Origin::LowerA64,
            ..
        })
    );
    if kernel_origin && PANICKING.swap(true, Ordering::AcqRel) {
        return Outcome::KernelPanic.encode();
    }
    // SAFETY: the context is exclusively ours until this function returns.
    let ctx = unsafe { &mut *ctx };
    let installed = SUPERVISOR.load(Ordering::Acquire);
    let hook = irq_hook();
    let out = if installed.is_null() {
        handle_with(
            ctx,
            &mut WithIrq {
                sup: &mut NoSupervisor,
                hook,
            },
            &mut Gicv3,
        )
    } else {
        // SAFETY: set_supervisor only stores &'static references.
        let mut sup: &'static Callbacks = unsafe { &*installed };
        handle_with(
            ctx,
            &mut WithIrq {
                sup: &mut sup,
                hook,
            },
            &mut Gicv3,
        )
    };
    if kernel_origin && out != Outcome::KernelPanic {
        // handle() never resumes a kernel exception; fail closed if it did.
        return Outcome::KernelPanic.encode();
    }
    out.encode()
}
