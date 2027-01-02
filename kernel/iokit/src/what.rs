//! `T0 UNSUPPORTED` labels: `[0-9a-z_]{1,32}` (contracts v0 addendum), built without
//! allocation.

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct What {
    buf: [u8; 32],
    len: u8,
}

impl What {
    /// A fixed label. Callers pass literals that already satisfy the pattern.
    pub fn new(s: &str) -> Self {
        let mut w = What {
            buf: [0; 32],
            len: 0,
        };
        w.push(s.as_bytes());
        w
    }

    /// `prefix` followed by the decimal `n`.
    pub fn num(prefix: &str, n: u64) -> Self {
        let mut w = What::new(prefix);
        let mut d = [0u8; 20];
        let mut i = d.len();
        let mut v = n;
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        w.push(&d[i..]);
        w
    }

    /// Appends `s`, mapping anything outside `[0-9a-z_]` to `_` and truncating at 32.
    pub fn with(mut self, s: &str) -> Self {
        for &c in s.as_bytes() {
            let c = c.to_ascii_lowercase();
            let ok = c.is_ascii_digit() || c.is_ascii_lowercase() || c == b'_';
            self.push(&[if ok { c } else { b'_' }]);
        }
        self
    }

    fn push(&mut self, b: &[u8]) {
        for &c in b {
            if (self.len as usize) < self.buf.len() {
                self.buf[self.len as usize] = c;
                self.len += 1;
            }
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("iokit")
    }

    /// True when the label matches `[0-9a-z_]{1,32}`.
    pub fn valid(&self) -> bool {
        self.len > 0
            && self.buf[..self.len as usize]
                .iter()
                .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || *c == b'_')
    }
}

impl core::fmt::Debug for What {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl core::fmt::Display for What {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}
