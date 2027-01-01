//! Darwin errno values and the terminal layer's error type.

pub const EPERM: i32 = 1;
pub const ESRCH: i32 = 3;
pub const EINTR: i32 = 4;
pub const EIO: i32 = 5;
pub const ENXIO: i32 = 6;
pub const EBADF: i32 = 9;
pub const EACCES: i32 = 13;
pub const EFAULT: i32 = 14;
pub const EBUSY: i32 = 16;
pub const EINVAL: i32 = 22;
pub const ENOTTY: i32 = 25;
pub const EAGAIN: i32 = 35;
pub const ENOSYS: i32 = 78;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Fail the call with this positive Darwin errno.
    Errno(i32),
    /// The call must sleep; retry when input/output moves or at `until` (deciseconds).
    Block { until: Option<u64> },
    /// A job-control stop signal was sent to the caller's group; the call restarts once
    /// the process continues (XNU `ERESTART`), or fails EINTR if a handler runs.
    Restart,
    /// Not implemented: the kernel emits `T0 UNSUPPORTED <launch> <what>` (see [`Unsupported::name`]).
    Unsupported(Unsupported),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// An ioctl request this terminal does not implement.
    Ioctl(u32),
    /// A requested line discipline other than TTYDISC.
    Ldisc(i32),
}

impl Unsupported {
    /// The `what` field for `T0 UNSUPPORTED`, matching `[0-9a-z_]{1,32}`.
    pub fn name(&self, out: &mut [u8; 32]) -> usize {
        let (prefix, v): (&[u8], u32) = match *self {
            Unsupported::Ioctl(c) => (b"tty_ioctl_", c),
            Unsupported::Ldisc(d) => (b"tty_ldisc_", d as u32),
        };
        out[..prefix.len()].copy_from_slice(prefix);
        let hex = b"0123456789abcdef";
        for i in 0..8 {
            out[prefix.len() + i] = hex[((v >> (28 - 4 * i)) & 0xf) as usize];
        }
        prefix.len() + 8
    }
}

pub type Result<T> = core::result::Result<T, Error>;
