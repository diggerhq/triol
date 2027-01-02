//! Serializer and deserializer for the `@XPC` v5 payload.
//!
//! Encoding never fails silently: it returns the payload and the port rights in
//! descriptor order (grouped by disposition, as Darling's serializer does). Decoding is
//! total over any byte slice: bounded reads, bounded nesting, every length checked.
use crate::object::{Dict, Object};
use crate::wire::*;
use alloc::vec::Vec;
use tirol_mig::wire::{COPY_SEND, MOVE_RECEIVE, PORT_RECEIVE, PORT_SEND, PORT_SEND_ONCE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeErr {
    /// A dictionary key or string contains NUL.
    Nul,
    /// Valid XPC, not implemented on Tirol yet; `what` is the T0 UNSUPPORTED name.
    Unsupported(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeErr {
    Truncated,
    BadMagic(u32),
    BadVersion(u32),
    BadType(u32),
    /// A container's or string's declared size disagrees with its contents.
    BadLength,
    /// A string or key with no NUL inside the payload.
    NotTerminated,
    TooDeep,
    /// An object needs a port the message did not carry.
    MissingPort,
    /// The root object is not a dictionary.
    NotDictionary,
    Unsupported(&'static str),
}

/// A port right to put in the message: name in the sender's space and send disposition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutPort {
    pub name: u32,
    pub disp: u8,
}

#[derive(Debug, Default)]
pub struct Encoder {
    pub buf: Vec<u8>,
    /// One list per send disposition, MOVE_RECEIVE (16) .. MAKE_SEND_ONCE (21).
    groups: [Vec<u32>; 6],
}

impl Encoder {
    /// A message body with the `@XPC` header.
    pub fn with_header() -> Self {
        let mut e = Encoder::default();
        e.u32(MAGIC);
        e.u32(VERSION);
        e
    }
    /// A headerless body (the check-in message).
    pub fn bare() -> Self {
        Encoder::default()
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
        self.buf.resize(pad4(self.buf.len()), 0);
    }
    fn cstr(&mut self, s: &[u8]) -> Result<(), EncodeErr> {
        if s.contains(&0) {
            return Err(EncodeErr::Nul);
        }
        self.buf.extend_from_slice(s);
        self.buf.push(0);
        self.buf.resize(pad4(self.buf.len()), 0);
        Ok(())
    }
    pub fn port(&mut self, name: u32, disp: u8) {
        debug_assert!((MOVE_RECEIVE..=MOVE_RECEIVE + 5).contains(&disp));
        self.groups[usize::from(disp - MOVE_RECEIVE)].push(name);
    }
    fn container(
        &mut self,
        ty: u32,
        count: usize,
        body: impl FnOnce(&mut Self) -> Result<(), EncodeErr>,
    ) -> Result<(), EncodeErr> {
        self.u32(ty);
        let at = self.buf.len();
        self.u32(0);
        let start = self.buf.len();
        self.u32(count as u32);
        body(self)?;
        let len = (self.buf.len() - start) as u32;
        self.buf[at..at + 4].copy_from_slice(&len.to_le_bytes());
        Ok(())
    }
    pub fn object(&mut self, o: &Object) -> Result<(), EncodeErr> {
        match o {
            Object::Null => self.u32(T_NULL),
            Object::Bool(b) => {
                self.u32(T_BOOL);
                self.u32(u32::from(*b));
            }
            Object::Int64(v) => {
                self.u32(T_INT64);
                self.u64(*v as u64);
            }
            Object::Uint64(v) => {
                self.u32(T_UINT64);
                self.u64(*v);
            }
            Object::Double(bits) => {
                self.u32(T_DOUBLE);
                self.u64(*bits);
            }
            Object::Date(v) => {
                self.u32(T_DATE);
                self.u64(*v as u64);
            }
            Object::Data(d) => {
                if d.len() > DATA_INLINE_MAX {
                    return Err(EncodeErr::Unsupported("xpc_data_ool"));
                }
                self.u32(T_DATA);
                self.u32(d.len() as u32);
                self.bytes(d);
            }
            Object::String(s) => {
                self.u32(T_STRING);
                self.u32(s.len() as u32 + 1);
                self.cstr(s)?;
            }
            Object::Uuid(u) => {
                self.u32(T_UUID);
                self.bytes(u);
            }
            Object::Fd(p) => {
                self.u32(T_FD);
                self.port(*p, COPY_SEND);
            }
            Object::MachSend(p) => {
                self.u32(T_MACH_SEND);
                self.port(*p, COPY_SEND);
            }
            Object::Endpoint(p) => {
                self.u32(T_ENDPOINT);
                self.port(*p, COPY_SEND);
            }
            Object::Array(a) => {
                self.container(T_ARRAY, a.len(), |e| a.iter().try_for_each(|o| e.object(o)))?
            }
            Object::Dictionary(d) => self.container(T_DICT, d.len(), |e| {
                d.entries.iter().try_for_each(|(k, v)| {
                    e.cstr(k)?;
                    e.object(v)
                })
            })?,
        }
        Ok(())
    }
    /// The descriptors in wire order. More than one port of one disposition needs an
    /// out-of-line port array, which Tirol's Mach layer does not have yet.
    pub fn ports(&self) -> Result<Vec<OutPort>, EncodeErr> {
        let mut out = Vec::new();
        for (i, g) in self.groups.iter().enumerate() {
            if g.len() > OOL_PORT_THRESHOLD {
                return Err(EncodeErr::Unsupported("xpc_ool_ports"));
            }
            out.extend(g.iter().map(|&name| OutPort {
                name,
                disp: MOVE_RECEIVE + i as u8,
            }));
        }
        Ok(out)
    }
}

/// Serialize a message dictionary: `@XPC`, version 5, the root dictionary.
pub fn encode(d: &Dict) -> Result<(Vec<u8>, Vec<OutPort>), EncodeErr> {
    let mut e = Encoder::with_header();
    e.container(T_DICT, d.len(), |e| {
        d.entries.iter().try_for_each(|(k, v)| {
            e.cstr(k)?;
            e.object(v)
        })
    })?;
    let ports = e.ports()?;
    Ok((e.buf, ports))
}

/// Received port rights by right type (receive, send, send-once), in descriptor order.
/// Objects take them front to back, as Darling's deserializer does.
#[derive(Debug, Default, Clone)]
pub struct InPorts {
    lists: [Vec<u32>; 3],
    next: [usize; 3],
}

impl InPorts {
    pub fn push(&mut self, name: u32, ty: u8) -> bool {
        match ty {
            PORT_RECEIVE | PORT_SEND | PORT_SEND_ONCE => {
                self.lists[usize::from(ty - PORT_RECEIVE)].push(name);
                true
            }
            _ => false,
        }
    }
    pub fn take(&mut self, ty: u8) -> Option<u32> {
        let i = usize::from(ty.checked_sub(PORT_RECEIVE)?);
        let l = self.lists.get(i)?;
        let n = *l.get(self.next[i])?;
        self.next[i] += 1;
        Some(n)
    }
    /// Rights no object took, as (name, right type): the caller releases them.
    pub fn untaken(&self) -> Vec<(u32, u8)> {
        let mut v = Vec::new();
        for i in 0..3 {
            for &n in &self.lists[i][self.next[i]..] {
                v.push((n, PORT_RECEIVE + i as u8));
            }
        }
        v
    }
    /// Every right, taken or not (to release after a failed decode).
    pub fn all(&self) -> Vec<(u32, u8)> {
        let mut v = Vec::new();
        for i in 0..3 {
            v.extend(self.lists[i].iter().map(|&n| (n, PORT_RECEIVE + i as u8)));
        }
        v
    }
}

pub struct Decoder<'a> {
    b: &'a [u8],
    off: usize,
    pub ports: InPorts,
}

impl<'a> Decoder<'a> {
    pub fn new(b: &'a [u8], ports: InPorts) -> Self {
        Decoder { b, off: 0, ports }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeErr> {
        let padded = pad4(n);
        if padded > self.b.len() - self.off {
            return Err(DecodeErr::Truncated);
        }
        let s = &self.b[self.off..self.off + n];
        self.off += padded;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, DecodeErr> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn u64(&mut self) -> Result<u64, DecodeErr> {
        let s = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(s);
        Ok(u64::from_le_bytes(a))
    }
    /// A NUL-terminated string inside the payload; returns it without the NUL.
    fn cstr(&mut self) -> Result<&'a [u8], DecodeErr> {
        let rest = &self.b[self.off..];
        let n = rest
            .iter()
            .position(|&c| c == 0)
            .ok_or(DecodeErr::NotTerminated)?;
        let s = self.take(n + 1)?;
        Ok(&s[..n])
    }
    fn port(&mut self, ty: u8) -> Result<u32, DecodeErr> {
        self.ports.take(ty).ok_or(DecodeErr::MissingPort)
    }
    /// `readObject`: one object of any supported type.
    pub fn object(&mut self, depth: usize) -> Result<Object, DecodeErr> {
        if depth > MAX_DEPTH {
            return Err(DecodeErr::TooDeep);
        }
        let ty = self.u32()?;
        Ok(match ty {
            T_NULL => Object::Null,
            T_BOOL => Object::Bool(self.u32()? != 0),
            T_INT64 => Object::Int64(self.u64()? as i64),
            T_UINT64 => Object::Uint64(self.u64()?),
            T_DOUBLE => Object::Double(self.u64()?),
            T_DATE => Object::Date(self.u64()? as i64),
            T_DATA => {
                let len = self.u32()? as usize;
                if len > DATA_INLINE_MAX {
                    return Err(DecodeErr::Unsupported("xpc_data_ool"));
                }
                Object::Data(self.take(len)?.to_vec())
            }
            T_STRING => {
                let len = self.u32()? as usize;
                let s = self.cstr()?;
                if s.len() + 1 != len {
                    return Err(DecodeErr::BadLength);
                }
                Object::String(s.to_vec())
            }
            T_UUID => {
                let mut u = [0u8; 16];
                u.copy_from_slice(self.take(16)?);
                Object::Uuid(u)
            }
            T_FD => Object::Fd(self.port(PORT_SEND)?),
            T_MACH_SEND => Object::MachSend(self.port(PORT_SEND)?),
            T_ENDPOINT => Object::Endpoint(self.port(PORT_SEND)?),
            T_ARRAY | T_DICT => {
                let len = self.u32()? as usize;
                let start = self.off;
                if len > self.b.len() - start {
                    return Err(DecodeErr::Truncated);
                }
                let count = self.u32()? as usize;
                // Every entry takes at least 4 bytes: bound the count before looping.
                if count > len / 4 {
                    return Err(DecodeErr::BadLength);
                }
                let o = if ty == T_ARRAY {
                    let mut a = Vec::with_capacity(count);
                    for _ in 0..count {
                        a.push(self.object(depth + 1)?);
                    }
                    Object::Array(a)
                } else {
                    let mut d = Dict::new();
                    for _ in 0..count {
                        let k = self.cstr()?;
                        let v = self.object(depth + 1)?;
                        // A repeated key keeps the last value (Darling's set semantics).
                        d.set(k, v);
                    }
                    Object::Dictionary(d)
                };
                if self.off - start != len {
                    return Err(DecodeErr::BadLength);
                }
                o
            }
            T_POINTER => return Err(DecodeErr::Unsupported("xpc_pointer")),
            T_SHMEM => return Err(DecodeErr::Unsupported("xpc_shmem")),
            T_ERROR => return Err(DecodeErr::Unsupported("xpc_error_object")),
            T_CONNECTION => return Err(DecodeErr::Unsupported("xpc_connection_object")),
            T_MACH_RECV => return Err(DecodeErr::Unsupported("xpc_mach_recv")),
            t if (T_NULL..=T_FILE_TRANSFER).contains(&t) && t & 0xfff == 0 => {
                return Err(DecodeErr::Unsupported("xpc_serial_type"))
            }
            t => return Err(DecodeErr::BadType(t)),
        })
    }
}

/// Deserialize a message body: header, then a root dictionary. Bytes after the root are
/// ignored, as Darling does. Returns the dictionary and the decoder's port state (the
/// caller releases the rights no object took).
pub fn decode(b: &[u8], ports: InPorts) -> (Result<Dict, DecodeErr>, InPorts) {
    let mut d = Decoder::new(b, ports);
    let r = (|| {
        let m = d.u32()?;
        if m != MAGIC {
            return Err(DecodeErr::BadMagic(m));
        }
        let v = d.u32()?;
        if v != VERSION {
            return Err(DecodeErr::BadVersion(v));
        }
        match d.object(0)? {
            Object::Dictionary(dict) => Ok(dict),
            _ => Err(DecodeErr::NotDictionary),
        }
    })();
    (r, d.ports)
}
