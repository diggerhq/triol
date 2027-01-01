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
        54 => {
            use tirol_tty::{
                consts::{FIONREAD, TIOCGETA, VMIN},
                errno::ENOTTY,
                Termios,
            };
            match p.slot(fd) {
                Slot::Free => return Err(Errno::EBADF.into()),
                Slot::File { .. } => return Ok(-i64::from(ENOTTY)),
                Slot::Console(_) => {}
            }
            // This boot profile has no input queue and writes bytes directly
            // to serial. Raw VMIN=VTIME=0 matches the immediate empty read.
            let copied = match b {
                cmd if cmd == u64::from(FIONREAD) => copy(c, &0i32.to_le_bytes()),
                cmd if cmd == u64::from(TIOCGETA) => {
                    let mut settings = Termios::TTYDEF;
                    settings.make_raw();
                    settings.cc[VMIN] = 0;
                    copy(c, &settings.to_bytes())
                }
                _ => return Ok(-i64::from(ENOTTY)),
            };
            return Ok(if copied { 0 } else { -14 });
        }
        344 => return entries(fs, p, fd, b, c, d),
        5 | 398 => {
            if b as u32 & !(O_CLOEXEC | O_DIRECTORY | O_NONBLOCK) != 0 {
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

// The namespace is immutable during execution. Use creation-order indices
// as seek cookies and the open description's offset as the next index.
fn entries(
    fs: &mut tirol_vfs::Vfs,
    p: &mut tirol_vfs::Proc,
    fd: i32,
    dst: u64,
    size: u64,
    base: u64,
) -> Result<i64> {
    if fs.fstat(p, fd)?.file_type() != S_IFDIR {
        return Err(Errno::EINVAL.into());
    }
    let start = fs.lseek(p, fd, 0, SEEK_CUR)?;
    let mut path = [0; PATH_MAX];
    let len = fs.getpath(p, fd, &mut path)?;
    let mut data = [0u8; 8192];
    let extended = size >= 1024;
    let payload = if extended { size - 4 } else { size };
    let cap = data.len().min(payload as usize);
    let mut index = 0i64;
    let mut used = 0usize;
    let mut next = start;
    let mut more = false;
    let mut error = None;
    let mut emit = |name: &[u8]| {
        index += 1;
        if index <= start || more || error.is_some() {
            return;
        }
        let reclen = (21 + name.len() + 1 + 7) & !7;
        if reclen > cap - used {
            more = true;
            return;
        }
        let stat = match fs.stat(p, fd, name, false) {
            Ok(stat) => stat,
            Err(e) => {
                error = Some(e);
                return;
            }
        };
        let row = &mut data[used..used + reclen];
        row[..8].copy_from_slice(&stat.ino.to_le_bytes());
        row[8..16].copy_from_slice(&index.to_le_bytes());
        row[16..18].copy_from_slice(&(reclen as u16).to_le_bytes());
        row[18..20].copy_from_slice(&(name.len() as u16).to_le_bytes());
        row[20] = (stat.file_type() >> 12) as u8;
        row[21..21 + name.len()].copy_from_slice(name);
        used += reclen;
        next = index;
    };
    emit(b".");
    emit(b"..");
    fs.for_each_entry(p, &path[..len], |name, _| emit(name))?;
    if let Some(e) = error {
        return Err(e);
    }
    if used == 0 && more {
        return Err(Errno::EINVAL.into());
    }
    let flags = u32::from(!more).to_le_bytes();
    if !copy(dst, &data[..used])
        || !copy(base, &start.to_le_bytes())
        || (extended
            && !dst
                .checked_add(payload)
                .is_some_and(|end| copy(end, &flags)))
    {
        return Ok(-14);
    }
    if used != 0 {
        // Commit only complete records after all outputs reached the guest.
        fs.lseek(p, fd, next, SEEK_SET)?;
    }
    Ok(used as i64)
}
