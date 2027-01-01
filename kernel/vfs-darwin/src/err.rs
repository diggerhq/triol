//! Errors. F01's `Errno` is closed over the values it needed; this layer adds the Darwin errno
//! values extended attributes, clones and attribute lists report (interface facts).

use tirol_vfs::Error as VfsError;

/// A positive Darwin errno value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Errno(pub u32);

impl Errno {
    pub const EPERM: Errno = Errno(1);
    pub const ENOENT: Errno = Errno(2);
    pub const EIO: Errno = Errno(5);
    pub const EBADF: Errno = Errno(9);
    pub const E2BIG: Errno = Errno(7);
    pub const EACCES: Errno = Errno(13);
    pub const EFAULT: Errno = Errno(14);
    pub const EEXIST: Errno = Errno(17);
    pub const EXDEV: Errno = Errno(18);
    pub const ENOTDIR: Errno = Errno(20);
    pub const EISDIR: Errno = Errno(21);
    pub const EINVAL: Errno = Errno(22);
    pub const ENOSPC: Errno = Errno(28);
    pub const EROFS: Errno = Errno(30);
    pub const ERANGE: Errno = Errno(34);
    pub const ENOTSUP: Errno = Errno(45);
    pub const ELOOP: Errno = Errno(62);
    pub const ENAMETOOLONG: Errno = Errno(63);
    pub const ENOTEMPTY: Errno = Errno(66);
    pub const ENOSYS: Errno = Errno(78);
    pub const ENOATTR: Errno = Errno(93);

    pub fn name(self) -> &'static str {
        match self.0 {
            1 => "EPERM",
            2 => "ENOENT",
            5 => "EIO",
            7 => "E2BIG",
            9 => "EBADF",
            13 => "EACCES",
            14 => "EFAULT",
            16 => "EBUSY",
            17 => "EEXIST",
            18 => "EXDEV",
            20 => "ENOTDIR",
            21 => "EISDIR",
            22 => "EINVAL",
            23 => "ENFILE",
            24 => "EMFILE",
            27 => "EFBIG",
            28 => "ENOSPC",
            30 => "EROFS",
            31 => "EMLINK",
            34 => "ERANGE",
            45 => "ENOTSUP",
            62 => "ELOOP",
            63 => "ENAMETOOLONG",
            66 => "ENOTEMPTY",
            78 => "ENOSYS",
            93 => "ENOATTR",
            _ => "E?",
        }
    }
}

/// Why a call did not complete. `Unsupported` is never a success: the BSD layer reports
/// `T0 UNSUPPORTED <launch> <what>` (contracts v0) and returns ENOSYS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Errno(Errno),
    /// `what` matches `[0-9a-z_]{1,32}`.
    Unsupported(&'static str),
    /// A console stream (fd 0-2 in v0) the BSD layer owns.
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
            VfsError::Errno(e) => Error::Errno(Errno(e.code())),
            VfsError::Unsupported(w) => Error::Unsupported(w),
            VfsError::Console(n) => Error::Console(n),
        }
    }
}

pub type Result<T> = core::result::Result<T, Error>;

pub fn err<T>(e: Errno) -> Result<T> {
    Err(Error::Errno(e))
}
