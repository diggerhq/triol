//! X01-1 guest: draws known rectangles through M01's virtio-gpu driver and stops at named
//! checkpoints so the host grader can read the scanout back. Host builds get an empty main.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
mod guest;
mod scene;

#[cfg(not(target_os = "none"))]
fn main() {}
