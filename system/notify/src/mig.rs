//! Message building and argument reading on top of `tirol_mig::codec`.
//!
//! MIG packs arguments to 4 bytes. A variable `c_string[*:N]` argument is sent as
//! `offset` (u32, unused, 0), `count` (u32, bytes including the NUL) and the bytes padded
//! to 4 (the shape MIG generates; see README for what is unverified). Tirol v0 byte
//! fields (distnoted, pboard) are `count` and the bytes padded to 4.
use crate::wire::*;
use tirol_mig::codec::{Carried, Reader, Request};
use tirol_mig::port::Mach;
use tirol_mig::wire::{
    BITS_COMPLEX, COPY_SEND, DESC_PORT, HEADER_SIZE, MAKE_SEND, MAKE_SEND_ONCE, NDR, PORT_NULL,
    PORT_RECEIVE, REPLY_ID_DELTA, SEND_MSG, SEND_TIMEOUT,
};

/// Bounded writer. Any write past the end marks it failed instead of panicking.
pub struct Writer<'a> {
    pub b: &'a mut [u8],
    pub off: usize,
    pub ok: bool,
}

impl<'a> Writer<'a> {
    pub fn new(b: &'a mut [u8], off: usize) -> Self {
        Writer { b, off, ok: true }
    }
    pub fn bytes(&mut self, s: &[u8]) {
        match self.off.checked_add(s.len()) {
            Some(e) if e <= self.b.len() => {
                self.b[self.off..e].copy_from_slice(s);
                self.off = e;
            }
            _ => self.ok = false,
        }
    }
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.u32(v as u32);
        self.u32((v >> 32) as u32);
    }
    fn pad(&mut self) {
        while self.ok && self.off & 3 != 0 {
            self.bytes(&[0]);
        }
    }
    /// MIG `c_string[*:N]`: offset 0, count with NUL, bytes, NUL, padding.
    pub fn cstr(&mut self, s: &[u8]) {
        self.u32(0);
        self.u32(s.len() as u32 + 1);
        self.bytes(s);
        self.bytes(&[0]);
        self.pad();
    }
    /// Tirol v0 byte field: count, bytes, padding.
    pub fn data(&mut self, s: &[u8]) {
        self.u32(s.len() as u32);
        self.bytes(s);
        self.pad();
    }
    /// The length written, if everything fit.
    pub fn done(&self) -> Option<usize> {
        self.ok.then_some(self.off)
    }
}

fn put(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Read a MIG `c_string[*:max]`: the string without its NUL. `None` when the count is
/// zero or above `max`, there is no NUL inside the count, or the bytes run short.
pub fn read_cstr<'a>(r: &mut Reader<'a>, max: usize) -> Option<&'a [u8]> {
    let _offset = r.u32()?;
    let n = r.u32()? as usize;
    if n == 0 || n > max {
        return None;
    }
    let s = r.take(n)?;
    r.take((4 - n % 4) % 4)?;
    let end = s.iter().position(|&c| c == 0)?;
    Some(&s[..end])
}

/// Read a Tirol v0 byte field of at most `max` bytes.
pub fn read_data<'a>(r: &mut Reader<'a>, max: usize) -> Option<&'a [u8]> {
    let n = r.u32()? as usize;
    if n > max {
        return None;
    }
    let s = r.take(n)?;
    r.take((4 - n % 4) % 4)?;
    Some(s)
}

/// Start a routine's reply to `req` in `out`: header, NDR, RetCode 0. Returns a writer
/// for the out arguments; finish with [`finish`].
pub fn reply<'a>(out: &'a mut [u8], req: &Request) -> Writer<'a> {
    reply_to(out, req.reply, req.id)
}

/// [`reply`] for a request whose reply right was kept (a deferred reply).
pub fn reply_to(out: &mut [u8], right: Carried, id: i32) -> Writer<'_> {
    put(out, 0, u32::from(right.ty));
    put(out, 4, 0);
    put(out, 8, right.name);
    put(out, 12, PORT_NULL);
    put(out, 16, PORT_NULL);
    put(out, 20, id.wrapping_add(REPLY_ID_DELTA) as u32);
    let mut w = Writer::new(out, HEADER_SIZE);
    w.bytes(&NDR);
    w.u32(0);
    w
}

/// A message of `id` to `dest`, non-complex, copy-send, no reply port. Returns a writer
/// positioned after the NDR record.
pub fn oneway(out: &mut [u8], dest: u32, id: i32) -> Writer<'_> {
    put(out, 0, u32::from(COPY_SEND));
    put(out, 4, 0);
    put(out, 8, dest);
    put(out, 12, PORT_NULL);
    put(out, 16, PORT_NULL);
    put(out, 20, id as u32);
    let mut w = Writer::new(out, HEADER_SIZE);
    w.bytes(&NDR);
    w
}

/// A client request of `id` to `dest` with `ndesc` MAKE_SEND port descriptors (each a
/// receive right the caller holds), and a send-once reply right on `reply` (or none when
/// `reply` is PORT_NULL: a simpleroutine). Returns a writer positioned after the NDR.
pub fn request<'a>(out: &'a mut [u8], dest: u32, reply: u32, id: i32, ports: &[u32]) -> Writer<'a> {
    let mut bits = u32::from(COPY_SEND);
    if reply != PORT_NULL {
        bits |= u32::from(MAKE_SEND_ONCE) << 8;
    }
    if !ports.is_empty() {
        bits |= BITS_COMPLEX;
    }
    put(out, 0, bits);
    put(out, 4, 0);
    put(out, 8, dest);
    put(out, 12, reply);
    put(out, 16, PORT_NULL);
    put(out, 20, id as u32);
    let mut w = Writer::new(out, HEADER_SIZE);
    if !ports.is_empty() {
        w.u32(ports.len() as u32);
        for &p in ports {
            w.u32(p);
            w.u32(0);
            w.u32((u32::from(MAKE_SEND) << 16) | (u32::from(DESC_PORT) << 24));
        }
    }
    w.bytes(&NDR);
    w
}

/// Fill in `msgh_size` and return the length, or `None` if the writer overflowed or the
/// message is larger than F04 carries.
pub fn finish(w: Writer) -> Option<usize> {
    let n = w.done()?;
    if n > MAX_SEND {
        return None;
    }
    put(w.b, 4, n as u32);
    Some(n)
}

/// Send `out[..len]` without blocking (a server never waits on a client's queue).
pub fn send_now<M: Mach>(m: &mut M, out: &mut [u8], len: usize) -> u32 {
    m.msg(out, SEND_MSG | SEND_TIMEOUT, len as u32, 0, PORT_NULL, 0)
}

/// Give up one received right.
pub fn release_one<M: Mach>(m: &mut M, c: Carried) {
    if c.held() {
        if c.ty == PORT_RECEIVE {
            m.mod_refs(c.name, tirol_mig::wire::RIGHT_RECEIVE, -1);
        } else {
            m.deallocate(c.name);
        }
    }
}

/// True when our send right `name` has become a dead name (no dead-name notifications
/// in F04: mod_refs with delta 0 only checks the right type).
pub fn is_dead<M: Mach>(m: &mut M, name: u32) -> bool {
    m.mod_refs(name, tirol_mig::wire::RIGHT_DEAD_NAME, 0) == 0
}
