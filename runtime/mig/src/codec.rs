//! Bounded MIG codec over received Mach message bytes.
//!
//! Every right a received message carries (the reply port and each port descriptor) is
//! listed in [`Request::rights`], whether or not the message parses, so the caller can
//! always either consume it (by replying) or release it. Nothing is cast to a struct;
//! every field is read at an explicit, bounds-checked offset.
//!
//! ```text
//! header  0 bits | 4 size | 8 remote (reply) | 12 local | 16 voucher | 20 id
//! complex 24 count, then 12-byte port descriptors: +0 name | +4 pad | +8 pad:16 disp:8 type:8
//! body    NDR (8) then arguments packed to 4 bytes
//! ```
use crate::wire::*;

/// A right now held by the receiver, as the kernel named it in the receiver's space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Carried {
    pub name: u32,
    /// Received type: PORT_SEND, PORT_SEND_ONCE or PORT_RECEIVE (0 for none).
    pub ty: u8,
}

impl Carried {
    /// A real right that must be consumed or released (not null, not a dead name).
    pub fn held(&self) -> bool {
        self.ty != 0 && self.name != PORT_NULL && self.name != PORT_DEAD
    }
}

pub const MAX_DESC: usize = 4;
pub const MAX_RIGHTS: usize = 1 + MAX_DESC;

/// Rights a handler gives back to the caller to release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rights {
    pub n: u8,
    pub list: [Carried; MAX_RIGHTS],
}

impl Rights {
    pub fn push(&mut self, c: Carried) {
        if c.held() && (self.n as usize) < MAX_RIGHTS {
            self.list[self.n as usize] = c;
            self.n += 1;
        }
    }
    pub fn as_slice(&self) -> &[Carried] {
        &self.list[..self.n as usize]
    }
}

pub fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn put(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// A received request. `ok` is false when the framing is unusable; `rights` is still
/// complete as far as the bytes allow.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub ok: bool,
    pub bits: u32,
    pub id: i32,
    /// The reply right (remote field), if any.
    pub reply: Carried,
    /// The port the message arrived on and the right the sender used (local field).
    pub local: u32,
    pub local_ty: u8,
    pub complex: bool,
    pub ndesc: u8,
    pub desc: [Carried; MAX_DESC],
    /// Inline bytes after the header (and descriptors), up to msgh_size.
    pub body: &'a [u8],
}

impl<'a> Request<'a> {
    /// Parse a receive buffer: `msgh_size` bytes plus the trailer.
    pub fn parse(b: &'a [u8]) -> Request<'a> {
        let mut r = Request {
            ok: false,
            bits: 0,
            id: 0,
            reply: Carried::default(),
            local: 0,
            local_ty: 0,
            complex: false,
            ndesc: 0,
            desc: [Carried::default(); MAX_DESC],
            body: &[],
        };
        let (Some(bits), Some(size), Some(remote), Some(local), Some(id)) = (
            u32_at(b, 0),
            u32_at(b, 4),
            u32_at(b, 8),
            u32_at(b, 12),
            u32_at(b, 20),
        ) else {
            return r;
        };
        r.bits = bits;
        r.id = id as i32;
        r.reply = Carried {
            name: remote,
            ty: (bits & BITS_REMOTE_MASK) as u8,
        };
        r.local = local;
        r.local_ty = ((bits & BITS_LOCAL_MASK) >> 8) as u8;
        r.complex = bits & BITS_COMPLEX != 0;
        let size = size as usize;
        // msgh_size covers header and body; the trailer follows it.
        let framed = size >= HEADER_SIZE
            && size & 3 == 0
            && size.checked_add(TRAILER_SIZE).is_some_and(|e| e <= b.len());
        let end = if framed { size } else { b.len() };
        let mut off = HEADER_SIZE;
        if r.complex {
            let Some(n) = u32_at(&b[..end], off) else {
                return r;
            };
            off += 4;
            let n = n as usize;
            for i in 0..n.min(MAX_DESC) {
                let (Some(name), Some(w)) = (u32_at(&b[..end], off), u32_at(&b[..end], off + 8))
                else {
                    return r;
                };
                r.desc[i] = Carried {
                    name,
                    ty: if (w >> 24) as u8 == DESC_PORT {
                        (w >> 16) as u8
                    } else {
                        0
                    },
                };
                r.ndesc += 1;
                off += DESC_SIZE;
            }
            if n > MAX_DESC {
                return r;
            }
        }
        r.body = &b[off.min(end)..end];
        r.ok = framed && off <= end;
        r
    }

    /// Every right the message put in the receiver's space.
    pub fn rights(&self) -> Rights {
        let mut out = Rights::default();
        out.push(self.reply);
        for d in &self.desc[..self.ndesc as usize] {
            out.push(*d);
        }
        out
    }

    /// Descriptor rights only (the reply right is consumed by replying).
    pub fn desc_rights(&self) -> Rights {
        let mut out = Rights::default();
        for d in &self.desc[..self.ndesc as usize] {
            out.push(*d);
        }
        out
    }

    /// A reply is possible: the reply field names a send-once or send right.
    pub fn can_reply(&self) -> bool {
        self.reply.held() && matches!(self.reply.ty, PORT_SEND_ONCE | PORT_SEND)
    }
}

/// Bounded reader over a request body.
pub struct Reader<'a> {
    b: &'a [u8],
    off: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Reader { b, off: 0 }
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.off..self.off.checked_add(n)?)?;
        self.off += n;
        Some(s)
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn u64(&mut self) -> Option<u64> {
        let lo = u64::from(self.u32()?);
        let hi = u64::from(self.u32()?);
        Some(lo | hi << 32)
    }
    pub fn ndr(&mut self) -> bool {
        self.take(8) == Some(&NDR[..])
    }
    pub fn done(&self) -> bool {
        self.off == self.b.len()
    }
}

