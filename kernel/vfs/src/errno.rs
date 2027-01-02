//! Darwin errno values (xnu `bsd/sys/errno.h`, interface facts) and the crate's error type.

/// A positive Darwin errno. The raw BSD layer puts it in x0 with PSTATE.C set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Errno {
    EPERM = 1,
    ENOENT = 2,
    EBADF = 9,
    EBUSY = 16,
    EEXIST = 17,
    ENOTDIR = 20,
    EISDIR = 21,
    EINVAL = 22,
    ENFILE = 23,
    EMFILE = 24,
    EFBIG = 27,
    ENOSPC = 28,
    ESPIPE = 29,
    EMLINK = 31,
    EPIPE = 32,
    EAGAIN = 35,
    ELOOP = 62,
    ENAMETOOLONG = 63,
    ENOTEMPTY = 66,
}

impl Errno {
    pub fn code(self) -> u32 {
        self as u32
    }
    pub fn name(self) -> &'static str {
        match self {
            Errno::EPERM => "EPERM",
            Errno::ENOENT => "ENOENT",
            Errno::EBADF => "EBADF",
            Errno::EBUSY => "EBUSY",
            Errno::EEXIST => "EEXIST",
            Errno::ENOTDIR => "ENOTDIR",
            Errno::EISDIR => "EISDIR",
            Errno::EINVAL => "EINVAL",
            Errno::ENFILE => "ENFILE",
            Errno::EMFILE => "EMFILE",
            Errno::EFBIG => "EFBIG",
            Errno::ENOSPC => "ENOSPC",
            Errno::ESPIPE => "ESPIPE",
            Errno::EMLINK => "EMLINK",
            Errno::EPIPE => "EPIPE",
            Errno::EAGAIN => "EAGAIN",
            Errno::ELOOP => "ELOOP",
            Errno::ENAMETOOLONG => "ENAMETOOLONG",
            Errno::ENOTEMPTY => "ENOTEMPTY",
        }
    }
}

/// Why a call did not complete. `Unsupported` is never a success: the BSD layer reports it
/// as `T0 UNSUPPORTED <launch> <what>` (contracts v0) and returns ENOSYS to the guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Errno(Errno),
    /// A request this VFS deliberately does not model; `what` matches `[0-9a-z_]{1,32}`.
    Unsupported(&'static str),
    /// The descriptor is a console stream owned by the BSD layer (fd 0-2 in v0), not a VFS file.
    Console(u8),
}

impl From<Errno> for Error {
    fn from(e: Errno) -> Error {
        Error::Errno(e)
    }
}

pub type Result<T> = core::result::Result<T, Error>;
