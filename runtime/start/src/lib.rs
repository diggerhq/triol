//! C05: user-mode startup, host/kernel side.
//!
//! Builds everything the first EL0 instruction of a task needs: the program mapped and
//! fixed up (A12 plan, C03 load), the interpreter mapped separately, a bounded read-only
//! guest image store, the v0 loader handoff page, and the initial argument block on a
//! guarded stack. The guest half (`guest/`) runs initializers, `main` and exit at EL0.
//! See README.md for the formats.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod dyld;
pub mod handoff;
pub mod interp;
pub mod launch;
pub mod stack;
pub mod store;

use alloc::string::String;
pub use launch::{launch, Entry, LaunchRequest, Launched};
pub use store::{GuestStore, Kind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartError {
    EntropyUnavailable,
    /// The executable names no interpreter (static executables are outside v0).
    NoInterpreter,
    /// The interpreter path is not recognized, or the store has no interpreter there.
    UnknownInterpreter {
        path: String,
        why: &'static str,
    },
    InterpreterShape {
        path: String,
        why: &'static str,
    },
    Store {
        path: String,
        why: &'static str,
    },
    Args {
        why: &'static str,
        what: &'static str,
    },
    Layout {
        why: String,
    },
    Load(tirol_linker::LoadError),
    Memory {
        op: &'static str,
        err: tirol_memory::Error,
    },
}

impl StartError {
    pub fn status(&self) -> &'static str {
        match self {
            StartError::NoInterpreter | StartError::EntropyUnavailable => "unsupported",
            StartError::Load(l) => l.status(),
            _ => "fail",
        }
    }
    pub fn reason(&self) -> &'static str {
        match self {
            StartError::NoInterpreter => "no_interpreter",
            StartError::EntropyUnavailable => "entropy_source",
            StartError::UnknownInterpreter { .. } => "unknown_interpreter",
            StartError::InterpreterShape { .. } => "interpreter_shape",
            StartError::Store { .. } => "store",
            StartError::Args { .. } => "args",
            StartError::Layout { .. } => "layout",
            StartError::Load(l) => l.reason(),
            StartError::Memory { .. } => "memory",
        }
    }
}
mod tlv;
