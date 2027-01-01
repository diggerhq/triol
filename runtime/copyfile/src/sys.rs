//! The slice of libSystem copyfile and removefile call, as a trait. A guest build implements it
//! with L05's libc entry points; the host tests use the `k05` adapter. Paths are raw bytes
//! without a trailing NUL. Errors carry Darwin errno values.

use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Errno(i32),
    /// Not implemented by Tirol: the name goes into `T0 UNSUPPORTED <launch> <what>`.
    Unsupported(&'static str),
}

pub type Result<T> = core::result::Result<T, Error>;

impl Error {
    pub fn errno(self) -> i32 {
        match self {
            Error::Errno(e) => e,
            Error::Unsupported(_) => errno::ENOTSUP,
        }
    }
}

pub fn err<T>(e: i32) -> Result<T> {
    Err(Error::Errno(e))
}

/// Darwin errno values used here.
pub mod errno {
    pub const EPERM: i32 = 1;
    pub const ENOENT: i32 = 2;
    pub const EIO: i32 = 5;
    pub const EBADF: i32 = 9;
    pub const ENOMEM: i32 = 12;
    pub const EACCES: i32 = 13;
    pub const EEXIST: i32 = 17;
    pub const EXDEV: i32 = 18;
    pub const ENOTDIR: i32 = 20;
    pub const EISDIR: i32 = 21;
    pub const EINVAL: i32 = 22;
    pub const ERANGE: i32 = 34;
    pub const ENOTSUP: i32 = 45;
    pub const ELOOP: i32 = 62;
    pub const ENAMETOOLONG: i32 = 63;
    pub const ENOTEMPTY: i32 = 66;
    pub const ECANCELED: i32 = 89;
    pub const ENOATTR: i32 = 93;
}

/// Darwin open(2) flags used here.
pub mod oflag {
    pub const O_RDONLY: u32 = 0x0;
    pub const O_WRONLY: u32 = 0x1;
    pub const O_NOFOLLOW: u32 = 0x100;
    pub const O_CREAT: u32 = 0x200;
    pub const O_TRUNC: u32 = 0x400;
    pub const O_EXCL: u32 = 0x800;
    pub const O_DIRECTORY: u32 = 0x10_0000;
    pub const O_SYMLINK: u32 = 0x20_0000;
}

pub const S_IFMT: u32 = 0o170000;
pub const S_IFDIR: u32 = 0o040000;
pub const S_IFREG: u32 = 0o100000;
pub const S_IFLNK: u32 = 0o120000;
pub const S_IRWXU: u32 = 0o700;
pub const S_IWUSR: u32 = 0o200;
pub const S_IRUSR: u32 = 0o400;
pub const S_ISUID: u32 = 0o4000;
pub const S_ISGID: u32 = 0o2000;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Time {
    pub sec: i64,
    pub nsec: i64,
}

/// The fields of `struct stat` these routines read.
#[derive(Clone, Copy, Default, Debug)]
pub struct St {
    pub dev: i64,
    pub ino: u64,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub size: u64,
    pub flags: u32,
    pub atime: Time,
    pub mtime: Time,
}

impl St {
    pub fn kind(&self) -> u32 {
        self.mode & S_IFMT
    }
}

pub trait Sys {
    fn stat(&mut self, path: &[u8], follow: bool) -> Result<St>;
    fn fstat(&mut self, fd: i32) -> Result<St>;
    fn open(&mut self, path: &[u8], flags: u32, mode: u32) -> Result<i32>;
    fn close(&mut self, fd: i32) -> Result<()>;
    fn read(&mut self, fd: i32, buf: &mut [u8]) -> Result<usize>;
    fn write(&mut self, fd: i32, buf: &[u8]) -> Result<usize>;

    /// flistxattr: NUL-terminated names; `None` asks for the size.
    fn flistxattr(&mut self, fd: i32, buf: Option<&mut [u8]>) -> Result<usize>;
    /// fgetxattr at position 0; `None` asks for the size.
    fn fgetxattr(&mut self, fd: i32, name: &[u8], buf: Option<&mut [u8]>) -> Result<usize>;
    fn fsetxattr(&mut self, fd: i32, name: &[u8], value: &[u8]) -> Result<()>;
    fn fremovexattr(&mut self, fd: i32, name: &[u8]) -> Result<()>;

