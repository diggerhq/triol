//! Mach-O packed versions: `xxxx.yy.zz` as 16.8.8 bits in a u32.

use core::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Hash)]
pub struct Version(pub u32);

impl Version {
    pub const fn new(major: u16, minor: u8, patch: u8) -> Self {
        Version(((major as u32) << 16) | ((minor as u32) << 8) | patch as u32)
    }

    /// Parses `a`, `a.b` or `a.b.c` (a <= 65535, b and c <= 255). Anything else is `None`.
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = [0u32; 3];
        let mut n = 0;
        for p in s.split('.') {
            if n == 3 || p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            parts[n] = p.parse().ok()?;
            n += 1;
        }
        if n == 0 || parts[0] > 0xffff || parts[1] > 0xff || parts[2] > 0xff {
            return None;
        }
        Some(Version((parts[0] << 16) | (parts[1] << 8) | parts[2]))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}.{}",
            self.0 >> 16,
            (self.0 >> 8) & 0xff,
            self.0 & 0xff
        )
    }
}
