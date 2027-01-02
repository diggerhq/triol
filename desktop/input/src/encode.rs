//! One NSEvent record as an ASCII line (the DATA payload the guest prints, and what the host
//! model writes). Grammar, fields separated by one space:
//!
//!   t=10|11 k=<code hex2> f=<flags hex> c=<chars> i=<charactersIgnoringModifiers>
//!   t=12 k=<code hex2> f=<flags hex>
//!   t=1..7|25..27 b=<button> x=<x> y=<y> dx=<dx> dy=<dy> n=<clicks> f=<flags hex>
//!   t=22 x= y= dx= dy= p=<0|1> ph=<phase> f=
//!   t=30 x= y= m= ph= f=
//!   t=14 s=<subtype> d=<data1 hex> f=
//!
//! <chars> is `-` when empty, else the scalars in lower-case hex joined by `.`.
use crate::nsevent::{Chars, NsEvent};
use core::fmt::{self, Write};

/// Fixed-size line buffer.
pub struct Line {
    buf: [u8; 192],
    len: usize,
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

impl Line {
    pub const fn new() -> Self {
        Self {
            buf: [0; 192],
            len: 0,
        }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > self.buf.len() {
            return Err(fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

struct C<'a>(&'a Chars);

impl fmt::Display for C<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("-");
        }
        for (i, c) in self.0.as_slice().iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            write!(f, "{c:x}")?;
        }
        Ok(())
    }
}

pub fn encode(ev: &NsEvent) -> Line {
    let mut l = Line::new();
    let _ = match *ev {
        NsEvent::Key {
            kind,
            code,
            flags,
            ref chars,
            ref ign,
        } => write!(
            l,
            "t={kind} k={code:02x} f={flags:x} c={} i={}",
            C(chars),
            C(ign)
        ),
        NsEvent::Flags { code, flags } => write!(l, "t=12 k={code:02x} f={flags:x}"),
        NsEvent::Mouse {
            kind,
            button,
            x,
            y,
            dx,
            dy,
            clicks,
            flags,
        } => write!(
            l,
            "t={kind} b={button} x={x} y={y} dx={dx} dy={dy} n={clicks} f={flags:x}"
        ),
        NsEvent::Scroll {
            x,
            y,
            dx,
            dy,
            precise,
            phase,
            flags,
        } => write!(
            l,
            "t=22 x={x} y={y} dx={dx} dy={dy} p={} ph={phase} f={flags:x}",
            precise as u8
        ),
        NsEvent::Magnify {
            x,
            y,
            m,
            phase,
            flags,
        } => write!(l, "t=30 x={x} y={y} m={m} ph={phase} f={flags:x}"),
        NsEvent::System {
            subtype,
            data1,
            flags,
        } => write!(l, "t=14 s={subtype} d={data1:x} f={flags:x}"),
    };
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_line() {
        let ev = NsEvent::Key {
            kind: 10,
            code: 0,
            flags: 0x100,
            chars: Chars::one(0x61),
            ign: Chars::one(0x61),
        };
        assert_eq!(encode(&ev).as_bytes(), b"t=10 k=00 f=100 c=61 i=61");
        let ev = NsEvent::Key {
            kind: 10,
            code: 0x27,
            flags: 0x100,
            chars: Chars::EMPTY,
            ign: Chars::one(0xb4),
        };
        assert_eq!(encode(&ev).as_bytes(), b"t=10 k=27 f=100 c=- i=b4");
    }
}
