//! Client side of the pboard service.
//!
//! The trait mirrors the Y03 `tirol_notify::client::pb` functions one for one
//! (PR #245, `system/notify/src/client.rs`), minus the Mach plumbing, so a later
//! binding (proposed child U09-1) is a thin adapter. Status codes are Y03's
//! `PB_*` values.
//!
//! Two calls are **not** in Y03 v0: [`Pboard::set_paste_location`] and
//! [`Pboard::paste_location`], which file promises need (the receiver tells the
//! source where to write). Their default bodies answer [`PB_UNSUPPORTED`]; see the
//! README, "Interface gaps".

use alloc::vec::Vec;

pub const PB_OK: u32 = 0;
/// The type is not on the pasteboard, or was promised by an owner that quit.
pub const PB_NO_TYPE: u32 = 1;
pub const PB_NOT_OWNER: u32 = 2;
pub const PB_STALE: u32 = 3;
pub const PB_TOO_BIG: u32 = 4;
pub const PB_BAD_REQUEST: u32 = 5;
pub const PB_LIMIT: u32 = 6;
/// Tirol U09 only: the service does not implement the call (not a Y03 code).
pub const PB_UNSUPPORTED: u32 = 0x100;

/// Y03 chunk size. The client functions chunk; this crate never needs to.
pub const PB_CHUNK: usize = 128;

/// A promise the owner is asked to keep (Y03 `pb::Provide`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provide {
    pub change: u64,
    pub board: Vec<u8>,
    pub ty: Vec<u8>,
}

/// One process's connection to the pboard service. Errors (`Err(i32)`) are
/// transport failures; `Ok(status)` carries the service's answer.
pub trait Pboard {
    /// Take ownership and empty `board`. `promises`: whether this process will
    /// promise types (Y03 passes a receive right). `(status, new change count)`.
    fn clear(&mut self, board: &[u8], promises: bool) -> Result<(u32, u64), i32>;
    /// Eager data for `ty`, written under `change`.
    fn write(&mut self, board: &[u8], change: u64, ty: &[u8], data: &[u8]) -> Result<u32, i32>;
    /// Declare `ty` without data; the service asks for it on first read.
    fn promise(&mut self, board: &[u8], change: u64, ty: &[u8]) -> Result<u32, i32>;
    /// Keep a promise.
    fn fulfill(&mut self, p: &Provide, data: &[u8]) -> Result<u32, i32>;
    /// `(change count, types)` in declaration order.
    fn types(&mut self, board: &[u8]) -> Result<(u64, Vec<Vec<u8>>), i32>;
    /// `Ok(Ok(data))`, or `Ok(Err(status))` for nil. May wait while the owner
    /// keeps a promise.
    fn read(&mut self, board: &[u8], ty: &[u8]) -> Result<Result<Vec<u8>, u32>, i32>;
    fn change_count(&mut self, board: &[u8]) -> Result<u64, i32>;
    /// One pending promise request for this process, without blocking.
    fn take(&mut self) -> Option<Provide>;

    /// Not in Y03 v0. Any process may set where promised files should be
    /// written, for the current change count only.
    fn set_paste_location(&mut self, _board: &[u8], _change: u64, _url: &[u8]) -> Result<u32, i32> {
        Ok(PB_UNSUPPORTED)
    }
    /// Not in Y03 v0. The location set for the current change count.
    fn paste_location(&mut self, _board: &[u8]) -> Result<Result<Vec<u8>, u32>, i32> {
        Ok(Err(PB_UNSUPPORTED))
    }
}
