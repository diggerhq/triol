//! Link L03-1 above B02, since L03-1 uses B02 to decode its own calls.
#![no_std]
#![forbid(unsafe_code)]

use core::{convert::Infallible, fmt::Write};
use tirol_abort_payload as payload;
use tirol_bsd::{calls, decode, Panic, Pid, Task, Trap, TrapFrame};
use tirol_memory::{AddressSpace, PhysMem};

/// Metadata for the REASON record. L03-1 writes the checked, escaped
/// description to the sink and discards the opaque payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reason {
    pub namespace: u32,
    pub code: u64,
    pub flags: u64,
}

pub type Outcome = tirol_bsd::Outcome<Infallible, Option<Reason>>;

pub struct Context<'a, const P: usize, M> {
    pub launch: u32,
    pub space: &'a AddressSpace<P>,
    pub mem: &'a M,
}

/// Supply an infallible diagnostic sink. On Terminate the end record
/// has already been written. Reap without emitting EXIT or resuming.
pub fn handle_svc<const P: usize>(
    task: &mut Task,
    esr: u64,
    f: &mut TrapFrame,
    cx: Context<'_, P, impl PhysMem>,
    live: impl FnOnce(Pid) -> bool,
    log: &mut impl Write,
    out: &mut impl calls::Output,
) -> Outcome {
    let req = match decode(esr, f) {
        Trap::Svc(req) => req,
        Trap::Other { ec } => return Outcome::KernelPanic(Panic::NotSvc { ec }),
    };
    let context = payload::Context {
        caller: task.pid(),
        launch: cx.launch,
        space: cx.space,
        mem: cx.mem,
    };
    calls::dispatch_extended(
        task,
        f,
        req,
        |t, f, fd, buf, len| calls::write(t, cx.space, cx.mem, out, f, fd, buf, len),
        |_| None,
        |f| {
            // 520 has a leading pid. Only read metadata on signal death,
            // when the handler has preserved the original registers.
            match payload::route(esr, f, context, live, log)? {
                payload::Outcome::Resume => Some(Outcome::Resume),
                payload::Outcome::Terminate { signal } => {
                    let i = usize::from(f.x(16) == 520);
                    Some(Outcome::Terminate {
                        signal,
                        diagnostic: Some(Reason {
                            namespace: f.x(i) as u32,
                            code: f.x(i + 1),
                            flags: f.x(i + 5),
                        }),
                    })
                }
            }
        },
    )
}
