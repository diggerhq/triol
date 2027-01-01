//! Darwin arm64 user layouts, encoded field by field in little-endian bytes (contract:
//! never cast input bytes to a host struct). Offsets are the LP64 `user64_*` / arm64
//! `_STRUCT_*` layouts from the public headers; `tests/layout.rs` pins every offset.

/// `struct __sigaction` (what libc passes to syscall 46): handler, trampoline, mask, flags.
pub const NSA_SIZE: usize = 24;
/// `struct sigaction` (the old action written back): handler, mask, flags.
pub const OSA_SIZE: usize = 16;
/// `stack_t`: ss_sp, ss_size, ss_flags (+4 pad).
pub const STACK_SIZE: usize = 24;
/// `siginfo_t`: signo, errno, code, pid, uid, status, addr, value, band, pad[7].
pub const SIGINFO_SIZE: usize = 104;
pub const SI_ADDR: usize = 24;
/// `struct __darwin_ucontext`: onstack, sigmask, stack, link, mcsize, mcontext.
pub const UCONTEXT_SIZE: usize = 56;
pub const UC_ONSTACK: usize = 0;
pub const UC_SIGMASK: usize = 4;
pub const UC_STACK: usize = 8;
pub const UC_LINK: usize = 32;
pub const UC_MCSIZE: usize = 40;
pub const UC_MCONTEXT: usize = 48;
/// `struct __darwin_mcontext64` (arm64): exception state (16), thread state (272),
/// NEON state (528).
pub const MCONTEXT_SIZE: usize = 816;
pub const MC_FAR: usize = 0;
pub const MC_ESR: usize = 8;
pub const MC_EXCEPTION: usize = 12;
pub const MC_X0: usize = 16;
pub const MC_FP: usize = MC_X0 + 29 * 8;
pub const MC_LR: usize = MC_FP + 8;
pub const MC_SP: usize = MC_LR + 8;
pub const MC_PC: usize = MC_SP + 8;
pub const MC_CPSR: usize = MC_PC + 8;
pub const MC_NEON: usize = 288;
/// `struct itimerval` (two user64 timevals of 16 bytes).
pub const ITIMERVAL_SIZE: usize = 32;

/// The frame sendsig pushes: siginfo, then ucontext, then mcontext. 16-byte multiple.
pub const FRAME_SIZE: usize = SIGINFO_SIZE + UCONTEXT_SIZE + MCONTEXT_SIZE;
pub const FRAME_UCONTEXT: usize = SIGINFO_SIZE;
pub const FRAME_MCONTEXT: usize = SIGINFO_SIZE + UCONTEXT_SIZE;
const _: () = assert!(FRAME_SIZE % 16 == 0 && FRAME_MCONTEXT % 16 == 0);
const _: () = assert!(MC_CPSR + 8 == MC_NEON && MC_NEON + 528 == MCONTEXT_SIZE);

pub fn put32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn put64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}
pub fn get32(b: &[u8], off: usize) -> u32 {
    let mut w = [0; 4];
    w.copy_from_slice(&b[off..off + 4]);
    u32::from_le_bytes(w)
}
pub fn get64(b: &[u8], off: usize) -> u64 {
    let mut w = [0; 8];
    w.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(w)
}

/// A new action as libc hands it to the kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Action {
    pub handler: u64,
    pub tramp: u64,
    pub mask: u32,
    pub flags: u32,
}

impl Action {
    pub fn decode(b: &[u8; NSA_SIZE]) -> Self {
        Self {
            handler: get64(b, 0),
            tramp: get64(b, 8),
            mask: get32(b, 16),
            flags: get32(b, 20),
        }
    }
    pub fn encode_nsa(&self) -> [u8; NSA_SIZE] {
        let mut b = [0; NSA_SIZE];
        put64(&mut b, 0, self.handler);
        put64(&mut b, 8, self.tramp);
        put32(&mut b, 16, self.mask);
        put32(&mut b, 20, self.flags);
        b
    }
    /// The old action as `struct sigaction` (no trampoline).
    pub fn encode_osa(&self) -> [u8; OSA_SIZE] {
        let mut b = [0; OSA_SIZE];
        put64(&mut b, 0, self.handler);
        put32(&mut b, 8, self.mask);
        put32(&mut b, 12, self.flags);
        b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stack {
    pub sp: u64,
    pub size: u64,
    pub flags: u32,
}

impl Stack {
    pub fn decode(b: &[u8]) -> Self {
        Self {
            sp: get64(b, 0),
            size: get64(b, 8),
            flags: get32(b, 16),
        }
    }
    pub fn encode(&self) -> [u8; STACK_SIZE] {
        let mut b = [0; STACK_SIZE];
        put64(&mut b, 0, self.sp);
        put64(&mut b, 8, self.size);
        put32(&mut b, 16, self.flags);
        b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SigInfo {
    pub signo: u32,
    pub errno: i32,
    pub code: i32,
    pub pid: i32,
    pub uid: u32,
    pub status: i32,
    pub addr: u64,
}

impl SigInfo {
    pub fn encode(&self) -> [u8; SIGINFO_SIZE] {
        let mut b = [0; SIGINFO_SIZE];
        put32(&mut b, 0, self.signo);
        put32(&mut b, 4, self.errno as u32);
        put32(&mut b, 8, self.code as u32);
        put32(&mut b, 12, self.pid as u32);
        put32(&mut b, 16, self.uid);
        put32(&mut b, 20, self.status as u32);
        put64(&mut b, SI_ADDR, self.addr);
        b
    }
}

/// One timeval of an itimerval, in microseconds; `None` when malformed.
pub fn timeval_us(b: &[u8]) -> Option<u64> {
    let sec = get64(b, 0) as i64;
    let usec = get32(b, 8) as i32;
    if sec < 0 || !(0..1_000_000).contains(&usec) || sec > (u64::MAX / 2_000_000) as i64 {
        return None;
    }
    Some(sec as u64 * 1_000_000 + usec as u64)
}

pub fn put_timeval(b: &mut [u8], us: u64) {
    put64(b, 0, us / 1_000_000);
    put32(b, 8, (us % 1_000_000) as u32);
}
