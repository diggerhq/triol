//! Darwin errno values this crate returns (xnu `bsd/sys/errno.h`, interface facts) and
//! its error type.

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
    EACCES,
    EINVAL,
    EAGAIN,
    ENOSPC,
    ENOTSUP,
    EOVERFLOW,
    EBADEXEC,
    EBADARCH,
    /// Any errno of the lifecycle (F06/F01) passed through unchanged.
    Other(u32),
}

impl Errno {
    pub fn code(self) -> u32 {
        match self {
            Errno::EPERM => 1,
            Errno::ENOENT => 2,
            Errno::ESRCH => 3,
            Errno::E2BIG => 7,
            Errno::ENOEXEC => 8,
            Errno::EBADF => 9,
            Errno::ENOMEM => 12,
            Errno::EACCES => 13,
            Errno::EINVAL => 22,
            Errno::EAGAIN => 35,
            Errno::ENOSPC => 28,
            Errno::ENOTSUP => 45,
            Errno::EOVERFLOW => 84,
            Errno::EBADEXEC => 85,
            Errno::EBADARCH => 86,
            Errno::Other(c) => c,
        }
    }

    /// The variant for a raw errno from the lifecycle, so equal codes compare equal.
    pub fn from_code(c: u32) -> Errno {
        const ALL: [Errno; 15] = [
            Errno::EPERM,
            Errno::ENOENT,
            Errno::ESRCH,
            Errno::E2BIG,
            Errno::ENOEXEC,
            Errno::EBADF,
            Errno::ENOMEM,
            Errno::EACCES,
            Errno::EINVAL,
            Errno::EAGAIN,
            Errno::ENOSPC,
            Errno::ENOTSUP,
            Errno::EOVERFLOW,
            Errno::EBADEXEC,
            Errno::EBADARCH,
        ];
        ALL.into_iter()
            .find(|e| e.code() == c)
            .unwrap_or(Errno::Other(c))
    }
}

/// Why a call did not complete. `Unsupported` is never a success: the BSD layer reports
/// `T0 UNSUPPORTED <launch> <what>` (contracts v0). `what` matches `[0-9a-z_]{1,32}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Errno(Errno),
    Unsupported(&'static str),
}

impl From<Errno> for Error {
    fn from(e: Errno) -> Error {
        Error::Errno(e)
    }
}

pub type Result<T> = core::result::Result<T, Error>;

pub(crate) fn err<T>(e: Errno) -> Result<T> {
    Err(Error::Errno(e))
}
