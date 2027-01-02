//! OSSerializeBinary: a bounded writer for property values and a bounded, total reader.
//!
//! Format (facts from `OSSerializeBinary.h/.cpp`): a four-byte signature `d3 00 00 00`,
//! then 32-bit little-endian keys. A key is `type | length | end`, where `end` marks the
//! last object of the enclosing collection (and the top-level object). Payloads follow
//! their key, padded to four bytes: a number is always eight bytes with `length` = its
//! width in bits; a symbol carries its NUL and counts it; a string does not; data is
//! raw; a boolean has no payload and `length` 1 for true. A dictionary's `length` is its
//! entry count, keys and values alternating.
use crate::wire::*;

/// A property value the Tirol registry can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// OSData (CFData).
    Data(&'static [u8]),
    /// OSString (CFString), without a terminator.
    Str(&'static str),
    /// OSNumber with its width in bits (8, 16, 32 or 64).
    Num { bits: u8, v: u64 },
    /// OSBoolean (CFBoolean).
    Bool(bool),
}

/// Writes one serialized object into a caller buffer; `None` when it does not fit.
pub struct Writer<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> Writer<'a> {
    pub fn new(buf: &'a mut [u8]) -> Option<Self> {
        let mut w = Writer { buf, len: 0 };
        w.put(&OSS_SIGNATURE)?;
        Some(w)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn put(&mut self, b: &[u8]) -> Option<()> {
        let padded = b.len().checked_add(3)? & !3;
        let end = self.len.checked_add(padded)?;
        let dst = self.buf.get_mut(self.len..end)?;
        dst[..b.len()].copy_from_slice(b);
        dst[b.len()..].fill(0);
        self.len = end;
        Some(())
    }

    /// One key with an optional payload. `len` must fit the 24-bit length field.
    pub fn key(&mut self, ty: u32, len: usize, end: bool, payload: &[u8]) -> Option<()> {
        if len > OSS_DATA_MASK as usize {
            return None;
        }
        let k = ty | len as u32 | if end { OSS_END } else { 0 };
        self.put(&k.to_le_bytes())?;
        if !payload.is_empty() {
            self.put(payload)?;
        }
        Some(())
    }

    /// A symbol (dictionary key): the bytes plus a NUL, length counting the NUL.
    pub fn symbol(&mut self, s: &[u8], end: bool) -> Option<()> {
        let n = s.len().checked_add(1)?;
        if n > OSS_DATA_MASK as usize {
            return None;
        }
        let k = OSS_SYMBOL | n as u32 | if end { OSS_END } else { 0 };
        self.put(&k.to_le_bytes())?;
        let padded = n.checked_add(3)? & !3;
        let at = self.len;
        let dst = self.buf.get_mut(at..at.checked_add(padded)?)?;
        dst[..s.len()].copy_from_slice(s);
        dst[s.len()..].fill(0);
        self.len += padded;
        Some(())
    }

    pub fn value(&mut self, v: &Value, end: bool) -> Option<()> {
        match *v {
            Value::Data(d) => self.key(OSS_DATA, d.len(), end, d),
            Value::Str(s) => self.key(OSS_STRING, s.len(), end, s.as_bytes()),
            Value::Num { bits, v } => self.key(OSS_NUMBER, bits as usize, end, &v.to_le_bytes()),
            Value::Bool(b) => self.key(OSS_BOOLEAN, b as usize, end, &[]),
        }
    }

    pub fn finish(self) -> usize {
        self.len
    }
}

/// One object as read from the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item<'a> {
    /// `OSS_*` type bits.
    pub ty: u32,
    /// The 24-bit length field.
    pub len: u32,
    pub end: bool,
    /// The payload (without padding); empty for collections and booleans.
    pub bytes: &'a [u8],
}

impl<'a> Item<'a> {
    /// Text of a string or symbol, without a symbol's NUL.
    pub fn text(&self) -> Option<&'a [u8]> {
        match self.ty {
            OSS_STRING => Some(self.bytes),
            OSS_SYMBOL => self.bytes.strip_suffix(&[0]),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<u64> {
        if self.ty != OSS_NUMBER || self.bytes.len() != 8 {
            return None;
        }
        let mut b = [0u8; 8];
        b.copy_from_slice(self.bytes);
        Some(u64::from_le_bytes(b))
    }
}

/// Why a stream was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadErr {
    /// Not a binary serialization, truncated or inconsistent: `kIOReturnBadArgument`.
    Malformed,
    /// A well-formed feature this reader does not take: indexed signature, object
    /// references, sets or floating-point numbers.
    Unsupported(&'static str),
}

/// Sequential reader; every read is bounds-checked, nothing is cast.
pub struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Result<Self, ReadErr> {
        match b.first() {
            Some(&OSS_INDEXED_SIGNATURE) => return Err(ReadErr::Unsupported("iokit_oss_indexed")),
            _ if b.len() >= 4 && b[..4] == OSS_SIGNATURE => {}
            _ => return Err(ReadErr::Malformed),
        }
        Ok(Reader { b, pos: 4 })
    }

    pub fn at_end(&self) -> bool {
        self.pos == self.b.len()
    }

    pub fn item(&mut self) -> Result<Item<'a>, ReadErr> {
        let k = self
            .b
            .get(self.pos..self.pos + 4)
            .ok_or(ReadErr::Malformed)?;
        let key = u32::from_le_bytes([k[0], k[1], k[2], k[3]]);
        self.pos += 4;
        let ty = key & OSS_TYPE_MASK;
        let len = key & OSS_DATA_MASK;
        let end = key & OSS_END != 0;
        let payload = match ty {
            OSS_DICTIONARY | OSS_ARRAY | OSS_BOOLEAN => 0,
            OSS_NUMBER => match len {
                8 | 16 | 32 | 64 => 8,
                31 | 63 => return Err(ReadErr::Unsupported("iokit_oss_float")),
                _ => return Err(ReadErr::Malformed),
            },
            OSS_SYMBOL => {
                if len == 0 {
                    return Err(ReadErr::Malformed);
                }
                len as usize
            }
            OSS_STRING | OSS_DATA => len as usize,
            OSS_SET => return Err(ReadErr::Unsupported("iokit_oss_set")),
            OSS_OBJECT => return Err(ReadErr::Unsupported("iokit_oss_ref")),
            _ => return Err(ReadErr::Malformed),
        };
        let padded = (payload + 3) & !3;
        let end_at = self.pos.checked_add(padded).ok_or(ReadErr::Malformed)?;
        if end_at > self.b.len() {
            return Err(ReadErr::Malformed);
        }
        let bytes = &self.b[self.pos..self.pos + payload];
        if ty == OSS_SYMBOL && bytes.last() != Some(&0) {
            return Err(ReadErr::Malformed);
        }
        self.pos = end_at;
        Ok(Item {
            ty,
            len,
            end,
            bytes,
        })
    }
}

/// Serialize one value as a whole stream (what `get_property_bin` returns).
pub fn serialize_value(v: &Value, out: &mut [u8]) -> Option<usize> {
    let mut w = Writer::new(out)?;
    w.value(v, true)?;
    Some(w.finish())
}
