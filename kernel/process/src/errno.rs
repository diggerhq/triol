//! Darwin errno values this crate returns (xnu `bsd/sys/errno.h`, interface facts) and its
//! error type.

use tirol_vfs::Errno as VfsErrno;
use tirol_vfs::Error as VfsError;

/// A positive Darwin errno. The raw BSD layer puts it in x0 with PSTATE.C set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Errno {
    EPERM,
    ENOENT,
    ESRCH,
    E2BIG,
    ENOEXEC,
    EBADF,
    ENOMEM,
    ECHILD,
    EINVAL,
    ENFILE,
    EMFILE,
    EPIPE,
    EAGAIN,
    /// Any F01 errno this crate passes through unchanged.
    Vfs(u32),
}

impl Errno {
    pub fn code(self) -> u32 {
        match self {
            Errno::Vfs(c) => c,
            Errno::EPERM => 1,
            Errno::ENOENT => 2,
            Errno::ESRCH => 3,
            Errno::E2BIG => 7,
            Errno::ENOEXEC => 8,
            Errno::EBADF => 9,
            Errno::ENOMEM => 12,
            Errno::ECHILD => 10,
            Errno::EINVAL => 22,
            Errno::ENFILE => 23,
            Errno::EMFILE => 24,
            Errno::EPIPE => 32,
            Errno::EAGAIN => 35,
        }
    }
}

/// Why a call did not complete. `Unsupported` is never a success: the BSD layer reports
/// `T0 UNSUPPORTED <launch> <what>` (contracts v0) and returns ENOSYS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Errno(Errno),
    /// A request this crate deliberately does not model; `what` matches `[0-9a-z_]{1,32}`.
    Unsupported(&'static str),
    /// The descriptor is a console stream the BSD layer serves.
    Console(u8),
}

impl From<Errno> for Error {
    fn from(e: Errno) -> Error {
        Error::Errno(e)
    }
}

impl From<VfsError> for Error {
    fn from(e: VfsError) -> Error {
        match e {
            VfsError::Errno(VfsErrno::ENOENT) => Error::Errno(Errno::ENOENT),
            VfsError::Errno(VfsErrno::EBADF) => Error::Errno(Errno::EBADF),
            VfsError::Errno(VfsErrno::EINVAL) => Error::Errno(Errno::EINVAL),
            // The holder table is system-wide, so F01's EMFILE there is our ENFILE.
            VfsError::Errno(VfsErrno::EMFILE) | VfsError::Errno(VfsErrno::ENFILE) => {
                Error::Errno(Errno::ENFILE)
            }
            VfsError::Errno(e) => Error::Errno(Errno::Vfs(e.code())),
            VfsError::Unsupported(w) => Error::Unsupported(w),
            VfsError::Console(n) => Error::Console(n),
        }
    }
}

pub type Result<T> = core::result::Result<T, Error>;
