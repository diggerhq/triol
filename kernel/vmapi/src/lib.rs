//! Darwin-facing VM calls and platform information for Tirol (F02).
//!
//! `no_std`, no unsafe code, no allocation. Built on A06's [`tirol_memory`] ownership model:
//! this crate decides what a Darwin call means, A06 decides which frames move, and the
//! B01's `tirol_mmu::Machine` applies them to real stage-1 tables.
//!
//! Every answer is one of three things: a value, a Darwin errno the reference would also
//! return for the same input ([`Fail::Errno`]), or an explicit [`Fail::Unsupported`] that the
//! kernel must surface as `T0 UNSUPPORTED <launch> <what>`. Nothing reports success for a
//! feature that is not implemented, and no value claims Apple hardware identity.
#![no_std]
#![forbid(unsafe_code)]

pub mod clock;
pub mod layout;
pub mod platform;
pub mod sysctl;
pub mod vm;

pub use tirol_memory;
pub use tirol_mmu;

/// Darwin errno values used here (xnu-12377.121.6 `bsd/sys/errno.h`).
pub mod errno {
    pub const EPERM: i32 = 1;
    pub const ENOENT: i32 = 2;
    pub const ENOMEM: i32 = 12;
    pub const EACCES: i32 = 13;
    pub const EFAULT: i32 = 14;
    pub const EINVAL: i32 = 22;
    pub const ERANGE: i32 = 34;
    pub const ENOTSUP: i32 = 45;
}

/// Why a call did not succeed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// A Darwin error for this input, with the same errno the reference source gives.
    Errno(i32),
    /// Tirol does not implement this request. The guest sees `errno`; the kernel must also
    /// emit `T0 UNSUPPORTED <launch> <what>`. `what` matches `[0-9a-z_]{1,32}`.
    Unsupported { what: &'static str, errno: i32 },
}

impl Fail {
    pub fn errno(self) -> i32 {
        match self {
            Fail::Errno(e) | Fail::Unsupported { errno: e, .. } => e,
        }
    }
    /// The `T0 UNSUPPORTED` tag, if the kernel must report one.
    pub fn unsupported(self) -> Option<&'static str> {
        match self {
            Fail::Unsupported { what, .. } => Some(what),
            Fail::Errno(_) => None,
        }
    }
}

pub(crate) const fn unsup(what: &'static str) -> Fail {
    Fail::Unsupported {
        what,
        errno: errno::ENOTSUP,
    }
}

/// Result of a Darwin-facing call.
pub type Ret<T> = core::result::Result<T, Fail>;

/// True when `what` is a valid `T0 UNSUPPORTED` tag (`[0-9a-z_]{1,32}`).
pub fn valid_tag(what: &str) -> bool {
    !what.is_empty()
        && what.len() <= 32
        && what
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_')
}
