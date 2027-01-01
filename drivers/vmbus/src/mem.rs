//! Memory shared with the hypervisor and the platform interface the driver runs on.
//!
//! Unsafe rationale: a `Region` is a raw window onto guest-physical memory that the host
//! (or the host model) also reads and writes. The driver never forms Rust references into
//! it; every access is a bounds-checked volatile load or store, so a concurrent writer can
//! change values between reads but cannot cause undefined behaviour in safe callers. The
//! driver runs on one vCPU with interrupts masked, so there is no driver-side concurrency.
//! Ordering against the other side uses `fence` (a `dmb ish` on Arm64).

use core::ptr;
use core::sync::atomic::{fence, Ordering};

/// A page-aligned, physically and virtually contiguous window of shared memory.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    gpa: u64,
    ptr: *mut u8,
    len: usize,
}

impl Region {
    /// # Safety
    /// `ptr..ptr+len` must be valid for volatile reads and writes for as long as any copy of
    /// the region is used, `gpa` must be the guest-physical address of `ptr`, both must be
    /// 4 KiB aligned, and `len` a non-zero multiple of 4 KiB.
    pub const unsafe fn new(gpa: u64, ptr: *mut u8, len: usize) -> Self {
        Region { gpa, ptr, len }
    }
    pub fn gpa(&self) -> u64 {
        self.gpa
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn pages(&self) -> usize {
        self.len / crate::abi::PAGE
    }
    /// Sub-window starting at byte `off` (page aligned) of `len` bytes.
    pub fn slice(&self, off: usize, len: usize) -> Region {
        assert!(off % crate::abi::PAGE == 0 && len % crate::abi::PAGE == 0);
        assert!(off.checked_add(len).is_some_and(|e| e <= self.len));
        // In bounds by the assertion above; same aliasing contract as `self`.
        Region {
            gpa: self.gpa + off as u64,
            ptr: unsafe { self.ptr.add(off) },
            len,
        }
    }

    fn check(&self, off: usize, n: usize) {
        assert!(
            off.checked_add(n).is_some_and(|e| e <= self.len),
            "region access out of bounds"
        );
    }
    pub fn read_u8(&self, off: usize) -> u8 {
        self.check(off, 1);
        unsafe { ptr::read_volatile(self.ptr.add(off)) }
    }
    pub fn write_u8(&self, off: usize, v: u8) {
        self.check(off, 1);
        unsafe { ptr::write_volatile(self.ptr.add(off), v) }
    }
    pub fn read_u32(&self, off: usize) -> u32 {
        self.check(off, 4);
        assert!(off % 4 == 0);
        unsafe { u32::from_le(ptr::read_volatile(self.ptr.add(off) as *const u32)) }
    }
    pub fn write_u32(&self, off: usize, v: u32) {
        self.check(off, 4);
        assert!(off % 4 == 0);
        unsafe { ptr::write_volatile(self.ptr.add(off) as *mut u32, v.to_le()) }
    }
    pub fn read_u64(&self, off: usize) -> u64 {
        self.check(off, 8);
        assert!(off % 8 == 0);
        unsafe { u64::from_le(ptr::read_volatile(self.ptr.add(off) as *const u64)) }
    }
    pub fn write_u64(&self, off: usize, v: u64) {
        self.check(off, 8);
        assert!(off % 8 == 0);
        unsafe { ptr::write_volatile(self.ptr.add(off) as *mut u64, v.to_le()) }
    }
    pub fn read_bytes(&self, off: usize, out: &mut [u8]) {
        self.check(off, out.len());
        for (i, b) in out.iter_mut().enumerate() {
            *b = unsafe { ptr::read_volatile(self.ptr.add(off + i)) };
        }
    }
    pub fn write_bytes(&self, off: usize, src: &[u8]) {
        self.check(off, src.len());
        for (i, b) in src.iter().enumerate() {
            unsafe { ptr::write_volatile(self.ptr.add(off + i), *b) };
        }
    }
    pub fn zero(&self) {
        for i in 0..self.len {
            unsafe { ptr::write_volatile(self.ptr.add(i), 0) };
        }
    }
}

/// Full barrier between shared-memory accesses and the other side.
pub fn barrier() {
    fence(Ordering::SeqCst);
}

/// What the driver needs from the kernel (or from a test model).
pub trait Platform {
    /// Issue `hvc #0` with x0..x7 as given; return x0..x7 afterwards (SMCCC 1.2 register
    /// convention; unused registers are zero on entry and ignored on exit).
    fn hvc(&mut self, x: [u64; 8]) -> [u64; 8];
    /// Allocate `pages` zeroed, contiguous, page-aligned pages the host may access.
    fn alloc(&mut self, pages: usize) -> Option<Region>;
    /// Called once per iteration of every bounded poll loop.
    fn relax(&mut self) {
        core::hint::spin_loop();
    }
}

/// Little-endian helpers over a message buffer.
pub fn get_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
pub fn get_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
pub fn get_u64(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}
pub fn put_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
pub fn put_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn put_u64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}
