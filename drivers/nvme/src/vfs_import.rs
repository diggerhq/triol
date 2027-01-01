//! Exposes the NVMe disk to F01's VFS: a file read from the ESP (after its chain has been
//! checked, see `fat`) becomes a regular file in a `tirol_vfs::Vfs`.
//!
//! F01's VFS is an in-memory filesystem without a block-device mount point, so this is an
//! import, not a mount: the bytes are copied in once. A block-backed vnode layer is a later
//! ticket's job (see README, "Stubs and limits").

use crate::fat::{self, Entry, Fat32};
use crate::BlockIo;
use tirol_vfs::consts::{AT_FDCWD, MAX_FILE, O_CREAT, O_EXCL, O_WRONLY};
use tirol_vfs::{Proc, Vfs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Fat(fat::Error),
    Vfs(tirol_vfs::Error),
    /// Larger than F01's per-file limit.
    TooBig(u32),
    /// The VFS accepted fewer bytes than the file holds.
    ShortWrite {
        wrote: u64,
        want: u64,
    },
}

/// Create `dst` (which must not exist) in `vfs` with the bytes of `e`, mode 0444.
pub fn import<D: BlockIo>(
    fs: &Fat32,
    d: &mut D,
    e: &Entry,
    vfs: &mut Vfs,
    p: &mut Proc,
    dst: &[u8],
) -> Result<u64, Error> {
    if u64::from(e.size) > MAX_FILE {
        return Err(Error::TooBig(e.size));
    }
    // Nothing is created unless the whole chain checks out.
    fs.check_chain(d, e).map_err(Error::Fat)?;
    let fd = vfs
        .open(p, AT_FDCWD, dst, O_CREAT | O_EXCL | O_WRONLY, 0o444)
        .map_err(Error::Vfs)?;
    let mut wrote = 0u64;
    let mut werr = None;
    let r = fs.read_file(d, e, |chunk| {
        if werr.is_some() {
            return;
        }
        match vfs.write(p, fd, chunk) {
            Ok(n) => wrote += n as u64,
            Err(x) => werr = Some(x),
        }
    });
    let c = vfs.close(p, fd);
    let n = r.map_err(Error::Fat)?;
    if let Some(x) = werr {
        return Err(Error::Vfs(x));
    }
    c.map_err(Error::Vfs)?;
    if wrote != n {
        return Err(Error::ShortWrite { wrote, want: n });
    }
    Ok(n)
}
