//! Tirol K14: a Darwin-compatible console TTY and line discipline.
//!
//! - [`termios`]: `struct termios` / `struct winsize` with explicit arm64 layouts.
//! - [`ldisc`]: input processing, canonical editing, echo, signal characters, flow
//!   control, output processing, `VMIN`/`VTIME`.
//! - [`jobs`]: sessions, process groups, controlling terminals, orphaned groups.
//! - [`dev`]: `/dev/console`, `/dev/tty`, `/dev/ptmx`, `/dev/ttysNNN` and their ioctls,
//!   with the job-control rules (SIGTTIN, SIGTTOU, EIO) on read, write and ioctl.
//!
//! `no_std`, no allocation, no unsafe code.
#![no_std]
#![forbid(unsafe_code)]

pub mod consts;
pub mod dev;
pub mod errno;
pub mod jobs;
pub mod ldisc;
pub mod queue;
pub mod termios;

pub use dev::{Dev, Handle, OpenFlags, Side, Ttys};
pub use errno::{Error, Result, Unsupported};
pub use jobs::{Jobs, Pid, Signals, TtyId};
pub use termios::{Termios, Winsize};
