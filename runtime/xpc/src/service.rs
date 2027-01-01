//! Bundled XPC services (`xpc_main`) and file descriptors over XPC.
//!
//! `xpc_main` follows Darling's `runtime.m`: the main bundle must be an XPC service
//! (`CFBundlePackageType` = `XPC!`), its `CFBundleIdentifier` is the service name, it
//! checks in with launchd under that name and hands every peer to the handler. Reading
//! the bundle's Info.plist is the caller's job until CoreFoundation lands (see
//! `BundleInfo`), and the loop is a step function because there is no libdispatch.
//!
//! File descriptors travel as fileports (`fileport_makeport` / `fileport_makefd`), a
//! send right per fd. Tirol's kernel has no fileports yet, so the `Fileports` trait is
//! the seam; tests implement it with a file-table server task.
use crate::conn::{Connection, Event, Listener, XpcError};
use crate::object::{Dict, Object};
use alloc::vec::Vec;
use tirol_mig::port::Mach;

/// The two keys `xpc_main` reads from the main bundle's Info.plist.
#[derive(Debug, Clone)]
pub struct BundleInfo<'a> {
    pub package_type: &'a [u8],
    pub identifier: &'a [u8],
}

/// Why `xpc_main` refused to start (Darling aborts with these messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainErr {
    /// "xpc_main() called by non-XPC service"
    NotXpcService,
    /// No `CFBundleIdentifier`.
    NoIdentifier,
    /// launchd refused the check-in (the service is not declared for this job).
    CheckIn(i32),
}

/// An XPC service's main loop state: the listener plus the peers it accepted.
#[derive(Debug)]
pub struct XpcMain {
    pub listener: Listener,
    pub peers: Vec<Connection>,
}

impl XpcMain {
    /// `xpc_main`, up to the point where Darling calls `dispatch_main`.
    pub fn start<M: Mach>(
        m: &mut M,
        bootstrap: u32,
        mig_reply: u32,
        info: &BundleInfo,
    ) -> Result<XpcMain, MainErr> {
        if info.package_type != b"XPC!" {
            return Err(MainErr::NotXpcService);
        }
        if info.identifier.is_empty() {
            return Err(MainErr::NoIdentifier);
        }
        let listener = Listener::mach_service(m, bootstrap, mig_reply, info.identifier)
            .map_err(MainErr::CheckIn)?;
        Ok(XpcMain {
            listener,
            peers: Vec::new(),
        })
    }

    /// One turn of the loop: accept new peers, then deliver each peer's pending events
    /// to `handler`. Peers that end (invalid) are dropped after their last event.
    /// Returns the number of events delivered.
    pub fn step<M: Mach>(
        &mut self,
        m: &mut M,
        mut handler: impl FnMut(&mut M, &mut Connection, Event),
    ) -> usize {
        while let Some(p) = self.listener.accept(m) {
            self.peers.push(p);
        }
        let mut n = 0;
        let mut i = 0;
        while i < self.peers.len() {
            while let Some(ev) = self.peers[i].poll(m) {
                n += 1;
                handler(m, &mut self.peers[i], ev);
            }
            if self.peers[i].is_invalid() {
                let mut p = self.peers.remove(i);
                p.cancel(m);
                while p.poll(m).is_some() {}
            } else {
                i += 1;
            }
        }
        n
    }
}

/// Fileports: fd <-> send right. `make_port` gives a new send right naming the open
/// file; `make_fd` opens a new descriptor for the file a received right names.
pub trait Fileports<M: Mach> {
    fn make_port(&mut self, m: &mut M, fd: i32) -> Option<u32>;
    fn make_fd(&mut self, m: &mut M, port: u32) -> Option<i32>;
}

/// `xpc_fd_create`: an fd object owning a fileport right (dropped by the message send:
/// the encoder copies it, so the caller deallocates after sending, as Darling's
/// `xpc_fd` dealloc does).
pub fn fd_create<M: Mach, F: Fileports<M>>(
    m: &mut M,
    f: &mut F,
    fd: i32,
) -> Result<Object, XpcError> {
    f.make_port(m, fd)
        .map(Object::Fd)
        .ok_or(XpcError::Unsupported("xpc_fileport"))
}

/// `xpc_dictionary_dup_fd`: a new descriptor for the file in `d[key]`.
pub fn dup_fd<M: Mach, F: Fileports<M>>(m: &mut M, f: &mut F, d: &Dict, key: &[u8]) -> Option<i32> {
    match d.get(key) {
        Some(Object::Fd(port)) => f.make_fd(m, *port),
        _ => None,
    }
}

/// Release the rights a dictionary's objects own (`xpc_release` of the message).
pub fn release_dict<M: Mach>(m: &mut M, d: &Dict) {
    let mut v = Vec::new();
    for (_, o) in &d.entries {
        o.ports(&mut v);
    }
    for p in v {
        m.deallocate(p);
    }
}
