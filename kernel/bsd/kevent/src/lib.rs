//! B02 with K04-1 installed. Link here because K04-1 itself imports B02.
#![no_std]
#![forbid(unsafe_code)]

pub use router::{Ctx, Parked};
use tirol_bsd::{calls, decode, Panic, RunState, Task, Trap, TrapFrame};
use tirol_kevent_syscalls as router;

pub type Outcome = tirol_bsd::Outcome<Parked>;

fn outcome(result: router::Outcome) -> Outcome {
    match result {
        router::Outcome::Resume => Outcome::Resume,
        router::Outcome::Block(p) => Outcome::Block(p),
    }
}

/// Decode and dispatch one EL0 trap. Supply B02's checked [calls::write]
/// bound to the task's memory and output, or the kernel's descriptor layer.
pub fn handle_svc<const Q: usize, const K: usize, const W: usize>(
    task: &mut Task,
    esr: u64,
    f: &mut TrapFrame,
    cx: Ctx<'_, Q, K, W>,
    write: impl FnOnce(&Task, &mut TrapFrame, i32, u64, u64) -> Outcome,
) -> Outcome {
    match decode(esr, f) {
        Trap::Svc(req) => calls::dispatch_with(task, f, req, write, |f| {
            router::route(esr, f, cx).map(outcome)
        }),
        Trap::Other { ec } => Outcome::KernelPanic(Panic::NotSvc { ec }),
    }
}

/// On Wake::Wait(p.id()), use the same task, frame and engine with current
/// time and memory. Re-collect and copy out the eventlist without replaying
/// the changelist. A spurious wake may yield another Block.
pub fn resume<const Q: usize, const K: usize, const W: usize>(
    task: &Task,
    f: &mut TrapFrame,
    p: Parked,
    cx: Ctx<'_, Q, K, W>,
) -> Outcome {
    if task.state() != RunState::Running {
        return Outcome::KernelPanic(Panic::TaskNotRunning);
    }
    outcome(router::resume(f, p, cx))
}
