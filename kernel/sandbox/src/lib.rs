//! K09 host component. Only the file operations exposed here are mediated.
#![no_std]
#![forbid(unsafe_code)]

use tirol_codesign::{process::LoadError, CsProcess};
use tirol_vfs::{Errno, Error, Proc, Result, Vfs};

/// Kernel-selected restrictions only. No guest bytes, paths or cache records.
#[derive(Clone, Copy)]
pub enum Policy {
    DenyFileIo,
}

/// Owned by the kernel. All operations on a task use the same VFS instance.
/// The descriptor table never leaves the task. Installation requires exclusive
/// access, so it cannot race an operation or fork through this interface.
#[must_use = "release descriptor references with exit"]
pub struct Task {
    files: Proc,
    policy: Option<Policy>,
}

impl Task {
    /// For a new root task only. Descendants must use fork.
    pub fn new_root(fs: &mut Vfs) -> Self {
        Self {
            files: fs.new_proc(),
            policy: None,
        }
    }

    pub fn install(&mut self, policy: Policy) -> Result<()> {
        if self.policy.is_some() {
            return Err(Error::Errno(Errno::EPERM));
        }
        self.policy = Some(policy);
        Ok(())
    }

    pub fn fork(&self, fs: &mut Vfs) -> Result<Self> {
        Ok(Self {
            files: fs.fork_proc(&self.files)?,
            policy: self.policy,
        })
    }

    /// Preflight an immutable image before committing close-on-exec.
    /// A new signature never authorizes dropping an inherited policy.
    pub fn exec<'a>(
        &mut self,
        fs: &mut Vfs,
        pid: i32,
        version: i32,
        image: &'a [u8],
    ) -> core::result::Result<CsProcess<'a>, LoadError> {
        let signing = CsProcess::load_enforced(pid, version, image)?;
        fs.close_on_exec(&mut self.files);
        Ok(signing)
    }

    fn check_io(&self) -> Result<()> {
        match self.policy {
            None => Ok(()),
            Some(Policy::DenyFileIo) => Err(Error::Errno(Errno::EPERM)),
        }
    }

    pub fn open(
        &mut self,
        fs: &mut Vfs,
        dirfd: i32,
        path: &[u8],
        flags: u32,
        mode: u32,
    ) -> Result<i32> {
        self.check_io()?;
        fs.open(&mut self.files, dirfd, path, flags, mode)
    }

    pub fn read(&mut self, fs: &mut Vfs, fd: i32, dst: &mut [u8]) -> Result<usize> {
        self.check_io()?;
        fs.read(&mut self.files, fd, dst)
    }

    pub fn pread(&mut self, fs: &mut Vfs, fd: i32, dst: &mut [u8], offset: i64) -> Result<usize> {
        self.check_io()?;
        fs.pread(&mut self.files, fd, dst, offset)
    }

    pub fn write(&mut self, fs: &mut Vfs, fd: i32, data: &[u8]) -> Result<usize> {
        self.check_io()?;
        fs.write(&mut self.files, fd, data)
    }

    pub fn close(&mut self, fs: &mut Vfs, fd: i32) -> Result<()> {
        fs.close(&mut self.files, fd)
    }

    pub fn exit(mut self, fs: &mut Vfs) {
        fs.exit_proc(&mut self.files);
    }
}
