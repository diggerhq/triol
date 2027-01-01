//! F01 operations for the single-task hardware page-table harness.
use super::Files;
use tirol_vfs::{consts::*, Errno, Error, Result, Slot};

#[cfg(feature = "sample-files")]
#[no_mangle]
pub extern "C" fn c05_seed(files: &mut Files) -> u32 {
    fn seed(files: &mut Files) -> Result<()> {
        let (fs, p) = files.task();
        fs.mkdir(p, AT_FDCWD, b"sample", 0o755)?;
        let fd = fs.open(p, AT_FDCWD, b"sample/message", O_CREAT | O_WRONLY, 0o644)?;
        let data = include_bytes!("../fixtures/message.txt");
        if fs.write(p, fd, data)? != data.len() {
            return Err(Errno::ENOSPC.into());
        }
        fs.close(p, fd)
    }
    seed(files).is_err() as u32
}

extern "C" {
    fn c05_copyout(dst: u64, src: *const u8, len: usize) -> u32;
}

fn copy(dst: u64, data: &[u8]) -> bool {
    // SAFETY: C validates the user range, reads exactly this borrowed slice
    // synchronously and retains no pointer. EL0 is stopped throughout.
    data.is_empty() || unsafe { c05_copyout(dst, data.as_ptr(), data.len()) == 0 }
}

fn serve(files: &mut Files, args: &[u64; 5], path: &[u8]) -> Result<i64> {
    let [nr, a, b, c, d] = *args;
    let (fs, p) = files.task();
    let fd = a as i32;
    let stat = match nr {
        5 | 398 => {
            if b as u32 & !(O_CLOEXEC | O_DIRECTORY) != 0 {
                return Err(Error::Unsupported("open_flags"));
            }
            return fs.open(p, AT_FDCWD, path, b as u32, 0).map(i64::from);
        }
        3 | 396 => {
            if c > i32::MAX as u64 {
                return Err(Errno::EINVAL.into());
            }
            if matches!(p.slot(fd), Slot::Console(0)) {
                return Ok(0);
            }
            let mut buf = [0; 4096];
            let off = fs.lseek(p, fd, 0, SEEK_CUR)?;
            let n = fs.pread(p, fd, &mut buf[..4096.min(c as usize)], off)?;
            if !copy(b, &buf[..n]) {
                return Ok(-14);
            }
            if n != 0 {
                fs.lseek(p, fd, n as i64, SEEK_CUR)?;
            }
            return Ok(n as i64);
        }
        338 | 340 => fs.stat(p, AT_FDCWD, path, nr == 338)?,
        13 => {
            if matches!(p.slot(fd), Slot::Console(_)) {
                return Err(Errno::ENOTDIR.into());
            }
            return fs.fchdir(p, fd).map(|()| 0);
        }
        339 => match p.slot(fd) {
            // All three initial streams refer to the same serial device.
            // Report its transfer bound as the preferred I/O size.
            Slot::Console(_) => tirol_vfs::Stat {
                dev: 2,
                ino: 1,
                mode: 0o020000 | 0o600,
                nlink: 1,
                rdev: 1,
                blksize: 4096,
                ..Default::default()
            },
            _ => fs.fstat(p, fd)?,
        },
        470 if d as u32 & !AT_SYMLINK_NOFOLLOW == 0 => fs.stat(p, fd, path, d as u32 == 0)?,
        _ => return Err(Error::Unsupported("file_call")),
    };
    Ok(if copy(if nr == 470 { c } else { b }, &stat.encode()) {
        0
    } else {
        -14
    })
}

#[no_mangle]
pub extern "C" fn c05_file(
    files: &mut Files,
    args: &[u64; 5],
    path: &[u8; PATH_MAX],
    len: usize,
) -> i64 {
    let Some(path) = path.get(..len) else {
        return -63;
    };
    match serve(files, args, path) {
        Ok(n) => n,
        Err(Error::Errno(e)) => -i64::from(e.code()),
        Err(Error::Console(_)) | Err(Error::Unsupported(_)) => -78,
    }
}
