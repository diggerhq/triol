//! F01 operations for the single-task hardware page-table harness.
use super::Files;
use tirol_vfs::{consts::*, Errno, Error, Result, Slot};

#[cfg(feature = "loopback-hosts")]
#[path = "hosts.rs"]
mod hosts;

#[cfg(any(feature = "sample-files", feature = "loopback-hosts"))]
#[no_mangle]
pub extern "C" fn c05_seed(files: &mut Files) -> u32 {
    #[cfg(feature = "loopback-hosts")]
    {
        let (fs, p) = files.task();
        if hosts::seed(fs, p).is_err() {
            return 1;
        }
    }
    #[cfg(feature = "sample-files")]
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
    #[cfg(feature = "sample-files")]
    if seed(files).is_err() {
        return 1;
    }
    0
}

extern "C" {
    #[cfg(feature = "single-child")]
    fn c05_catalog_id(path: *const u8, len: usize) -> i64;
    #[cfg(feature = "serial-stdin")]
    fn c05_serial_read(dst: u64) -> i64;
    fn c05_copyout(dst: u64, src: *const u8, len: usize) -> u32;
}

fn copy(dst: u64, data: &[u8]) -> bool {
    // SAFETY: C validates the user range, reads exactly this borrowed slice
    // synchronously and retains no pointer. EL0 is stopped throughout.
    data.is_empty() || unsafe { c05_copyout(dst, data.as_ptr(), data.len()) == 0 }
}