    fn mkdir(&mut self, path: &[u8], mode: u32) -> Result<()>;
    fn rmdir(&mut self, path: &[u8]) -> Result<()>;
    fn unlink(&mut self, path: &[u8]) -> Result<()>;
    fn symlink(&mut self, target: &[u8], path: &[u8]) -> Result<()>;
    fn readlink(&mut self, path: &[u8], buf: &mut [u8]) -> Result<usize>;
    fn rename(&mut self, from: &[u8], to: &[u8]) -> Result<()>;
    /// Directory entries other than `.` and `..`, in the file system's order.
    fn readdir(&mut self, path: &[u8]) -> Result<Vec<Vec<u8>>>;

    fn fchmod(&mut self, fd: i32, mode: u32) -> Result<()>;
    fn fchown(&mut self, fd: i32, uid: u32, gid: u32) -> Result<()>;
    fn fchflags(&mut self, fd: i32, flags: u32) -> Result<()>;
    fn futimes(&mut self, fd: i32, atime: Time, mtime: Time) -> Result<()>;
    fn clonefile(&mut self, src: &[u8], dst: &[u8], flags: u32) -> Result<()>;

    /// Reports an entry point or option Tirol does not implement (a guest emits
    /// `T0 UNSUPPORTED <launch> <what>`). The caller still returns the error.
    fn unsupported(&mut self, what: &'static str);
}

/// Returns `Error::Unsupported(what)` after reporting it.
pub fn unsupported<S: Sys + ?Sized, T>(sys: &mut S, what: &'static str) -> Result<T> {
    sys.unsupported(what);
    Err(Error::Unsupported(what))
}

/// `remove(3)`: unlink, or rmdir for a directory (not following a final symlink).
pub fn remove<S: Sys + ?Sized>(sys: &mut S, path: &[u8]) -> Result<()> {
    match sys.stat(path, false) {
        Ok(st) if st.kind() == S_IFDIR => sys.rmdir(path),
        Ok(_) => sys.unlink(path),
        Err(e) => Err(e),
    }
}

/// Every xattr name on `fd`, in listing order. ENOTSUP and EPERM read as none.
pub fn xattr_names<S: Sys + ?Sized>(sys: &mut S, fd: i32) -> Result<Vec<Vec<u8>>> {
    let n = match sys.flistxattr(fd, None) {
        Ok(n) => n,
        Err(Error::Errno(errno::ENOTSUP | errno::EPERM)) => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut buf = alloc::vec![0u8; n];
    let n = sys.flistxattr(fd, Some(&mut buf))?;
    Ok(buf[..n]
        .split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_vec())
        .collect())
}

/// One xattr value.
pub fn xattr_get<S: Sys + ?Sized>(sys: &mut S, fd: i32, name: &[u8]) -> Result<Vec<u8>> {
    let n = sys.fgetxattr(fd, name, None)?;
    let mut v = alloc::vec![0u8; n];
    let got = sys.fgetxattr(fd, name, Some(&mut v))?;
    v.truncate(got);
    Ok(v)
}

/// Reads `fd` to its end.
pub fn read_all<S: Sys + ?Sized>(sys: &mut S, fd: i32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = sys.read(fd, &mut buf)?;
        if n == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buf[..n]);
    }
}

pub fn write_all<S: Sys + ?Sized>(sys: &mut S, fd: i32, mut b: &[u8]) -> Result<()> {
    while !b.is_empty() {
        let n = sys.write(fd, b)?;
        if n == 0 {
            return err(errno::EIO);
        }
        b = &b[n..];
    }
    Ok(())
}

/// `a/b` from `a` and `b`.
pub fn join(dir: &[u8], name: &[u8]) -> Vec<u8> {
    let mut v = dir.to_vec();
    if !v.ends_with(b"/") {
        v.push(b'/');
    }
    v.extend_from_slice(name);
    v
}
