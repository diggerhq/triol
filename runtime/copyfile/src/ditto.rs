//! ditto-style helpers for Foundation, with no archive library: copying a tree with its
//! metadata, and moving metadata into and out of `__MACOSX/._name` AppleDouble files the way
//! ditto does for zip archives (`--sequesterRsrc`).
//!
//! Each helper is built only from [`copyfile`] and [`removefile`].

use crate::copy::{copyfile, State};
use crate::flags::*;
use crate::remove::removefile;
use crate::sys::*;
use alloc::vec::Vec;

/// The directory ditto sequesters metadata into.
pub const MACOSX: &[u8] = b"__MACOSX";

/// `ditto src dst`: a file goes to `dst` (or into it when `dst` is a directory); a
/// directory's contents are merged into `dst`, which is created when missing and then takes
/// the source directory's metadata. Data, xattrs, resource forks and stat are carried.
pub fn ditto<S: Sys + ?Sized>(
    sys: &mut S,
    src: &[u8],
    dst: &[u8],
    mut state: Option<&mut State<'_>>,
) -> Result<()> {
    let s = sys.stat(src, false)?;
    let d = match sys.stat(dst, true) {
        Ok(d) => Some(d),
        Err(Error::Errno(errno::ENOENT)) => None,
        Err(e) => return Err(e),
    };
    let dst_dir = d.is_some_and(|d| d.kind() == S_IFDIR);
    if s.kind() != S_IFDIR {
        let target = if dst_dir {
            let name = src.rsplit(|c| *c == b'/').next().unwrap_or(src);
            join(dst, name)
        } else {
            dst.to_vec()
        };
        if sys.stat(&target, false).is_ok() {
            remove(sys, &target)?;
        }
        copyfile(sys, src, &target, state, COPYFILE_ALL | COPYFILE_NOFOLLOW)?;
        return Ok(());
    }
    if d.is_none() {
        copyfile(
            sys,
            src,
            dst,
            state,
            COPYFILE_RECURSIVE | COPYFILE_ALL | COPYFILE_NOFOLLOW,
        )?;
        return Ok(());
    }
    if !dst_dir {
        return err(errno::ENOTDIR);
    }
    for name in sys.readdir(src)? {
        let child = join(src, &name);
        copyfile(
            sys,
            &child,
            dst,
            state.as_deref_mut(),
            COPYFILE_RECURSIVE | COPYFILE_ALL | COPYFILE_NOFOLLOW,
        )?;
    }
    copyfile(
        sys,
        src,
        dst,
        state,
        COPYFILE_XATTR | COPYFILE_STAT | COPYFILE_NOFOLLOW,
    )?;
    Ok(())
}

/// Every path under `root` (not `root` itself), relative to it, in walk order, with whether
/// it is a directory. Symlinks are not followed.
pub fn walk<S: Sys + ?Sized>(sys: &mut S, root: &[u8]) -> Result<Vec<(Vec<u8>, bool)>> {
    let mut out = Vec::new();
    let mut stack: Vec<Vec<u8>> = alloc::vec![Vec::new()];
    while let Some(rel) = stack.pop() {
        let dir = if rel.is_empty() {
            root.to_vec()
        } else {
            join(root, &rel)
        };
        let names = sys.readdir(&dir)?;
        // Pushed in reverse so the walk visits names in listing order.
        let mut subdirs = Vec::new();
        for n in names {
            let r = if rel.is_empty() { n } else { join(&rel, &n) };
            let isdir = sys.stat(&join(root, &r), false)?.kind() == S_IFDIR;
            out.push((r.clone(), isdir));
            if isdir {
                subdirs.push(r);
            }
        }
        stack.extend(subdirs.into_iter().rev());
    }
    Ok(out)
}

/// `dir/._name` for `dir/name`.
fn dot_underscore(rel: &[u8]) -> Vec<u8> {
    match rel.iter().rposition(|c| *c == b'/') {
        Some(i) => {
            let mut v = rel[..=i].to_vec();
            v.extend_from_slice(b"._");
            v.extend_from_slice(&rel[i + 1..]);
            v
        }
        None => {
            let mut v = b"._".to_vec();
            v.extend_from_slice(rel);
            v
        }
    }
}

