//! Optional loopback entries in the per-boot guest filesystem.
use tirol_vfs::{consts::*, Errno, Error, Proc, Result, Vfs};

pub fn seed(fs: &mut Vfs, p: &mut Proc) -> Result<()> {
    match fs.mkdir(p, AT_FDCWD, b"/etc", 0o755) {
        Ok(()) | Err(Error::Errno(Errno::EEXIST)) => {}
        Err(e) => return Err(e),
    }
    let flags = O_CREAT | O_EXCL | O_WRONLY;
    let fd = match fs.open(p, AT_FDCWD, b"/etc/hosts", flags, 0o644) {
        Ok(fd) => fd,
        Err(Error::Errno(Errno::EEXIST)) => return Ok(()),
        Err(e) => return Err(e),
    };
    let data = b"127.0.0.1 localhost\n::1 localhost\n";
    let written = fs.write(p, fd, data);
    fs.close(p, fd)?;
    if written? != data.len() {
        return Err(Errno::ENOSPC.into());
    }
    Ok(())
}
