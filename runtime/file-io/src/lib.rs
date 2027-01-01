//! Single running task, read-only guest files. The caller owns VFS storage.
#![no_std]
#![forbid(unsafe_code)]

use tirol_bsd::{errno::*, Outcome, TrapFrame, Unsupported};
use tirol_memory::{AddressSpace, PhysMem};
pub use tirol_vfs::Vfs;
use tirol_vfs::{consts::*, Errno, Error, Proc, Slot};

enum Failure {
    Fault,
    Vfs(Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Vfs(error)
    }
}

pub struct Files<'a> {
    fs: &'a mut Vfs,
    proc: Proc,
    stdin: &'a [u8],
}

impl Drop for Files<'_> {
    fn drop(&mut self) {
        self.fs.exit_proc(&mut self.proc);
    }
}

impl<'a> Files<'a> {
    pub fn new(fs: &'a mut Vfs) -> Self {
        Self::with_stdin(fs, &[])
    }

    /// The backing bytes are immutable. Each task advances its own remaining slice.
    pub fn with_stdin(fs: &'a mut Vfs, stdin: &'a [u8]) -> Self {
        let proc = fs.new_proc();
        Self { fs, proc, stdin }
    }

    /// Inspect the same descriptor and unread bytes used by read(0).
    pub fn stdin_remaining(&self) -> Option<&[u8]> {
        matches!(self.proc.slot(0), Slot::Console(0)).then_some(self.stdin)
    }

    /// Trusted setup only, before entry. Never accept fixture data from EL0.
    pub fn seed(&mut self, path: &[u8], bytes: &[u8]) -> tirol_vfs::Result<()> {
        let fd = self.fs.open(
            &mut self.proc,
            AT_FDCWD,
            path,
            O_CREAT | O_WRONLY | O_TRUNC,
            0o600,
        )?;
        let written = self.fs.write(&mut self.proc, fd, bytes);
        self.fs.close(&mut self.proc, fd)?;
        if written? != bytes.len() {
            return Err(Errno::ENOSPC.into());
        }
        Ok(())
    }

    /// Called on EL0 SVC before B02. None leaves the frame untouched for B02.
    pub fn handle<const N: usize>(
        &mut self,
        imm: u16,
        f: &mut TrapFrame,
        space: &AddressSpace<N>,
        mem: &mut impl PhysMem,
    ) -> Option<Outcome> {
        if imm != 0x80 {
            return None;
        }
        let fd = f.x(0) as i32;
        let result = match f.x(16) {
            5 if f.x(1) as u32 != O_RDONLY => Err(Error::Unsupported("open_flags").into()),
            5 => self.open(f.x(0), space, mem),
            3 => self.read(fd, f.x(1), f.x(2), space, mem),
            6 => self
                .fs
                .close(&mut self.proc, fd)
                .map(|_| 0)
                .map_err(Into::into),
            // Only a still-live console may reach B02's fixed stream table.
            4 if !matches!(self.proc.slot(fd), Slot::Console(_)) => {
                Err(Error::from(Errno::EBADF).into())
            }
            _ => return None,
        };
        match result {
            Ok(n) => f.set_ok(n),
            Err(Failure::Fault) => f.set_err(EFAULT),
            Err(Failure::Vfs(Error::Errno(e))) => f.set_err(e.code() as u64),
            Err(Failure::Vfs(Error::Console(_))) => f.set_err(EBADF),
            Err(Failure::Vfs(Error::Unsupported(_))) => {
                f.set_err(ENOSYS);
                return Some(Outcome::Unsupported(Unsupported::Bsd(f.x(16))));
            }
        }
        Some(Outcome::Resume)
    }

    fn open<const N: usize>(
        &mut self,
        addr: u64,
        space: &AddressSpace<N>,
        mem: &impl PhysMem,
    ) -> Result<u64, Failure> {
        let mut path = [0; PATH_MAX];
        for i in 0..PATH_MAX {
            let va = addr.checked_add(i as u64).ok_or(Failure::Fault)?;
            space
                .copy_in(mem, va, &mut path[i..=i])
                .map_err(|_| Failure::Fault)?;
            if path[i] == 0 {
                return self
                    .fs
                    .open(&mut self.proc, AT_FDCWD, &path[..i], O_RDONLY, 0)
                    .map(|fd| fd as u64)
                    .map_err(Into::into);
            }
        }
        Err(Error::from(Errno::ENAMETOOLONG).into())
    }

    fn read<const N: usize>(
        &mut self,
        fd: i32,
        addr: u64,
        count: u64,
        space: &AddressSpace<N>,
        mem: &mut impl PhysMem,
    ) -> Result<u64, Failure> {
        if count > i32::MAX as u64 {
            return Err(Error::from(Errno::EINVAL).into());
        }
        if fd == 0 {
            if let Some(bytes) = self.stdin_remaining() {
                let n = bytes.len().min(count as usize);
                if n != 0 {
                    space
                        .copy_out(mem, addr, &bytes[..n])
                        .map_err(|_| Failure::Fault)?;
                    self.stdin = &self.stdin[n..];
                }
                return Ok(n as u64);
            }
        }
        let mut buf = [0; 4096];
        let len = buf.len().min(count as usize);
        // Commit only the bytes actually copied. EOF never touches the pointer.
        let off = self.fs.lseek(&mut self.proc, fd, 0, SEEK_CUR)?;
        let n = self.fs.pread(&mut self.proc, fd, &mut buf[..len], off)?;
        if n != 0 {
            space
                .copy_out(mem, addr, &buf[..n])
                .map_err(|_| Failure::Fault)?;
            self.fs.lseek(&mut self.proc, fd, n as i64, SEEK_CUR)?;
        }
        Ok(n as u64)
    }
}
