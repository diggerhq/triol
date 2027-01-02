//! U09: NSPasteboard and drag and drop for the Tirol AppKit.
//!
//! `no_std` + `alloc`. Everything that crosses a process boundary goes through one
//! of two traits, so no pointer is ever shared between apps:
//!
//! * [`service::Pboard`], the client side of the pboard service (Y03
//!   `system/notify`, Tirol v0 protocol, msgh_id 7200..). Pasteboard data lives in
//!   the service, not in the writing process.
//! * [`drag::Endpoint`], which carries encoded [`drag::Msg`] bytes to the process
//!   that owns a window (the window server role, X02).
//!
//! Entry points that are not implemented report `T0 UNSUPPORTED <launch> <what>`
//! through [`Host::unsupported`] and fail; see `vectors/entry_points.tsv`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod drag;
pub mod pasteboard;
pub mod plist;
pub mod promise;
pub mod service;
pub mod uti;

pub use pasteboard::{Item, Pasteboard, Provider, ReadClass, ReadObject, ReadOptions, Request};

/// What a process needs from its host runtime.
pub trait Host {
    /// Emit `T0 UNSUPPORTED <launch> <what>` (contracts v0 addendum). `what`
    /// matches `[0-9a-z_]{1,32}`.
    fn unsupported(&mut self, what: &str);
}

/// Errors of the pasteboard API. Reads that find nothing return `None`, not an
/// error: this is for things the caller did wrong or the system cannot do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The pboard service failed at the transport level (kern_return / MIG code).
    Transport(i32),
    /// The service answered with a pboard status (Y03 `PB_*`).
    Status(u32),
    /// Another process changed the pasteboard since this one took ownership.
    Stale,
    /// The entry point is not implemented; a `T0 UNSUPPORTED` was emitted.
    Unsupported(&'static str),
    /// Malformed input (bad type name, bad URL, too large).
    Invalid(&'static str),
}

/// Checks a T0 `what` token: `[0-9a-z_]{1,32}`.
pub fn valid_what(what: &str) -> bool {
    !what.is_empty()
        && what.len() <= 32
        && what
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_')
}

pub(crate) fn unsupported<H: Host + ?Sized>(host: &mut H, what: &'static str) -> Error {
    debug_assert!(valid_what(what));
    host.unsupported(what);
    Error::Unsupported(what)
}
