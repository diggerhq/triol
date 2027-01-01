//! Tirol A07: AArch64 trap frame, exception entry/return and syndrome classifier.
//!
//! Host builds contain the portable parts (layout, classifier, dispatcher,
//! probe encodings) and their tests. The bare-metal target adds the vector
//! table and EL0 entry in [`arch`].
#![cfg_attr(not(test), no_std)]

pub mod classify;
pub mod dispatch;
pub mod frame;
pub mod probe;

#[cfg(all(target_arch = "aarch64", target_os = "none"))]
pub mod arch;

pub use classify::{
    classify, AbortKind, Class, Fault, Kind, Origin, Outcome, PanicReason, Unsupported, Vector,
};
pub use dispatch::{handle, resume_allowed, Callbacks, NoSupervisor, Supervisor};
pub use frame::{ExceptionInfo, TrapContext, TrapFrame};

#[cfg(test)]
mod tests;
