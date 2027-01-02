//! T0 v0 records (docs/contracts.md). The shell and the host both write
//! through a [`Sink`]; the guest sends lines to the PL011, host runs collect
//! them. The shell is launch 1 and reports its checkpoints as `T0 DATA 1 1`
//! records whose payload is one ASCII state line, hex-encoded as the
//! contract requires for data.

use core::fmt::Write;

pub trait Sink {
    fn line(&mut self, s: &str);
}

/// A fixed line buffer: records are short and the kernel has no allocator
/// guarantees in every path that writes them.
pub struct Line {
    buf: [u8; 768],
    len: usize,
    overflow: bool,
}

impl Default for Line {
    fn default() -> Self {
        Line {
            buf: [0; 768],
            len: 0,
            overflow: false,
        }
    }
}

impl Line {
    pub fn as_str(&self) -> &str {
        // Only `write_str` fills the buffer, and it only copies whole `&str`s.
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
    pub fn overflowed(&self) -> bool {
        self.overflow
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > self.buf.len() {
            self.overflow = true;
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

pub fn emit(sink: &mut dyn Sink, args: core::fmt::Arguments<'_>) {
    let mut l = Line::default();
    if l.write_fmt(args).is_err() || l.overflowed() {
        sink.line("T0 PANIC record overflow");
        return;
    }
    sink.line(l.as_str());
}

/// `T0 DATA <launch> <fd> <hex payload>`.
pub fn data(sink: &mut dyn Sink, launch: u32, fd: u32, payload: &[u8]) {
    let mut l = Line::default();
    let _ = write!(l, "T0 DATA {launch} {fd} ");
    for b in payload {
        if write!(l, "{b:02x}").is_err() {
            sink.line("T0 PANIC record overflow");
            return;
        }
    }
    sink.line(l.as_str());
}

/// `T0 UNSUPPORTED <launch> <what>`; `what` must match `[0-9a-z_]{1,32}`.
pub fn unsupported(sink: &mut dyn Sink, launch: u32, what: &str) {
    let ok = !what.is_empty()
        && what.len() <= 32
        && what
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
    if ok {
        emit(sink, format_args!("T0 UNSUPPORTED {launch} {what}"));
    } else {
        sink.line("T0 PANIC bad unsupported name");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;

    #[derive(Default)]
    struct V(Vec<String>);
    impl Sink for V {
        fn line(&mut self, s: &str) {
            self.0.push(s.into());
        }
    }

    #[test]
    fn data_is_hex() {
        let mut v = V::default();
        data(&mut v, 1, 1, b"ck\n");
        assert_eq!(v.0, ["T0 DATA 1 1 636b0a"]);
    }

    #[test]
    fn unsupported_names_are_checked() {
        let mut v = V::default();
        unsupported(&mut v, 1, "shell_settings");
        unsupported(&mut v, 1, "Bad Name");
        assert_eq!(
            v.0,
            [
                "T0 UNSUPPORTED 1 shell_settings",
                "T0 PANIC bad unsupported name"
            ]
        );
    }

    #[test]
    fn overflow_panics_instead_of_truncating() {
        let mut v = V::default();
        data(&mut v, 1, 1, &[0u8; 400]);
        assert_eq!(v.0, ["T0 PANIC record overflow"]);
    }
}
