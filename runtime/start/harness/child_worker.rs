//! Per-exec K01 and F03 state. Child descriptors remain in F01, never K06.
use crate::pthread::{registration, Guest};
use crate::Files;
use tirol_pthread::process::Process;

#[path = "worker.rs"]
mod worker;

pub struct Local {
    pair: Option<worker::Pair>,
    pthread: Process,
    pub(super) recheck_peer: bool,
}

impl Local {
    pub const EMPTY: Self = Self {
        pair: None,
        recheck_peer: false,
        pthread: Process::new(1),
    };
}

fn ticks() -> u64 {
    let now;
    // SAFETY: read the virtual counter visible to the active EL0 thread.
    unsafe {
        core::arch::asm!("isb", "mrs {}, cntvct_el0", out(reg) now, options(nostack, nomem));
    }
    now
}

#[no_mangle]
pub extern "C" fn c05_child_registration(
    files: &mut Files,
    nr: u64,
    regs: &[u64; 8],
    out: &mut i64,
) -> u32 {
    if let Some(value) = registration(&mut files.workers.pthread, nr, regs) {
        *out = value;
        return 1;
    }
    0
}

#[no_mangle]
pub extern "C" fn c05_reset_workers(files: &mut Files) {
    files.workers = Local::EMPTY;
}
