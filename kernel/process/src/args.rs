//! argv and environment strings handed to a new image.

use crate::errno::{Errno, Error, Result};

/// Darwin `ARG_MAX` for macOS (1 MiB, `bsd/sys/syslimits.h`): argument and environment
/// strings larger than this are E2BIG.
pub const ARG_MAX: usize = 1024 * 1024;
/// Bytes of strings (with their NULs) one process can hold here. Between this and
/// `ARG_MAX` the call is `Unsupported("args_capacity")`, never E2BIG.
pub const ARGS_CAP: usize = 1024;

/// argv then envp, each string NUL-terminated, packed.
#[derive(Clone)]
pub struct Args {
    buf: [u8; ARGS_CAP],
    len: usize,
    argc: usize,
    envc: usize,
}

impl Args {
    pub const EMPTY: Args = Args {
        buf: [0; ARGS_CAP],
        len: 0,
        argc: 0,
        envc: 0,
    };

    /// Copies `argv` and `envp`. A string holding a NUL is EINVAL (it could not have come
    /// from a C string array).
    pub fn new(argv: &[&[u8]], envp: &[&[u8]]) -> Result<Args> {
        let mut total = 0usize;
        for s in argv.iter().chain(envp.iter()) {
            if s.contains(&0) {
                return Err(Errno::EINVAL.into());
            }
            total = total.saturating_add(s.len() + 1);
        }
        if total > ARG_MAX {
            return Err(Errno::E2BIG.into());
        }
        if total > ARGS_CAP {
            return Err(Error::Unsupported("args_capacity"));
        }
        let mut a = Args::EMPTY;
        for s in argv.iter().chain(envp.iter()) {
            a.buf[a.len..a.len + s.len()].copy_from_slice(s);
            a.len += s.len() + 1;
        }
        a.argc = argv.len();
        a.envc = envp.len();
        Ok(a)
    }

    pub fn argc(&self) -> usize {
        self.argc
    }
    pub fn envc(&self) -> usize {
        self.envc
    }
    /// Bytes of all strings with their NULs.
    pub fn size(&self) -> usize {
        self.len
    }
    fn nth(&self, n: usize) -> Option<&[u8]> {
        let mut at = 0;
        for i in 0..self.argc + self.envc {
            let end = at + self.buf[at..self.len].iter().position(|b| *b == 0)?;
            if i == n {
                return Some(&self.buf[at..end]);
            }
            at = end + 1;
        }
        None
    }
    pub fn arg(&self, i: usize) -> Option<&[u8]> {
        if i < self.argc {
            self.nth(i)
        } else {
            None
        }
    }
    pub fn env(&self, i: usize) -> Option<&[u8]> {
        if i < self.envc {
            self.nth(self.argc + i)
        } else {
            None
        }
    }
    /// `getenv`-style lookup of `NAME=` in the environment.
    pub fn getenv(&self, name: &[u8]) -> Option<&[u8]> {
        (0..self.envc).filter_map(|i| self.env(i)).find_map(|e| {
            (e.len() > name.len() && e.starts_with(name) && e[name.len()] == b'=')
                .then(|| &e[name.len() + 1..])
        })
    }
}
