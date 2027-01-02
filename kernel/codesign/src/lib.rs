//! Tirol code signing (K08): parse `LC_CODE_SIGNATURE` superblobs, verify code-page hashes
//! on map, keep per-process `csflags`, implement `csops` / `csops_audittoken`. Policy modes
//! record, warn and enforce; ad-hoc signatures allowed; no trust chain, no notarization.
//!
//! `no_std`, no unsafe code, no allocation, no external crates.

#![no_std]
#![forbid(unsafe_code)]

pub mod blob;
pub mod csops;
pub mod entitlements;
pub mod flags;
pub mod privacy;
pub mod process;
pub mod sha;

pub use blob::{find_signature, CodeDirectory, Error, Signature, SignatureRange};
pub use csops::{csops, csops_audittoken, AuditToken, CsopsError, CsopsOk};
pub use process::{CsProcess, Event, ExecDenied, KillReason, Mode, PageVerdict, KILL_INVALID_PAGE};
