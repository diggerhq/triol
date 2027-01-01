//! Target-independent trap handling: classify, consult the supervisor, check
//! what it asks for. Host tests drive this with a supervisor double.

use crate::classify::{classify, Class, Fault, Outcome, PanicReason, Unsupported};
use crate::frame::{ExceptionInfo, TrapContext, TrapFrame, SPSR_NZCV_MASK};

/// The kernel policy above the trap layer (B02 Darwin adapter, B05 tasks).
pub trait Supervisor {
    /// `svc #imm` from EL0. The frame may be edited (results, NZCV); ELR_EL1
    /// already points to the next instruction.
    fn user_svc(&mut self, frame: &mut TrapFrame, imm: u16) -> Outcome;

    /// A classified EL0 fault. The default ends the user run with the fault.
    fn user_fault(
        &mut self,
        _frame: &mut TrapFrame,
        _info: &ExceptionInfo,
        fault: Fault,
    ) -> Outcome {
        Outcome::Fault(fault)
    }

    /// Last words before the trap layer halts the CPU. Must not rely on a heap.
    fn kernel_panic(&mut self, ctx: &TrapContext, reason: PanicReason);
}

/// Handle one exception. Never returns `Resume` for a frame that would eret
/// anywhere but EL0t, and never returns `Resume` for a kernel exception.
pub fn handle<S: Supervisor + ?Sized>(ctx: &mut TrapContext, sup: &mut S) -> Outcome {
    let aligned = (ctx as *const TrapContext as usize) % 16 == 0;
    let class = if aligned {
        classify(ctx.info.vector, ctx.info.esr_el1)
    } else {
        Class::KernelPanic(PanicReason::Misaligned)
    };
    let before = ctx.frame;
    let outcome = match class {
        Class::UserSvc(imm) => sup.user_svc(&mut ctx.frame, imm),
        Class::UserFault(fault) => {
            let info = ctx.info;
            sup.user_fault(&mut ctx.frame, &info, fault)
        }
        Class::Unsupported(reason) => Outcome::Unsupported(reason),
        Class::KernelPanic(reason) => return panic(ctx, sup, reason),
    };
    match outcome {
        Outcome::Resume if !resume_allowed(&before, &ctx.frame) => {
            panic(ctx, sup, PanicReason::BadResume)
        }
        Outcome::KernelPanic => panic(
            ctx,
            sup,
            PanicReason::KernelSync(crate::classify::esr_ec(ctx.info.esr_el1)),
        ),
        other => other,
    }
}

fn panic<S: Supervisor + ?Sized>(ctx: &TrapContext, sup: &mut S, reason: PanicReason) -> Outcome {
    sup.kernel_panic(ctx, reason);
    Outcome::KernelPanic
}

/// The supervisor may change general registers, SP_EL0, ELR_EL1 and NZCV.
/// Any other SPSR change (mode, DAIF, IL, SS, ...) is refused.
pub fn resume_allowed(before: &TrapFrame, after: &TrapFrame) -> bool {
    after.targets_el0_a64() && (before.spsr_el1 ^ after.spsr_el1) & !SPSR_NZCV_MASK == 0
}

/// Supervisor built from plain function pointers, for the bare-metal dispatcher.
pub struct Callbacks {
    pub user_svc: fn(&mut TrapFrame, u16) -> Outcome,
    pub user_fault: fn(&mut TrapFrame, &ExceptionInfo, Fault) -> Outcome,
    pub kernel_panic: fn(&TrapContext, PanicReason),
}

impl Supervisor for &'static Callbacks {
    fn user_svc(&mut self, frame: &mut TrapFrame, imm: u16) -> Outcome {
        (self.user_svc)(frame, imm)
    }
    fn user_fault(&mut self, frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
        (self.user_fault)(frame, info, fault)
    }
    fn kernel_panic(&mut self, ctx: &TrapContext, reason: PanicReason) {
        (self.kernel_panic)(ctx, reason)
    }
}

/// Used before a supervisor is installed: nothing is resumed.
pub struct NoSupervisor;

impl Supervisor for NoSupervisor {
    fn user_svc(&mut self, _: &mut TrapFrame, _: u16) -> Outcome {
        Outcome::Unsupported(Unsupported::Ec(crate::classify::ec::SVC64))
    }
    fn kernel_panic(&mut self, _: &TrapContext, _: PanicReason) {}
}
