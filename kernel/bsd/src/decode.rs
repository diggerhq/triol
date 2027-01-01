//! Trap decoding, kept apart from syscall logic: ESR_EL1 and the saved frame in, a typed
//! [`Request`] out. Nothing here touches task state, memory or output.
use crate::frame::TrapFrame;
use crate::nr;

/// ESR_EL1 exception class for SVC executed in AArch64 state (Arm ARM, ESR_ELx.EC = 0b010101).
pub const EC_SVC64: u8 = 0x15;
/// The only SVC immediate v0 accepts (A02 `syn.svc_imm`).
pub const SVC_IMM: u16 = 0x80;

/// What one synchronous exception is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trap {
    Svc(Request),
    /// Not an AArch64 SVC (faults, undefined instructions...). Not B02's business.
    Other {
        ec: u8,
    },
}

/// A decoded BSD request. Arguments are read as the C prototypes declare them:
/// `int` arguments use the low 32 bits of their register, as XNU's argument structs do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// `void exit(int rval)`, x16 = 1.
    Exit {
        rval: i32,
    },
    /// `user_ssize_t write(int fd, user_addr_t cbuf, user_size_t nbyte)`, x16 = 4.
    Write {
        fd: i32,
        buf: u64,
        len: u64,
    },
    /// `int getpid(void)`, x16 = 20.
    Getpid,
    Unsupported(Unsupported),
}

/// Why a request is not served. Each has a stable T0 name ([`crate::serial`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsupported {
    /// BSD class, not implemented. Holds the whole x16: v0 decodes strictly (no 16-bit
    /// truncation), so 0x10004 is `Bsd(65540)`, not write. x16 = 0 (indirect) is `Bsd(0)`.
    Bsd(u64),
    /// Mach trap: x16 is a sign-extended negative 32-bit number; holds its magnitude.
    Mach(u32),
    /// x16 == 0x80000000, zero- or sign-extended (XNU tests this before the Mach range).
    Machdep,
    /// `svc #imm` with imm != 0x80.
    SvcImm(u16),
    /// write would exceed the output sink's fixed budget (reported, never truncated).
    OutputLimit,
}

/// Decode one synchronous exception. Pure function of its inputs.
pub fn decode(esr: u64, f: &TrapFrame) -> Trap {
    let ec = ((esr >> 26) & 0x3f) as u8;
    if ec != EC_SVC64 {
        return Trap::Other { ec };
    }
    let imm = (esr & 0xffff) as u16;
    if imm != SVC_IMM {
        return Trap::Svc(Request::Unsupported(Unsupported::SvcImm(imm)));
    }
    Trap::Svc(select(f))
}

fn select(f: &TrapFrame) -> Request {
    let x16 = f.x(16);
    let as_i64 = x16 as i64;
    if as_i64 == i64::from(i32::MIN) {
        return Request::Unsupported(Unsupported::Machdep);
    }
    if (i64::from(i32::MIN)..0).contains(&as_i64) {
        return Request::Unsupported(Unsupported::Mach(as_i64.unsigned_abs() as u32));
    }
    match x16 {
        nr::EXIT => Request::Exit {
            rval: f.x(0) as u32 as i32,
        },
        nr::WRITE => Request::Write {
            fd: f.x(0) as u32 as i32,
            buf: f.x(1),
            len: f.x(2),
        },
        nr::GETPID => Request::Getpid,
        nr::MACHDEP => Request::Unsupported(Unsupported::Machdep),
        other => Request::Unsupported(Unsupported::Bsd(other)),
    }
}
