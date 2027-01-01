//! `getentropy(buf, size)`: at most 256 bytes from the kernel's random source.

use crate::errno::{EFAULT, EINVAL};
use crate::{unsup, Fail, Ret};

/// Largest request (interface fact: larger is `EINVAL`).
pub const MAX: usize = 256;

/// An entropy source (on the guest: `RNDR`, FEAT_RNG).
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

#[cfg(all(feature = "test-seed", not(debug_assertions)))]
compile_error!("test-seed requires debug assertions");

/// Predictable K10-1 guest fixture. Keep one cursor per launch across BSD 500 calls.
/// Never use this for a stack guard or as a fallback for missing hardware.
#[cfg(feature = "test-seed")]
#[derive(Default)]
pub struct TestSeed(u64);

#[cfg(feature = "test-seed")]
impl Source for TestSeed {
    #[inline(never)]
    fn next(&mut self) -> Option<u64> {
        // RFC 8439 §2.3.2 key, counter and nonce in getentropy's little-endian order.
        const STATE: [u64; 6] = [
            0x0706_0504_0302_0100,
            0x0f0e_0d0c_0b0a_0908,
            0x1716_1514_1312_1110,
            0x1f1e_1d1c_1b1a_1918,
            0x0900_0000_0000_0001,
            0x0000_0000_4a00_0000,
        ];
        let index = self.0;
        self.0 = index.checked_add(1)?;
        if index < STATE.len() as u64 {
            return Some(STATE[index as usize]);
        }
        // Subsequent reseeds follow runtime/arc4random/ref.py's SplitMix64(index).
        let mut z = index.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Some(z ^ (z >> 31))
    }
}
