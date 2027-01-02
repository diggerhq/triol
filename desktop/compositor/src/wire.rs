//! Wayland wire format: 32-bit host-endian words. Header word 0 is the
//! sender object id, word 1 is `(size << 16) | opcode` where size counts the
//! header. Strings are a length (including the NUL) then bytes padded to 4;
//! arrays a byte length then padded bytes. File descriptors travel out of
//! band (SCM_RIGHTS on a Unix socket) and are not in the body.

use alloc::string::String;
use alloc::vec::Vec;

pub const HEADER: usize = 8;
/// libwayland's limit on one message (header included).
pub const MAX_MESSAGE: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub enum WireError {
    /// Not enough bytes yet for the next message (wait for more input).
    Incomplete,
    /// Size field smaller than the header, not a multiple of 4 or too big.
    BadSize,
    /// An argument runs past the end of its message or is malformed.
    BadArgument,
}

/// One decoded request.
#[derive(Debug)]
pub struct Message<'a> {
    pub sender: u32,
    pub opcode: u16,
    pub body: &'a [u8],
}

/// Splits the next message off `buf`; returns it and its total length.
pub fn next_message(buf: &[u8]) -> Result<(Message<'_>, usize), WireError> {
    if buf.len() < HEADER {
        return Err(WireError::Incomplete);
    }
    let sender = u32::from_ne_bytes(buf[0..4].try_into().unwrap());
    let w1 = u32::from_ne_bytes(buf[4..8].try_into().unwrap());
    let size = (w1 >> 16) as usize;
    let opcode = (w1 & 0xffff) as u16;
    if size < HEADER || !size.is_multiple_of(4) || size > MAX_MESSAGE {
        return Err(WireError::BadSize);
    }
    if buf.len() < size {
        return Err(WireError::Incomplete);
    }
    Ok((
        Message {
            sender,
            opcode,
            body: &buf[HEADER..size],
        },
        size,
    ))
}

/// Sequential argument reader over a message body.
pub struct Args<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Args<'a> {
    pub fn new(body: &'a [u8]) -> Self {
        Args { b: body, at: 0 }
    }

    pub fn uint(&mut self) -> Result<u32, WireError> {
        let s = self
            .b
            .get(self.at..self.at + 4)
            .ok_or(WireError::BadArgument)?;
        self.at += 4;
        Ok(u32::from_ne_bytes(s.try_into().unwrap()))
    }

    pub fn int(&mut self) -> Result<i32, WireError> {
        self.uint().map(|v| v as i32)
    }

    /// `object` or `new_id` argument.
    pub fn object(&mut self) -> Result<u32, WireError> {
        self.uint()
    }

    fn bytes(&mut self) -> Result<&'a [u8], WireError> {
        let len = self.uint()? as usize;
        let padded = len.checked_add(3).ok_or(WireError::BadArgument)? & !3;
        let s = self
            .b
            .get(self.at..self.at.checked_add(padded).ok_or(WireError::BadArgument)?)
            .ok_or(WireError::BadArgument)?;
        self.at += padded;
        Ok(&s[..len])
    }

    /// A string (`None` for a null string).
    pub fn string(&mut self) -> Result<Option<String>, WireError> {
        let s = self.bytes()?;
        if s.is_empty() {
            return Ok(None);
        }
        let (last, text) = s.split_last().unwrap();
        if *last != 0 || text.contains(&0) {
            return Err(WireError::BadArgument);
        }
        core::str::from_utf8(text)
            .map(|t| Some(String::from(t)))
            .map_err(|_| WireError::BadArgument)
    }

    pub fn array(&mut self) -> Result<&'a [u8], WireError> {
        self.bytes()
    }

    /// True when every byte of the body was consumed.
    pub fn done(&self) -> bool {
        self.at == self.b.len()
    }
}

/// Builds one event.
pub struct Event {
    buf: Vec<u8>,
}

impl Event {
    pub fn new(sender: u32, opcode: u16) -> Self {
        let mut buf = Vec::with_capacity(32);
        buf.extend_from_slice(&sender.to_ne_bytes());
        buf.extend_from_slice(&(opcode as u32).to_ne_bytes());
        Event { buf }
    }

    pub fn uint(mut self, v: u32) -> Self {
        self.buf.extend_from_slice(&v.to_ne_bytes());
        self
    }

    pub fn int(self, v: i32) -> Self {
        self.uint(v as u32)
    }

    pub fn string(self, s: &str) -> Self {
        let mut b = Vec::from(s.as_bytes());
        b.push(0);
        self.array(&b)
    }

    pub fn array(mut self, a: &[u8]) -> Self {
        self.buf.extend_from_slice(&(a.len() as u32).to_ne_bytes());
        self.buf.extend_from_slice(a);
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0);
        }
        self
    }

    /// Finishes the header and appends the message to `out`.
    pub fn write(mut self, out: &mut Vec<u8>) {
        let size = self.buf.len() as u32;
        let w1 = u32::from_ne_bytes(self.buf[4..8].try_into().unwrap()) | (size << 16);
        self.buf[4..8].copy_from_slice(&w1.to_ne_bytes());
        out.extend_from_slice(&self.buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut out = Vec::new();
        Event::new(7, 3)
            .uint(0xdead)
            .int(-2)
            .string("wl_compositor")
            .array(&[1, 2, 3])
            .write(&mut out);
        let (m, n) = next_message(&out).unwrap();
        assert_eq!(n, out.len());
        assert_eq!((m.sender, m.opcode), (7, 3));
        let mut a = Args::new(m.body);
        assert_eq!(a.uint().unwrap(), 0xdead);
        assert_eq!(a.int().unwrap(), -2);
        assert_eq!(a.string().unwrap().as_deref(), Some("wl_compositor"));
        assert_eq!(a.array().unwrap(), &[1, 2, 3]);
        assert!(a.done());
    }

    #[test]
    fn malformed_messages_are_rejected() {
        let mut out = Vec::new();
        Event::new(1, 0).string("abc").write(&mut out);
        assert_eq!(
            next_message(&out[..out.len() - 1]).unwrap_err(),
            WireError::Incomplete
        );
        let mut bad = out.clone();
        bad[6] = 6; // size 6 < header... (low byte of size field on little endian)
        bad[7] = 0;
        assert_eq!(next_message(&bad).unwrap_err(), WireError::BadSize);
        // A string without its NUL.
        let mut nonul = Vec::new();
        Event::new(1, 0).array(b"abcd").write(&mut nonul);
        let (m, _) = next_message(&nonul).unwrap();
        assert_eq!(
            Args::new(m.body).string().unwrap_err(),
            WireError::BadArgument
        );
        // A length running past the body.
        let mut long = Vec::new();
        Event::new(1, 0).uint(100).write(&mut long);
        let (m, _) = next_message(&long).unwrap();
        assert_eq!(
            Args::new(m.body).array().unwrap_err(),
            WireError::BadArgument
        );
        assert_eq!(Args::new(&[]).uint().unwrap_err(), WireError::BadArgument);
    }
}
