//! Darwin fsetattrlist (timestamps only), renameat and renameatx_np.
use super::{Files, Guest, Local, UserMem};
use tirol_net::abi::errno::{EFAULT, EINVAL, ENOTSUP};
use tirol_vfs::{
    consts::{AT_FDCWD, PATH_MAX},
    stat::Timespec,
    Error,
};

fn status(error: Error) -> i64 {
    match error {
        Error::Errno(e) => -i64::from(e.code()),
        Error::Console(_) | Error::Unsupported(_) => -i64::from(ENOTSUP),
    }
}

fn path(addr: u64, buf: &mut [u8; PATH_MAX]) -> Result<&[u8], i64> {
    for i in 0..buf.len() {
        if !Guest.copyin(addr.saturating_add(i as u64), &mut buf[i..=i]) {
            return Err(-i64::from(EFAULT));
        }
        if buf[i] == 0 {
            return Ok(&buf[..i]);
        }
    }
    Err(-63) // ENAMETOOLONG
}

fn directory(local: &Local, fd: u64, path: &[u8]) -> Result<i32, i64> {
    if path.starts_with(b"/") || fd as i32 == AT_FDCWD {
        return Ok(AT_FDCWD);
    }
    // Same K06 guest-to-F01 descriptor translation as fstatat.
    Ok(local.file_handle(fd as i32)? as i32)
}

fn times(files: &mut Files, r: &[u64; 8]) -> Result<i64, i64> {
    let fd = files.unix.file_handle(r[0] as i32)? as i32;
    let mut attrs = [0; 24];
    if !Guest.copyin(r[1], &mut attrs) {
        return Err(-i64::from(EFAULT));
    }
    let mask = u32::from_le_bytes(attrs[4..8].try_into().unwrap());
    if attrs[..4] != 5u32.to_le_bytes()
        || attrs[8..] != [0; 16]
        || mask & !0x1400 != 0
        || r[4] as u32 != 0
    {
        return Err(-i64::from(ENOTSUP));
    }
    let len = 16 * mask.count_ones() as usize;
    if r[3] != len as u64 {
        return Err(-i64::from(EINVAL));
    }
    let mut buf = [0; 32];
    if !Guest.copyin(r[2], &mut buf[..len]) {
        return Err(-i64::from(EFAULT));
    }
    let mut records = buf[..len].chunks_exact(16);
    let mut read = |bit| {
        (mask & bit != 0).then(|| {
            let b = records.next().unwrap();
            Timespec {
                sec: i64::from_le_bytes(b[..8].try_into().unwrap()),
                nsec: i64::from_le_bytes(b[8..].try_into().unwrap()),
            }
        })
    };
    let modified = read(0x400);
    let access = read(0x1000);
    let (fs, p) = files.task();
    fs.set_file_times(p, fd, access, modified).map_err(status)?;
    Ok(0)
}

pub(super) fn call(files: &mut Files, nr: u64, r: &[u64; 8]) -> Result<i64, i64> {
    if nr == 229 {
        return times(files, r);
    }
    let flags = if nr == 488 { r[4] as u32 } else { 0 };
    const EXCL: u32 = 4;
    if flags & !EXCL != 0 {
        return Err(-i64::from(ENOTSUP));
    }
    let mut a = [0; PATH_MAX];
    let mut b = [0; PATH_MAX];
    let src = path(r[1], &mut a)?;
    let dst = path(r[3], &mut b)?;
    let from = directory(&files.unix, r[0], src)?;
    let to = directory(&files.unix, r[2], dst)?;
    let (fs, p) = files.task();
    // No guest execution or other writer while the VFS is exclusively borrowed.
    if flags == EXCL {
        fs.stat(p, from, src, false).map_err(status)?;
        match fs.stat(p, to, dst, false) {
            Ok(_) => return Err(-17), // EEXIST, including dangling symlinks
            Err(Error::Errno(tirol_vfs::Errno::ENOENT)) => {}
            Err(e) => return Err(status(e)),
        }
    }
    fs.rename(p, from, src, to, dst).map_err(status)?;
    Ok(0)
}
