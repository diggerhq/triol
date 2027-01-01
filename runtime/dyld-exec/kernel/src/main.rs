//! L02-3 dyld-exec kernel (QEMU virt, EL1). Host builds get an empty main.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
mod guest;

#[cfg(not(target_os = "none"))]
fn main() {}
