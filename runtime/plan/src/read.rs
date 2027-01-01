//! Bounded little-endian readers. Input bytes are never cast to host structs.

use crate::Malformed;

pub type R<T> = Result<T, Malformed>;

pub fn slice<'a>(b: &'a [u8], off: u64, len: u64, what: &'static str) -> R<&'a [u8]> {
    let end = off.checked_add(len).ok_or(Malformed { what, at: off })?;
    if end > b.len() as u64 {
        return Err(Malformed { what, at: off });
    }
    Ok(&b[off as usize..end as usize])
}

pub fn u16_at(b: &[u8], off: u64, what: &'static str) -> R<u16> {
    let s = slice(b, off, 2, what)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

pub fn u32_at(b: &[u8], off: u64, what: &'static str) -> R<u32> {
    let s = slice(b, off, 4, what)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn u64_at(b: &[u8], off: u64, what: &'static str) -> R<u64> {
    let s = slice(b, off, 8, what)?;
    let mut w = [0u8; 8];
    w.copy_from_slice(s);
    Ok(u64::from_le_bytes(w))
}

/// NUL-terminated UTF-8 string starting at `off`, not extending past `limit` (exclusive).
pub fn cstr<'a>(b: &'a [u8], off: u64, limit: u64, what: &'static str) -> R<&'a str> {
    let limit = limit.min(b.len() as u64);
    if off >= limit {
        return Err(Malformed { what, at: off });
    }
    let s = &b[off as usize..limit as usize];
    let n = s
        .iter()
        .position(|&c| c == 0)
        .ok_or(Malformed { what, at: off })?;
    core::str::from_utf8(&s[..n]).map_err(|_| Malformed { what, at: off })
}

/// Fixed 16-byte name field (NUL padded).
pub fn name16(b: &[u8], off: u64, what: &'static str) -> R<[u8; 16]> {
    let s = slice(b, off, 16, what)?;
    let mut n = [0u8; 16];
    n.copy_from_slice(s);
    Ok(n)
}

pub fn uleb(b: &[u8], pos: &mut usize, what: &'static str) -> R<u64> {
    let start = *pos;
    let mut v: u64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *b.get(*pos).ok_or(Malformed {
            what,
            at: start as u64,
        })?;
        *pos += 1;
        let bits = (byte & 0x7f) as u64;
        if shift >= 64 || (shift == 63 && bits > 1) {
            return Err(Malformed {
                what,
                at: start as u64,
            });
        }
        v |= bits << shift;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
        shift += 7;
    }
}

pub fn sleb(b: &[u8], pos: &mut usize, what: &'static str) -> R<i64> {
    let start = *pos;
    let mut v: i64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *b.get(*pos).ok_or(Malformed {
            what,
            at: start as u64,
        })?;
        *pos += 1;
        if shift >= 64 {
            return Err(Malformed {
                what,
                at: start as u64,
            });
        }
        v |= ((byte & 0x7f) as i64) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && byte & 0x40 != 0 {
                v |= -1i64 << shift;
            }
            return Ok(v);
        }
    }
}

/// Inline C string inside an opcode stream.
pub fn stream_cstr<'a>(b: &'a [u8], pos: &mut usize, what: &'static str) -> R<&'a str> {
    let start = *pos;
    let rest = b.get(start..).ok_or(Malformed {
        what,
        at: start as u64,
    })?;
    let n = rest.iter().position(|&c| c == 0).ok_or(Malformed {
        what,
        at: start as u64,
    })?;
    *pos = start + n + 1;
    core::str::from_utf8(&rest[..n]).map_err(|_| Malformed {
        what,
        at: start as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb_roundtrip_and_limits() {
        let mut p = 0;
        assert_eq!(uleb(&[0xe5, 0x8e, 0x26], &mut p, "t").unwrap(), 624485);
        assert_eq!(p, 3);
        p = 0;
        assert_eq!(sleb(&[0xc0, 0xbb, 0x78], &mut p, "t").unwrap(), -123456);
        // truncated
        p = 0;
        assert!(uleb(&[0x80, 0x80], &mut p, "t").is_err());
        // 11-byte overflow
        p = 0;
        assert!(uleb(&[0xff; 11], &mut p, "t").is_err());
        // exactly u64::MAX is accepted
        p = 0;
        let max = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
        assert_eq!(uleb(&max, &mut p, "t").unwrap(), u64::MAX);
        p = 0;
        let over = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02];
        assert!(uleb(&over, &mut p, "t").is_err());
    }

    #[test]
    fn slices_are_checked() {
        assert!(slice(&[0; 4], 2, 4, "t").is_err());
        assert!(slice(&[0; 4], u64::MAX, 2, "t").is_err());
        assert!(cstr(b"abc", 0, 3, "t").is_err());
        assert_eq!(cstr(b"ab\0c", 0, 4, "t").unwrap(), "ab");
    }
}
