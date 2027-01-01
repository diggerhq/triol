//! Tirol K10: the arm64 commpage, user time (`mach_absolute_time`, `mach_continuous_time`),
//! `getentropy`, and the CPU-feature and `kern.*` sysctls that sit on top of F02's table.
//!
//! `no_std`, no allocation, `forbid(unsafe_code)`: every hardware access (counter, RNDR, RAM)
//! is behind a trait the kernel or the guest probe implements.
#![no_std]
#![forbid(unsafe_code)]

pub mod caps;
pub mod entropy;
pub mod layout;
pub mod map;
pub mod page;
pub mod sysctl;
pub mod time;

pub use tirol_memory;
pub use tirol_mmu;

/// Darwin errno values used here (bsd/sys/errno.h).
pub mod errno {
    pub const ENOENT: i32 = 2;
    pub const EIO: i32 = 5;
    pub const ENOMEM: i32 = 12;
    pub const EFAULT: i32 = 14;
    pub const EINVAL: i32 = 22;
    pub const EPERM: i32 = 1;
    pub const ERANGE: i32 = 34;
    pub const ENOTSUP: i32 = 45;
}

/// Outcome of a call: a Darwin errno, or an explicit unsupported entry point that the kernel
/// must surface as `T0 UNSUPPORTED <launch> <what>`. Same shape as F02's `Fail`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    Errno(i32),
    Unsupported { what: &'static str, errno: i32 },
}

impl Fail {
    pub fn unsupported(self) -> Option<&'static str> {
        match self {
            Fail::Unsupported { what, .. } => Some(what),
            Fail::Errno(_) => None,
        }
    }
}

pub type Ret<T> = Result<T, Fail>;

pub(crate) const fn unsup(what: &'static str) -> Fail {
    Fail::Unsupported {
        what,
        errno: errno::ENOTSUP,
    }
}
