//! Tirol v0 preferences protocol over Mach messages.
//!
//! The Mac's cfprefsd speaks a private XPC protocol; Tirol has no libxpc yet (L14), so
//! v0 is an original MIG-shaped protocol: simple requests (header, NDR record, then
//! arguments, size padded to 4) to the daemon's service port with a send-once reply
//! right; replies carry id + 100, NDR, a RetCode (`Status`) and, on success, out
//! arguments. Little-endian. Every message fits in `MAX_MSG` (F04's inline limit), so
//! a domain larger than one reply is read in chunks, restarted if its generation moves.
//!
//! | id | request body after NDR | reply body after NDR, RetCode |
//! |---|---|---|
//! | 7200 READ | domain, u32 offset | u64 gen, u32 total, u32 len, len bytes |
//! | 7201 SET | domain, key, u8 op (1 set, 0 remove), u16 len, len bytes of `bplist00` | u64 gen |
//! | 7202 SYNC | domain | u64 gen |
//! | 7203 OBSERVE | complex: one port descriptor (MAKE_SEND of the observer port), then NDR, domain | — |
//! | 7250 NOTICE | daemon to observer, no reply: u64 gen, domain | |
//!
//! domain = u8 user (0 current, 1 any), u8 host (0 current, 1 any), u8 n, n bytes of
//! application name. key = u8 n (1..=64), n bytes UTF-8.
use crate::domain::{check_app, Domain, Host, User};
use alloc::string::String;
use alloc::vec::Vec;
use tirol_mig::wire::{HEADER_SIZE, NDR};

pub const READ: i32 = 7200;
pub const SET: i32 = 7201;
pub const SYNC: i32 = 7202;
pub const OBSERVE: i32 = 7203;
pub const NOTICE: i32 = 7250;

/// Largest message built or accepted (F05's limit, inside F04's).
pub use tirol_mig::wire::MAX_MSG;
/// Bytes of a domain's encoding per READ reply.
pub const CHUNK: usize = 192;
pub const MAX_KEY: usize = 64;

/// The service the daemon checks in (launchd MachServices name of the per-user agent).
pub const SERVICE: &[u8] = b"com.apple.cfprefsd.agent";

/// RetCode values. 0 and the MIG codes are MIG's; the rest are Tirol v0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Malformed request (MIG_BAD_ARGUMENTS).
    BadArguments,
    /// Unknown routine (MIG_BAD_ID).
    BadId,
    /// Any-user domain written by a per-user daemon.
    NotPrivileged,
    /// The file system failed; nothing was lost, retry synchronize.
    Io,
    /// The domain's file is not a dictionary `bplist00`; it is left untouched.
    Corrupt,
    /// The domain's file is in a format v0 does not read (XML, `bplist15`).
    Unsupported,
    /// Key or value too large for one message, or a chunked read kept moving.
    TooLarge,
    /// Observer table full.
    TooMany,
    /// A transport error (`mach_msg_return_t` or reply mismatch), client side only.
    Transport(u32),
}

impl Status {
    pub fn code(self) -> i32 {
        match self {
            Status::Ok => 0,
            Status::BadArguments => tirol_mig::wire::MIG_BAD_ARGUMENTS,
            Status::BadId => tirol_mig::wire::MIG_BAD_ID,
            Status::NotPrivileged => 1,
            Status::Io => 2,
            Status::Corrupt => 3,
            Status::Unsupported => 4,
            Status::TooLarge => 5,
            Status::TooMany => 6,
            Status::Transport(k) => k as i32,
        }
    }

    pub fn from_code(c: i32) -> Status {
        match c {
            0 => Status::Ok,
            -304 => Status::BadArguments,
            -303 => Status::BadId,
            1 => Status::NotPrivileged,
            2 => Status::Io,
            3 => Status::Corrupt,
            4 => Status::Unsupported,
            5 => Status::TooLarge,
            6 => Status::TooMany,
            k => Status::Transport(k as u32),
        }
    }
}

/// Little-endian body writer.
#[derive(Default)]
pub struct W(pub Vec<u8>);

impl W {
    pub fn ndr() -> W {
        W(Vec::from(&NDR[..]))
    }
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.0.extend_from_slice(b);
        self
    }
    pub fn domain(&mut self, d: &Domain) -> &mut Self {
        self.u8(d.user as u8).u8(d.host as u8).u8(d.app.len() as u8);
        self.bytes(d.app.as_bytes())
    }
    pub fn key(&mut self, k: &str) -> &mut Self {
        self.u8(k.len() as u8).bytes(k.as_bytes())
    }
    /// Pad to 4 and return the body; `None` if the message would exceed `MAX_MSG`.
    pub fn finish(mut self, extra: usize) -> Option<Vec<u8>> {
        while self.0.len() % 4 != 0 {
            self.0.push(0);
        }
        (HEADER_SIZE + extra + self.0.len() <= MAX_MSG).then_some(self.0)
    }
}

/// Bounded little-endian body reader. Trailing bytes after the last field may only be
/// zero padding to 4.
pub struct R<'a> {
    b: &'a [u8],
    off: usize,
}

impl<'a> R<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        R { b, off: 0 }
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.off..self.off.checked_add(n)?)?;
        self.off += n;
        Some(s)
    }
    pub fn ndr(&mut self) -> bool {
        self.take(8) == Some(&NDR[..])
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn u64(&mut self) -> Option<u64> {
        self.take(8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn domain(&mut self) -> Option<Domain> {
        let user = match self.u8()? {
            0 => User::Current,
            1 => User::Any,
            _ => return None,
        };
        let host = match self.u8()? {
            0 => Host::Current,
            1 => Host::Any,
            _ => return None,
        };
        let n = self.u8()? as usize;
        let app = core::str::from_utf8(self.take(n)?).ok()?;
        check_app(app).ok()?;
        Some(Domain {
            app: String::from(app),
            user,
            host,
        })
    }
    pub fn key(&mut self) -> Option<&'a str> {
        let n = self.u8()? as usize;
        if n == 0 || n > MAX_KEY {
            return None;
        }
        core::str::from_utf8(self.take(n)?).ok()
    }
    /// Only padding (fewer than 4 zero bytes) remains.
    pub fn done(&self) -> bool {
        let rest = &self.b[self.off.min(self.b.len())..];
        rest.len() < 4 && rest.iter().all(|&c| c == 0) && self.b.len() % 4 == 0
    }
}