fn has_xattrs<S: Sys + ?Sized>(sys: &mut S, path: &[u8], isdir: bool) -> Result<bool> {
    let st = sys.stat(path, false)?;
    let o = if st.kind() == S_IFLNK {
        oflag::O_SYMLINK
    } else {
        0
    };
    let _ = isdir;
    let fd = sys.open(path, oflag::O_RDONLY | o, 0)?;
    let names = xattr_names(sys, fd);
    let _ = sys.close(fd);
    Ok(!names?.is_empty())
}

fn mkdirs<S: Sys + ?Sized>(sys: &mut S, path: &[u8]) -> Result<()> {
    let mut i = 0;
    while i < path.len() {
        let end = path[i + 1..]
            .iter()
            .position(|c| *c == b'/')
            .map_or(path.len(), |p| p + i + 1);
        match sys.mkdir(&path[..end], 0o755) {
            Ok(()) | Err(Error::Errno(errno::EEXIST)) => {}
            Err(e) => return Err(e),
        }
        i = end;
    }
    Ok(())
}

/// `ditto -c --sequesterRsrc` staging: copies the tree under `src` to `dst` with data and stat
/// only, and for each entry that has xattrs (FinderInfo and resource fork included) writes
/// `dst/__MACOSX/<dir>/._<name>` holding them as AppleDouble. `dst` must not exist.
pub fn sequester<S: Sys + ?Sized>(sys: &mut S, src: &[u8], dst: &[u8]) -> Result<()> {
    copyfile(
        sys,
        src,
        dst,
        None,
        COPYFILE_RECURSIVE | COPYFILE_DATA | COPYFILE_STAT | COPYFILE_NOFOLLOW | COPYFILE_EXCL,
    )?;
    let mac = join(dst, MACOSX);
    for (rel, isdir) in walk(sys, src)? {
        let from = join(src, &rel);
        if !has_xattrs(sys, &from, isdir)? {
            continue;
        }
        let to = join(&mac, &dot_underscore(&rel));
        if let Some(i) = to.iter().rposition(|c| *c == b'/') {
            mkdirs(sys, &to[..i])?;
        }
        copyfile(
            sys,
            &from,
            &to,
            None,
            COPYFILE_PACK | COPYFILE_XATTR | COPYFILE_NOFOLLOW_SRC,
        )?;
    }
    Ok(())
}

/// `ditto -x --sequesterRsrc` finishing: applies each `dir/__MACOSX/<d>/._<name>` to
/// `dir/<d>/<name>` and removes `__MACOSX`. An AppleDouble file whose target is missing is
/// dropped, as ditto drops it.
pub fn unsequester<S: Sys + ?Sized>(sys: &mut S, dir: &[u8]) -> Result<()> {
    let mac = join(dir, MACOSX);
    match sys.stat(&mac, false) {
        Ok(s) if s.kind() == S_IFDIR => {}
        Ok(_) => return err(errno::ENOTDIR),
        Err(Error::Errno(errno::ENOENT)) => return Ok(()),
        Err(e) => return Err(e),
    }
    for (rel, isdir) in walk(sys, &mac)? {
        if isdir {
            continue;
        }
        let (head, name) = match rel.iter().rposition(|c| *c == b'/') {
            Some(i) => (&rel[..=i], &rel[i + 1..]),
            None => (&rel[..0], &rel[..]),
        };
        let Some(base) = name.strip_prefix(b"._") else {
            continue;
        };
        let mut target_rel = head.to_vec();
        target_rel.extend_from_slice(base);
        let target = join(dir, &target_rel);
        if sys.stat(&target, false).is_err() {
            continue;
        }
        copyfile(
            sys,
            &join(&mac, &rel),
            &target,
            None,
            COPYFILE_UNPACK | COPYFILE_NOFOLLOW | COPYFILE_ACL | COPYFILE_XATTR,
        )?;
    }
    removefile(sys, &mac, None, REMOVEFILE_RECURSIVE)
}
