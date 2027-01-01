//! Bounds-checked little-endian reads. Input bytes are never cast to host structs.

use crate::Error;

pub(crate) fn u16_at(b: &[u8], off: usize, what: &'static str) -> Result<u16, Error> {
    let s = slice(b, off, 2, what)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

pub(crate) fn u32_at(b: &[u8], off: usize, what: &'static str) -> Result<u32, Error> {
    let s = slice(b, off, 4, what)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(crate) fn u64_at(b: &[u8], off: usize, what: &'static str) -> Result<u64, Error> {
    let s = slice(b, off, 8, what)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Ok(u64::from_le_bytes(a))
}

/// `b[off..off+len]`, with the addition checked.
pub(crate) fn slice<'a>(
    b: &'a [u8],
    off: usize,
    len: usize,
    what: &'static str,
) -> Result<&'a [u8], Error> {
    let end = off.checked_add(len).ok_or(Error::Truncated { what })?;
    b.get(off..end).ok_or(Error::Truncated { what })
}

/// Same for 64-bit offsets taken from the file.
pub(crate) fn range<'a>(
    b: &'a [u8],
    off: u64,
    len: u64,
    what: &'static str,
) -> Result<&'a [u8], Error> {
    let off = usize::try_from(off).map_err(|_| Error::Truncated { what })?;
    let len = usize::try_from(len).map_err(|_| Error::Truncated { what })?;
    slice(b, off, len, what)
}

/// NUL-terminated name starting at `off`, at most `max` bytes, UTF-8 not required
/// (names are kept as bytes and printed with escapes).
pub(crate) fn cstr<'a>(
    b: &'a [u8],
    off: usize,
    max: usize,
    what: &'static str,
) -> Result<&'a [u8], Error> {
    let rest = b.get(off..).ok_or(Error::Truncated { what })?;
    let lim = rest.len().min(max + 1);
    match rest[..lim].iter().position(|&c| c == 0) {
        Some(n) => Ok(&rest[..n]),
        None if rest.len() > max => Err(Error::TooMany { what }),
        None => Err(Error::Truncated { what }),
    }
}

/// Stream cursor for opcode streams and the export trie.
pub(crate) struct Cursor<'a> {
    pub b: &'a [u8],
    pub pos: usize,
    pub what: &'static str,
}

impl<'a> Cursor<'a> {
    pub fn new(b: &'a [u8], pos: usize, what: &'static str) -> Self {
        Cursor { b, pos, what }
    }

    pub fn done(&self) -> bool {
        self.pos >= self.b.len()
    }

    pub fn byte(&mut self) -> Result<u8, Error> {
        let v = *self
            .b
            .get(self.pos)
            .ok_or(Error::Truncated { what: self.what })?;
        self.pos += 1;
        Ok(v)
    }

    pub fn uleb(&mut self) -> Result<u64, Error> {
        let mut v: u64 = 0;
        let mut shift = 0u32;
        loop {
            let c = self.byte()?;
            let bits = u64::from(c & 0x7f);
            if shift >= 64 || (shift == 63 && bits > 1) {
                return Err(Error::Leb {
                    what: self.what,
                    at: self.pos - 1,
                });
            }
            v |= bits << shift;
            shift += 7;
            if c & 0x80 == 0 {
                return Ok(v);
            }
        }
    }

    pub fn sleb(&mut self) -> Result<i64, Error> {
        let mut v: i64 = 0;
        let mut shift = 0u32;
        loop {
            let c = self.byte()?;
            if shift >= 64 {
                return Err(Error::Leb {
                    what: self.what,
                    at: self.pos - 1,
                });
            }
            v |= i64::from(c & 0x7f) << shift;
            shift += 7;
            if c & 0x80 == 0 {
                if shift < 64 && c & 0x40 != 0 {
                    v |= -1i64 << shift;
                }
                return Ok(v);
            }
        }
    }

    pub fn cstr(&mut self, max: usize) -> Result<&'a [u8], Error> {
        let s = cstr(self.b, self.pos, max, self.what)?;
        self.pos += s.len() + 1;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb128() {
        let mut c = Cursor::new(&[0xe5, 0x8e, 0x26, 0x7f, 0x80, 0x7f], 0, "t");
        assert_eq!(c.uleb().unwrap(), 624485);
        assert_eq!(c.sleb().unwrap(), -1);
        assert_eq!(c.sleb().unwrap(), -128);
        assert!(c.done());
        let mut over = Cursor::new(&[0xff; 11], 0, "t");
        assert!(matches!(over.uleb(), Err(Error::Leb { .. })));
        let mut max = Cursor::new(
            &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
            0,
            "t",
        );
        assert_eq!(max.uleb().unwrap(), u64::MAX);
        let mut big = Cursor::new(
            &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02],
            0,
            "t",
        );
        assert!(big.uleb().is_err());
    }
}
