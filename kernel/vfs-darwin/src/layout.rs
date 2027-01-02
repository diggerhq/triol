//! A firmlinks-free Darwin layout on a guest root volume.
//!
//! On macOS 10.15+ the root is a sealed system volume and /Applications, /Users and others
//! are firmlinks into /System/Volumes/Data. Here everything is one writable volume, so the
//! same paths are plain directories and there is no /System/Volumes/Data. The classic BSD
//! symbolic links (/tmp, /var, /etc into /private) are kept because programs read them.
//! Host shares (virtio-fs) mount under /Volumes; the driver is a child ticket (README).

use crate::err::Result;
use crate::fs::{DProc, DarwinFs};
use tirol_vfs::consts::AT_FDCWD;

/// Directories created, in order, with their permissions.
pub const DIRS: &[(&[u8], u32)] = &[
    (b"/Applications", 0o775),
    (b"/Library", 0o755),
    (b"/System", 0o755),
    (b"/System/Library", 0o755),
    (b"/Users", 0o755),
    (b"/Users/Shared", 0o1777),
    (b"/Volumes", 0o755),
    (b"/private", 0o755),
    (b"/private/etc", 0o755),
    (b"/private/tmp", 0o1777),
    (b"/private/var", 0o755),
    (b"/dev", 0o555),
    (b"/dev/fd", 0o555),
];

/// Symbolic links created (target, path).
pub const LINKS: &[(&[u8], &[u8])] = &[
    (b"private/tmp", b"/tmp"),
    (b"private/var", b"/var"),
    (b"private/etc", b"/etc"),
    (b"fd/0", b"/dev/stdin"),
    (b"fd/1", b"/dev/stdout"),
    (b"fd/2", b"/dev/stderr"),
];

/// Creates the layout on an empty volume.
pub fn populate(fs: &mut DarwinFs, p: &mut DProc) -> Result<()> {
    let old = p.p.set_umask(0);
    let r = (|| {
        for (path, mode) in DIRS {
            fs.mkdir(p, AT_FDCWD, path, *mode)?;
        }
        for (target, path) in LINKS {
            fs.symlink(p, target, AT_FDCWD, path)?;
        }
        Ok(())
    })();
    p.p.set_umask(old);
    r
}
