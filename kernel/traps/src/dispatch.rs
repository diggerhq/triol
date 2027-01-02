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

    /// An IRQ taken from EL0, already acknowledged (`intid`); the trap layer
    /// ends it after this returns. The frame may be replaced wholesale (a
    /// context switch): `Resume` erets to whatever the frame then holds, with
    /// the same check as any resume. The default reports it unsupported.
    fn user_irq(&mut self, _frame: &mut TrapFrame, intid: u32) -> Outcome {
        Outcome::Unsupported(Unsupported::Irq(intid as u16))
    }

    /// Last words before the trap layer halts the CPU. Must not rely on a heap.
    fn kernel_panic(&mut self, ctx: &TrapContext, reason: PanicReason);
}

/// The interrupt controller's CPU interface, as the trap layer uses it.
pub trait IrqController {
    /// Acknowledge the highest priority pending interrupt; returns its INTID.
    fn ack(&mut self) -> u32;
    /// End the interrupt `intid` returned by `ack`.
    fn eoi(&mut self, intid: u32);
    /// False only for [`NoIrqController`].
    fn present(&self) -> bool {
        true
    }
}

/// INTIDs 1020..=1023 are special (GICv3): 1023 = nothing pending. They are
/// never ended and never reach the hook.
pub const fn is_special_intid(intid: u32) -> bool {
    intid >= 1020 && intid <= 1023
}

/// No interrupt controller: an EL0 IRQ cannot be acknowledged, so it is
/// reported unsupported (INTID 1023) without consulting the supervisor.
pub struct NoIrqController;

impl IrqController for NoIrqController {
    fn ack(&mut self) -> u32 {
        1023
    }
    fn eoi(&mut self, _: u32) {}
    fn present(&self) -> bool {
        false
    }
}

/// [`handle_with`] without an interrupt controller (synchronous traps only;
/// an EL0 IRQ ends the run as `Unsupported(Irq(1023))`).
pub fn handle<S: Supervisor + ?Sized>(ctx: &mut TrapContext, sup: &mut S) -> Outcome {
    handle_with(ctx, sup, &mut NoIrqController)
}

/// Handle one exception. Never returns `Resume` for a frame that would eret
/// anywhere but EL0t, and never returns `Resume` for a kernel exception.
/// EL0 IRQs: ack, `sup.user_irq`, eoi; a special INTID resumes unchanged
/// (with a controller) without calling the supervisor.
pub fn handle_with<S: Supervisor + ?Sized, G: IrqController + ?Sized>(
    ctx: &mut TrapContext,
    sup: &mut S,
    gic: &mut G,
) -> Outcome {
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
        Class::UserIrq => irq(&mut ctx.frame, sup, gic),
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

fn irq<S: Supervisor + ?Sized, G: IrqController + ?Sized>(
    frame: &mut TrapFrame,
    sup: &mut S,
    gic: &mut G,
) -> Outcome {
    let intid = gic.ack();
    if is_special_intid(intid) {
        // Spurious: nothing to end, resume the interrupted code. Without a
        // controller nothing can be acknowledged: end the run rather than
        // spin on a level-triggered line.
        return if gic.present() {
            Outcome::Resume
        } else {
            Outcome::Unsupported(Unsupported::Irq(intid as u16))
        };
    }
    let out = if cfg!(feature = "break-irq-hook") {
        // Negative control build only: the hook is never called.
        Outcome::Resume
    } else if cfg!(feature = "break-irq-frame") {
        // Negative control build only: the hook's frame replacement is
        // dropped before eret.
        let before = *frame;
        let out = sup.user_irq(frame, intid);
        *frame = before;
        out
    } else {
        sup.user_irq(frame, intid)
    };
    gic.eoi(intid);
    out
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

/// EL0 IRQ hook (bare metal: `arch::set_irq_hook`). Called with the
/// acknowledged INTID; may replace the frame; ended by the trap layer after
/// it returns.
pub type IrqHook = fn(&mut TrapFrame, u32) -> Outcome;

/// [`Callbacks`] plus an optional IRQ hook, as the bare-metal dispatcher uses.
pub struct WithIrq<'a, S: ?Sized> {
    pub sup: &'a mut S,
    pub hook: Option<IrqHook>,
}

impl<S: Supervisor + ?Sized> Supervisor for WithIrq<'_, S> {
    fn user_svc(&mut self, frame: &mut TrapFrame, imm: u16) -> Outcome {
        self.sup.user_svc(frame, imm)
    }
    fn user_fault(&mut self, frame: &mut TrapFrame, info: &ExceptionInfo, fault: Fault) -> Outcome {
        self.sup.user_fault(frame, info, fault)
    }
    fn user_irq(&mut self, frame: &mut TrapFrame, intid: u32) -> Outcome {
        match self.hook {
            Some(hook) => hook(frame, intid),
            None => self.sup.user_irq(frame, intid),
        }
    }
    fn kernel_panic(&mut self, ctx: &TrapContext, reason: PanicReason) {
        self.sup.kernel_panic(ctx, reason)
    }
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