fn serve(files: &mut Files, args: &[u64; 6], path: &[u8]) -> Result<i64> {
    let [nr, a, b, c, d, opts] = *args;
    let (fs, p) = files.task();
    let fd = a as i32;
    #[cfg(feature = "single-child")]
    if matches!(nr, 5 | 398 | 33 | 338 | 340 | 470) && path.starts_with(b"/") {
        // SAFETY: path is the checked kernel copy. Lookup reads only len bytes
        // synchronously and retains no pointer. Catalog slots are immutable.
        let id = unsafe { c05_catalog_id(path.as_ptr(), path.len()) };
        if id > 0 {
            if matches!(nr, 5 | 398) {
                return Ok(-13); // execute-only catalog
            }
            if nr == 33 {
                return Ok(match b as u32 {
                    0 | 1 => 0,   // F_OK, X_OK
                    2..=7 => -13, // no byte stream or writable inode
                    _ => -22,
                });
            }
            if nr == 470 && d as u32 & !AT_SYMLINK_NOFOLLOW != 0 {
                return Err(Error::Unsupported("stat_flags"));
            }
            let stat = tirol_vfs::Stat {
                dev: 3,
                ino: id as u64,
                mode: S_IFREG | 0o111,
                nlink: 1,
                blksize: 4096,
                ..Default::default()
            };
            return Ok(if copy(if nr == 470 { c } else { b }, &stat.encode()) {
                0
            } else {
                -14
            });
        }
    }
    let stat = match nr {
        #[cfg(feature = "unix")]
        10 => return fs.unlink(p, AT_FDCWD, path).map(|()| 0),
        #[cfg(feature = "single-child")]
        33 => {
            fs.exists(p, path)?;
            return Ok(match b as u32 {
                0 => 0,
                1 => -13,
                _ => -78,
            });
        }
        #[cfg(feature = "single-child")]
        4 | 397 => {
            if !matches!(p.slot(fd), Slot::File { .. }) {
                return Err(Errno::EBADF.into());
            }
            return fs.write(p, fd, path).map(|n| n as i64);
        }
        #[cfg(feature = "single-child")]
        42 => {
            let (reader, writer) = fs.pipe(p)?;
            // Both descriptors are bounded by FDS. C returns them in x0/x1.
            return Ok((i64::from(writer) << 32) | i64::from(reader));
        }
        #[cfg(feature = "single-child")]
        12 => return fs.chdir(p, path).map(|()| 0),
        #[cfg(feature = "single-child")]
        41 => return fs.dup(p, fd).map(i64::from),
        #[cfg(feature = "single-child")]
        90 => return fs.dup2(p, fd, b as i32).map(i64::from),
        #[cfg(feature = "single-child")]
        92 | 406 if b as i32 == F_GETPATH => {
            let mut name = [0; PATH_MAX];
            let len = fs.getpath(p, fd, &mut name)?;
            return Ok(if copy(c, &name[..=len]) { 0 } else { -14 });
        }
        #[cfg(feature = "single-child")]
        92 | 406 => return fs.fcntl(p, fd, b as i32, c).map(|n| n as i64),
        60 => return Ok(i64::from(p.set_umask(a as u16))),
        136 => return fs.mkdir(p, AT_FDCWD, path, b as u32).map(|()| 0),
        199 => {
            if matches!(p.slot(fd), Slot::Console(_)) {
                return Ok(-29); // ESPIPE
            }
            return fs.lseek(p, fd, b as i64, c as i32);
        }
        54 => {
            use tirol_tty::{consts::FIONREAD, errno::ENOTTY};
            // Raw serial input and captured streams have no line discipline. In
            // particular, TIOCGETA must not make isatty report success.
            return match p.slot(fd) {
                Slot::Free => Err(Errno::EBADF.into()),
                #[cfg(feature = "serial-stdin")]
                Slot::Console(0) => Ok(-i64::from(ENOTTY)),
                Slot::Console(_) if b == u64::from(FIONREAD) => {
                    Ok(if copy(c, &0i32.to_le_bytes()) { 0 } else { -14 })
                }
                _ => Ok(-i64::from(ENOTTY)),
            };
        }
        461 => return bulk(fs, p, fd, path, c, d, opts),
        344 => return entries(fs, p, fd, b, c, d),
        5 | 398 => {
            #[cfg(not(any(feature = "single-child", feature = "unix")))]
            if b as u32 & !(O_CLOEXEC | O_DIRECTORY | O_NONBLOCK) != 0 {
                return Err(Error::Unsupported("open_flags"));
            }
            return fs
                .open(p, AT_FDCWD, path, b as u32, c as u32)
                .map(i64::from);
        }
        153 | 414 => {
            if c > i32::MAX as u64 {
                return Err(Errno::EINVAL.into());
            }
            if matches!(p.slot(fd), Slot::Console(_)) {
                return Err(Errno::ESPIPE.into());
            }
            // Like read, allow a short transfer. Never update the open file offset.
            let mut buf = [0; 4096];
            let n = fs.pread(p, fd, &mut buf[..4096.min(c as usize)], d as i64)?;
            return Ok(if n == 0 || copy(b, &buf[..n]) {
                n as i64
            } else {
                -14
            });
        }
        3 | 396 => {
            if c > i32::MAX as u64 {
                return Err(Errno::EINVAL.into());
            }
            if matches!(p.slot(fd), Slot::Console(0)) {
                #[cfg(feature = "serial-stdin")]
                if c != 0 {
                    // SAFETY: EL0 is stopped. The harness validates dst before
                    // receiving one byte and retains no guest pointer.
                    return Ok(unsafe { c05_serial_read(b) });
                }
                return Ok(0);
            }
            let mut buf = [0; 4096];
            #[cfg(feature = "single-child")]
            if fs.is_pipe(p, fd) {
                let n = fs.pipe_peek(p, fd, &mut buf[..4096.min(c as usize)])?;
                if !copy(b, &buf[..n]) {
                    return Ok(-14);
                }
                fs.pipe_consume(p, fd, n)?;
                return Ok(n as i64);
            }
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
        346 => {
            use tirol_vfs_darwin::{statfs, Case, VolInfo};
            let stat = fs.fstat(p, fd)?;
            if stat.file_type() == S_IFIFO {
                return Err(Error::Unsupported("pipe_statfs"));
            }
            let root = VolInfo {
                name: b"root",
                mount_on: b"/",
                mount_from: b"ram",
                fsid: [DEV, statfs::FSTYPE as i32],
                root: true,
            };
            let record = statfs::encode_volume(fs, root, Case::Sensitive, false);
            return Ok(if copy(b, &record) { 0 } else { -14 });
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
    args: &[u64; 6],
    path: &[u8; PATH_MAX],
    len: usize,
) -> i64 {
    let Some(path) = path.get(..len) else {
        return -63;
    };
    #[cfg(feature = "unix")]
    let mapped = match files.unix.translate(*args) {
        Ok(mapped) => mapped,
        Err(e) => return e,
    };
    #[cfg(feature = "unix")]
    let args = &mapped;
    match serve(files, args, path) {
        #[cfg(feature = "unix")]
        Ok(h) if matches!(args[0], 5 | 398) => files
            .unix
            .install_file(h as u32, args[2] as u32 & O_CLOEXEC != 0),
        Ok(n) => n,
        Err(Error::Errno(e)) => -i64::from(e.code()),
        Err(Error::Console(_)) | Err(Error::Unsupported(_)) => -78,
    }
}

// New directories append to the namespace. Use creation-order indices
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

// K05 bulk wire format over the same F01 tree as getdirentries64.
// Support returned attributes, name, device, vnode type, file ID and
// optional file link count. Directory records omit the file group.
fn bulk(
    fs: &mut tirol_vfs::Vfs,
    p: &mut tirol_vfs::Proc,
    fd: i32,
    attrs: &[u8],
    dst: u64,
    size: u64,
    opts: u64,
) -> Result<i64> {
    const COMMON: u32 = 0x80000000 | 1 | 2 | 8 | 0x02000000;
    if attrs.len() != 24
        || attrs[..2] != 5u16.to_le_bytes()
        || attrs[8..16] != [0; 8]
        || attrs[20..] != [0; 4]
        || attrs[4..8] != COMMON.to_le_bytes()
        || attrs[16] > 1
        || attrs[17..20] != [0; 3]
        || opts & !8 != 0
    {
        return Err(Errno::EINVAL.into());
    }
    if fs.fstat(p, fd)?.file_type() != S_IFDIR {
        return Err(Errno::ENOTDIR.into());
    }
    let start = fs.lseek(p, fd, 0, SEEK_CUR)?;
    let mut path = [0; PATH_MAX];
    let len = fs.getpath(p, fd, &mut path)?;
    let mut buf = [0u8; 8192];
    let cap = buf.len().min(size as usize);
    let mut used = 0;
    let mut count = 0;
    let mut idx = 0;
    let mut full = false;
    let mut error = None;
    fs.for_each_entry(p, &path[..len], |name, kind| {
        idx += 1;
        if idx <= start || full || error.is_some() {
            return;
        }
        let ty: u32 = match kind {
            tirol_vfs::Kind::File => 1,
            tirol_vfs::Kind::Dir => 2,
            tirol_vfs::Kind::Symlink => 5,
            tirol_vfs::Kind::Free => {
                error = Some(Errno::EINVAL.into());
                return;
            }
        };
        let links = attrs[16] == 1 && ty != 2;
        let fixed = if links { 52usize } else { 48 };
        let length = (fixed + name.len() + 1 + 7) & !7;
        if length > cap - used {
            full = true;
            return;
        }
        let st = match fs.stat(p, fd, name, false) {
            Ok(st) => st,
            Err(e) => {
                error = Some(e);
                return;
            }
        };
        let row = &mut buf[used..used + length];
        row[..4].copy_from_slice(&(length as u32).to_le_bytes());
        row[4..8].copy_from_slice(&COMMON.to_le_bytes());
        row[16] = u8::from(links);
        row[24..28].copy_from_slice(&((fixed - 24) as u32).to_le_bytes());
        row[28..32].copy_from_slice(&((name.len() + 1) as u32).to_le_bytes());
        row[32..36].copy_from_slice(&st.dev.to_le_bytes());
        row[36..40].copy_from_slice(&ty.to_le_bytes());
        row[40..48].copy_from_slice(&st.ino.to_le_bytes());
        if links {
            row[48..52].copy_from_slice(&u32::from(st.nlink).to_le_bytes());
        }
        row[fixed..fixed + name.len()].copy_from_slice(name);
        used += length;
        count += 1;
    })?;
    if let Some(e) = error {
        return Err(e);
    }
    if count == 0 {
        return Ok(if full { -34 } else { 0 });
    }
    if !copy(dst, &buf[..used]) {
        return Ok(-14);
    }
    fs.lseek(p, fd, count, SEEK_CUR)?;
    Ok(count)
}

/// C passes a checked, aligned kernel copy of the numeric MIB and length.
/// The guest CPU is stopped until the last copyout returns.
#[no_mangle]
pub extern "C" fn c05_sysctl(
    mib: &[i32; 12],
    args: &[u64; 6],
    oldlen: u64,
    ctr: u64,
    hz: u64,
) -> u32 {
    use tirol_vmapi::{platform, sysctl};
    let [_, count, old, lenp, new, _] = *args;
    let platform = platform::Platform {
        page_shift: 14,
        ncpu: 1,
        memsize: 512 << 20,
        dcache_line: platform::dcache_line(ctr),
        counter_hz: hz,
    };
    let value = sysctl::by_mib(&mib[..count as u32 as usize], &platform);
    if matches!(value, Err(tirol_vmapi::Fail::Unsupported { .. })) {
        return 78; // retain the harness ENOSYS refusal for unsupported MIBs
    }
    let reply = sysctl::negotiate(
        value,
        old != 0,
        oldlen.min(u32::MAX as u64) as usize,
        new != 0,
    );
    if let Some(data) = reply.copy {
        if !copy(old, data.as_slice()) {
            return 14;
        }
    }
    if let Some(len) = reply.oldlen {
        if lenp != 0 && !copy(lenp, &len.to_le_bytes()) {
            return 14;
        }
    }
    reply.result.err().map_or(0, |e| e.errno() as u32)
}