/// Write a reply header for `req` (reply id = id + 100, remote = the reply right moved
/// back). Returns the offset after the header.
fn reply_header(out: &mut [u8], req: &Request, complex: bool, size: usize) -> usize {
    let mut bits = u32::from(req.reply.ty); // PORT_SEND_ONCE == MOVE_SEND_ONCE, etc.
    if complex {
        bits |= BITS_COMPLEX;
    }
    put(out, 0, bits);
    put(out, 4, size as u32);
    put(out, 8, req.reply.name);
    put(out, 12, PORT_NULL);
    put(out, 16, PORT_NULL);
    put(out, 20, req.id.wrapping_add(REPLY_ID_DELTA) as u32);
    HEADER_SIZE
}

/// `mig_reply_error_t` with `code`. Returns its length.
pub fn error_reply(out: &mut [u8], req: &Request, code: i32) -> usize {
    let off = reply_header(out, req, false, ERROR_REPLY_SIZE);
    out[off..off + 8].copy_from_slice(&NDR);
    put(out, off + 8, code as u32);
    ERROR_REPLY_SIZE
}

/// A complex reply with one port descriptor, then `tail` (NDR and plain out arguments,
/// if the routine has any). Returns its length.
pub fn port_reply(out: &mut [u8], req: &Request, port: u32, disp: u8, tail: &[u8]) -> usize {
    let size = HEADER_SIZE + 4 + DESC_SIZE + tail.len();
    let mut off = reply_header(out, req, true, size);
    put(out, off, 1);
    off += 4;
    put(out, off, port);
    put(out, off + 4, 0);
    put(
        out,
        off + 8,
        (u32::from(disp) << 16) | (u32::from(DESC_PORT) << 24),
    );
    off += DESC_SIZE;
    out[off..off + tail.len()].copy_from_slice(tail);
    size
}

/// Client side: a simple (non-complex) request to `dest` over a send right, asking for
/// a send-once reply on `reply_port`. `body` starts with the NDR record. Returns length.
pub fn request(out: &mut [u8], dest: u32, reply_port: u32, id: i32, body: &[u8]) -> usize {
    let size = HEADER_SIZE + body.len();
    put(
        out,
        0,
        u32::from(COPY_SEND) | (u32::from(MAKE_SEND_ONCE) << 8),
    );
    put(out, 4, size as u32);
    put(out, 8, dest);
    put(out, 12, reply_port);
    put(out, 16, PORT_NULL);
    put(out, 20, id as u32);
    out[HEADER_SIZE..size].copy_from_slice(body);
    size
}

/// Client side: a reply decoded and checked against the request id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// A complex reply: the one port descriptor, plus the plain tail.
    Port(Carried),
    /// `mig_reply_error_t` with a non-zero RetCode.
    Error(i32),
}

/// Check a received reply. On any error the returned `Rights` must be released.
pub fn parse_reply(
    b: &[u8],
    req_id: i32,
    want_ty: u8,
    tail: usize,
) -> (Result<Reply, i32>, Rights) {
    let r = Request::parse(b);
    let all = r.rights();
    if !r.ok {
        return (Err(MIG_TYPE_ERROR), all);
    }
    if r.id != req_id.wrapping_add(REPLY_ID_DELTA) {
        return (Err(MIG_REPLY_MISMATCH), all);
    }
    // A reply carries no reply right of its own.
    if r.reply.ty != 0 || r.reply.name != PORT_NULL {
        return (Err(MIG_TYPE_ERROR), all);
    }
    if !r.complex {
        let mut rd = Reader::new(r.body);
        let code = if rd.ndr() { rd.u32() } else { None };
        return match code {
            Some(c) if rd.done() && c != 0 => (Ok(Reply::Error(c as i32)), all),
            _ => (Err(MIG_TYPE_ERROR), all),
        };
    }
    let d = r.desc[0];
    if r.ndesc != 1 || d.ty != want_ty || r.body.len() != tail {
        return (Err(MIG_TYPE_ERROR), all);
    }
    (Ok(Reply::Port(d)), Rights::default())
}

/// What a service handler decided. The caller sends `out[..reply]` (if non-zero), then
/// releases `release`, then applies `commit` only if the reply was delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub reply: usize,
    pub release: Rights,
    pub commit: Commit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commit {
    None,
    /// The reply moves service `n`'s receive right out.
    CheckIn(u8),
    /// The reply copies a send right to service `n`.
    LookUp(u8),
}
