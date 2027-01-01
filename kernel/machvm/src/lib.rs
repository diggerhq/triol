//! K02: the Mach VM interface for Tirol.
//!
//! `mach_vm_allocate`, `deallocate`, `protect`, `map`, `region`, `read`, `write`, `copy`,
//! `purgable_control` and `mach_make_memory_entry_64`, with memory shared between task maps
//! through memory entries and copy-on-write copies. Built on A06's frame ownership and B01's
//! real stage-1 tables; the kernelrpc traps use F04's task ports for the target check.
//!
//! `no_std`, no unsafe code, no allocation. Every answer is a value, the `kern_return_t` the
//! reference gives for that input, or an explicit `Fail::Unsupported` tag.
#![no_std]
#![forbid(unsafe_code)]

pub mod abi;
pub mod trap;
pub mod vm;

pub use vm::{Access, EntryId, Env, Fail, Fault, MapId, Region, Ret, Vm};

/// True when `what` is a valid `T0 UNSUPPORTED` tag (`[0-9a-z_]{1,32}`).
pub fn valid_tag(what: &str) -> bool {
    !what.is_empty()
        && what.len() <= 32
        && what
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_')
}
