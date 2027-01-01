//! F03-2 second-stack guest (QEMU virt, EL1). Host builds get an empty main.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
mod guest;

#[cfg(not(target_os = "none"))]
fn main() {}
