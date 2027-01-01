//! `getentropy(buf, size)`: at most 256 bytes from the kernel's random source.

use crate::errno::{EFAULT, EINVAL};
use crate::{unsup, Fail, Ret};

/// Largest request (interface fact: larger is `EINVAL`).
pub const MAX: usize = 256;

/// A hardware random source (on the guest: `RNDR`, FEAT_RNG).
pub trait Source {
    /// One 64-bit value, or `None` when the source reports failure for this read.
    fn next(&mut self) -> Option<u64>;
}

/// Consecutive failed reads before the source is declared broken.
pub const RETRIES: u32 = 16;

/// No source present (no FEAT_RNG and no other driver): every request is unsupported,
/// never filled with a predictable value.
pub struct Absent;
impl Source for Absent {
    fn next(&mut self) -> Option<u64> {
        None
    }
}

/// Fill `out[..size]`. `copy_out` stands for the user copy; a fault is `EFAULT`.
pub fn getentropy(
    src: &mut impl Source,
    present: bool,
    size: usize,
    mut copy_out: impl FnMut(&[u8]) -> Result<(), ()>,
) -> Ret<()> {
    if size > MAX {
        return Err(Fail::Errno(EINVAL));
    }
    if !present {
        return Err(unsup("entropy_source"));
    }
    let mut buf = [0u8; MAX];
    let mut at = 0;
    while at < size {
        let mut v = None;
        for _ in 0..RETRIES {
            v = src.next();
            if v.is_some() {
                break;
            }
        }
        let v = v.ok_or(Fail::Unsupported {
            what: "entropy_source_failed",
            errno: crate::errno::EIO,
        })?;
        let n = (size - at).min(8);
        buf[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
        at += n;
    }
    copy_out(&buf[..size]).map_err(|_| Fail::Errno(EFAULT))
}
