//! copyfile(3) and fcopyfile(3): data, extended attributes, metadata, AppleDouble pack and
//! unpack, clones and recursive copies.
//!
//! Behaviour follows the documented interface and the observable order of Apple's APSL-2.0
//! copyfile (read for facts; this is an original implementation). Known differences are in
//! README.md under "Divergences".

use crate::appledouble as ad;
use crate::flags::*;
use crate::sys::*;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// What a status callback sees (`copyfile_state_get` values it would read).
pub struct Info<'a> {
    pub src: &'a [u8],
    pub dst: &'a [u8],
    /// COPYFILE_STATE_XATTRNAME during COPYFILE_COPY_XATTR.
    pub xattr_name: Option<&'a [u8]>,
    /// COPYFILE_STATE_COPIED.
    pub copied: u64,
}

/// `(what, stage, info) -> COPYFILE_CONTINUE | COPYFILE_SKIP | COPYFILE_QUIT`.
pub type Callback<'a> = dyn FnMut(i32, i32, &Info<'_>) -> i32 + 'a;

/// `copyfile_state_t`: the status callback and what a caller can read back afterwards.
#[derive(Default)]
pub struct State<'a> {
    pub status: Option<Box<Callback<'a>>>,
    /// COPYFILE_STATE_COPIED: data bytes copied by the last call.
    pub copied: u64,
    /// COPYFILE_STATE_WAS_CLONED.
    pub was_cloned: bool,
}

/// Calls the status callback. QUIT becomes ECANCELED.
fn notify(
    st: &mut Option<&mut State<'_>>,
    what: i32,
    stage: i32,
    src: &[u8],
    dst: &[u8],
    name: Option<&[u8]>,
) -> Result<i32> {
    let Some(s) = st.as_deref_mut() else {
        return Ok(COPYFILE_CONTINUE);
    };
    let copied = s.copied;
    let Some(f) = s.status.as_mut() else {
        return Ok(COPYFILE_CONTINUE);
    };
    let r = f(
        what,
        stage,
        &Info {
            src,
            dst,
            xattr_name: name,
            copied,
        },
    );
    if r == COPYFILE_QUIT {
        return err(errno::ECANCELED);
    }
    Ok(r)
}

fn has_cb(st: &Option<&mut State<'_>>) -> bool {
    st.as_ref().is_some_and(|s| s.status.is_some())
}

/// BSD flags copyfile never copies, and those it keeps as the destination has them.
const UF_TRACKED: u32 = 0x40;
const UF_DATAVAULT: u32 = 0x80;
const UF_HIDDEN: u32 = 0x8000;
const SF_RESTRICTED: u32 = 0x8_0000;
const SF_NOUNLINK: u32 = 0x10_0000;
const OMIT_FLAGS: u32 = UF_TRACKED | SF_RESTRICTED | SF_NOUNLINK | UF_DATAVAULT;
const PRESERVE_FLAGS: u32 = SF_RESTRICTED | SF_NOUNLINK | UF_DATAVAULT;
/// FinderInfo's kIsInvisible bit, in the big-endian flags word at byte 8.
const FINDER_INVISIBLE: u16 = 1 << 14;

/// One copy in progress (the per-call part of `copyfile_state_t`).
struct Job<'s, 'a> {
    st: Option<&'s mut State<'a>>,
    src: &'s [u8],
    dst: &'s [u8],
    flags: u32,
    sb: St,
    src_fd: i32,
    dst_fd: i32,
    forbid_suid: bool,
    make_invisible: bool,
}

impl Job<'_, '_> {
    fn cb(&mut self, what: i32, stage: i32, name: Option<&[u8]>) -> Result<i32> {
        notify(&mut self.st, what, stage, self.src, self.dst, name)
    }

    fn set_copied(&mut self, n: u64) {
        if let Some(s) = self.st.as_deref_mut() {
            s.copied = n;
        }
    }

    fn add_copied(&mut self, n: u64) {
        if let Some(s) = self.st.as_deref_mut() {
            s.copied += n;
        }
    }
}

/// `copyfile(src, dst, state, flags)`. Returns 0, or with COPYFILE_CHECK the flags that
/// would be copied.
pub fn copyfile<S: Sys + ?Sized>(
    sys: &mut S,
    src: &[u8],
    dst: &[u8],
    mut state: Option<&mut State<'_>>,
    mut flags: u32,
) -> Result<u32> {
    if src.is_empty() || dst.is_empty() {
        return err(errno::EINVAL);
    }
    if flags & COPYFILE_PACK != 0 && flags & COPYFILE_UNPACK != 0 {
        return err(errno::EINVAL);
    }
    if let Some(s) = state.as_deref_mut() {
        s.copied = 0;
        s.was_cloned = false;
    }
    if flags & COPYFILE_CHECK == 0 && paths_identical(sys, src, dst) {
        if excl(flags) {
            return err(errno::EEXIST);
        }
        return Ok(0);
    }
    if flags & COPYFILE_RECURSIVE != 0 {
        copytree(sys, src, dst, state, flags)?;
        return Ok(0);
    }
    let mut forbid_suid = false;
    if flags & (COPYFILE_CLONE | COPYFILE_CLONE_FORCE) != 0 {
        if clone(sys, src, dst, flags).is_ok() {
            if let Some(s) = state.as_deref_mut() {
                s.was_cloned = true;
            }
            return Ok(0);
        }
        if flags & COPYFILE_CLONE_FORCE != 0 {
            return err(errno::ENOTSUP);
        }
        flags |=
            COPYFILE_EXCL | COPYFILE_NOFOLLOW_SRC | COPYFILE_STAT | COPYFILE_XATTR | COPYFILE_DATA;
        flags &= !COPYFILE_CLONE;
        forbid_suid = true;
    }
    if flags & COPYFILE_CHECK != 0 {
        return check(sys, src, flags);
    }

    // What the destination was before, to put its owner and mode back without STAT.
    let mut dst_before = None;
    let lnk_dst = flags & COPYFILE_NOFOLLOW_DST != 0
        && sys.stat(dst, false).is_ok_and(|s| s.kind() == S_IFLNK);
    if !lnk_dst {
        if let Ok(s) = sys.stat(dst, true) {
            dst_before = Some(s);
        }
    }
    let created = !lnk_dst && dst_before.is_none();

    let (src_fd, sb, kind) = open_src(sys, src, flags)?;
    let mut job = Job {
        st: state,
        src,
        dst,
        flags,
        sb,
        src_fd,
        dst_fd: -1,
        forbid_suid,
        make_invisible: false,
    };
    let r = open_dst(sys, &job, kind).and_then(|fd| {
        job.dst_fd = fd;
        run(sys, &mut job)
    });
    if r.is_ok() && flags & COPYFILE_STAT == 0 && !created {
        if let Some(b) = dst_before {
            let _ = sys.fchown(job.dst_fd, b.uid, b.gid);
            let _ = sys.fchmod(job.dst_fd, b.mode & 0o7777);
        }
    }
    if job.dst_fd >= 0 {
        let _ = sys.close(job.dst_fd);
    }
    let _ = sys.close(job.src_fd);
    r?;
    if flags & COPYFILE_MOVE != 0 {
        let _ = remove(sys, src);
    }
    Ok(0)
}

/// `fcopyfile(src_fd, dst_fd, state, flags)`: no paths, so no clone, recursion or CHECK.
pub fn fcopyfile<S: Sys + ?Sized>(
    sys: &mut S,
    src_fd: i32,
    dst_fd: i32,
    mut state: Option<&mut State<'_>>,
    flags: u32,
) -> Result<u32> {
    if flags & COPYFILE_PACK != 0 && flags & COPYFILE_UNPACK != 0 {
        return err(errno::EINVAL);
    }
    if flags & COPYFILE_CLONE_FORCE != 0 {
        return err(errno::ENOTSUP);
    }
    if flags & COPYFILE_CHECK != 0 {
        return err(errno::EINVAL);
    }
    if let Some(s) = state.as_deref_mut() {
        s.copied = 0;
        s.was_cloned = false;
    }
    let sb = sys.fstat(src_fd)?;
    let mut job = Job {
        st: state,
        src: b"",
        dst: b"",
        flags: flags & !(COPYFILE_CLONE | COPYFILE_RECURSIVE | COPYFILE_MOVE),
        sb,
        src_fd,
        dst_fd,
        forbid_suid: false,
        make_invisible: false,
    };
    run(sys, &mut job)?;
    Ok(0)
}

fn excl(flags: u32) -> bool {
    flags & COPYFILE_EXCL != 0 && !cfg!(feature = "no-excl")
}

/// Same object: both exist and share device and inode (K05 ids are persistent).
fn paths_identical<S: Sys + ?Sized>(sys: &mut S, src: &[u8], dst: &[u8]) -> bool {
    match (sys.stat(dst, true), sys.stat(src, true)) {
        (Ok(d), Ok(s)) => d.dev == s.dev && d.ino == s.ino,
        _ => false,
    }
}

fn clone<S: Sys + ?Sized>(sys: &mut S, src: &[u8], dst: &[u8], flags: u32) -> Result<()> {
    const CLONE_NOFOLLOW: u32 = 0x1;
    const CLONE_ACL: u32 = 0x4;
    let mut cf = CLONE_NOFOLLOW;
    if flags & COPYFILE_ACL != 0 {
        cf |= CLONE_ACL;
    }
    let st = sys
        .stat(src, false)
        .map_err(|_| Error::Errno(errno::EINVAL))?;
    if st.kind() != S_IFREG && st.kind() != S_IFLNK {
        return err(errno::EINVAL);
    }
    if flags & COPYFILE_UNLINK != 0 {
        match remove(sys, dst) {
            Ok(()) | Err(Error::Errno(errno::ENOENT)) => {}
            Err(e) => return Err(e),
        }
    }
    sys.clonefile(src, dst, cf)?;
    if flags & COPYFILE_MOVE != 0 {
        let _ = remove(sys, src);
    }
    Ok(())
}

/// COPYFILE_CHECK: which of XATTR and ACL the source has something for.
fn check<S: Sys + ?Sized>(sys: &mut S, src: &[u8], flags: u32) -> Result<u32> {
    let nofollow = flags & COPYFILE_NOFOLLOW_SRC != 0;
    let st = sys.stat(src, !nofollow)?;
    let o = if st.kind() == S_IFLNK {
        oflag::O_SYMLINK
    } else {
        0
    };
    let fd = sys.open(src, oflag::O_RDONLY | o, 0)?;
    let names = xattr_names(sys, fd);
    let _ = sys.close(fd);
    let names = names?;
    let mut ret = 0;
    if flags & COPYFILE_XATTR != 0 && !names.is_empty() {
        ret |= COPYFILE_XATTR;
    }
    // No ACLs exist on the volumes behind `Sys` (see README, Stubs), so ACL is never set
    // for the ACL itself. Quarantine counts as XATTR, or as ACL without XATTR.
    if names.iter().any(|n| n == XATTR_QUARANTINE_NAME) {
        ret |= if flags & COPYFILE_XATTR != 0 {
            COPYFILE_XATTR
        } else {
            COPYFILE_ACL
        };
    }
    Ok(ret)
}

/// Opens the source, checking it is a regular file, directory or symlink.
fn open_src<S: Sys + ?Sized>(sys: &mut S, src: &[u8], flags: u32) -> Result<(i32, St, u32)> {
    let follow = flags & COPYFILE_NOFOLLOW_SRC == 0;
    let sb = sys.stat(src, follow)?;
    let mut kind = sb.kind();
    let mut o = match kind {
        S_IFLNK => oflag::O_SYMLINK,
        S_IFDIR | S_IFREG => 0,
        _ => return err(errno::ENOTSUP),
    };
    if flags & COPYFILE_PACK != 0 {
        if kind != S_IFLNK {
            o = if follow { 0 } else { oflag::O_NOFOLLOW };
        }
        kind = S_IFREG;
    }
    let fd = sys.open(src, oflag::O_RDONLY | o, 0)?;
    let again = sys.fstat(fd);
    let again = match again {
        Ok(a) => a,
        Err(e) => {
            let _ = sys.close(fd);
            return Err(e);
        }
    };
    if again.dev != sb.dev || again.ino != sb.ino || again.kind() != sb.kind() {
        let _ = sys.close(fd);
        return err(errno::EBADF);
    }
    Ok((fd, sb, kind))
}

/// Creates or opens the destination the way copyfile does for each source kind.
fn open_dst<S: Sys + ?Sized>(sys: &mut S, job: &Job<'_, '_>, kind: u32) -> Result<i32> {
    let flags = job.flags;
    let dst = job.dst;
    let mut of = oflag::O_EXCL | oflag::O_CREAT;
    of |= if flags & COPYFILE_PACK != 0 {
        oflag::O_WRONLY
    } else if flags & COPYFILE_UNPACK != 0 {
        oflag::O_RDONLY
    } else if flags & (COPYFILE_DATA | COPYFILE_DATA_SPARSE) != 0 {
        oflag::O_WRONLY
    } else {
        oflag::O_RDONLY
    };
    if flags & COPYFILE_UNLINK != 0 {
        match remove(sys, dst) {
            Ok(()) | Err(Error::Errno(errno::ENOENT)) => {}
            Err(e) => return Err(e),
        }
    }
    let mut dsrc = 0;
    if flags & COPYFILE_NOFOLLOW_DST != 0 {
        dsrc = oflag::O_NOFOLLOW;
        if sys.stat(dst, false).is_ok_and(|s| s.kind() == S_IFLNK) {
            dsrc = oflag::O_SYMLINK;
        }
    }
    match kind {
        S_IFLNK => {
            let mut buf = alloc::vec![0u8; 1024];
            let n = sys.readlink(job.src, &mut buf)?;
            match sys.symlink(&buf[..n], dst) {
                Ok(()) => {}
                Err(Error::Errno(errno::EEXIST)) if !excl(flags) => {}
                Err(e) => return Err(e),
            }
            sys.open(dst, oflag::O_RDONLY | oflag::O_SYMLINK, 0)
        }
        S_IFDIR => {
            match sys.mkdir(dst, (job.sb.mode & !S_IFMT) | S_IRWXU) {
                Ok(()) => {}
                Err(Error::Errno(errno::EEXIST)) if !excl(flags) => {}
                Err(e) => return Err(e),
            }
            sys.open(dst, oflag::O_RDONLY | dsrc, 0)
        }
        _ => {
            let mode = (job.sb.mode & 0o7777) | S_IWUSR;
            // Each retry drops a flag, so this ends within three rounds.
            loop {
                match sys.open(dst, of | dsrc, mode) {
                    Ok(fd) => return Ok(fd),
                    Err(Error::Errno(errno::EEXIST))
                        if !excl(flags) && of & oflag::O_CREAT != 0 =>
                    {
                        // O_EXCL means nothing without O_CREAT; drop both.
                        of &= !(oflag::O_CREAT | oflag::O_EXCL);
                        if flags & (COPYFILE_PACK | COPYFILE_DATA) != 0 {
                            of |= oflag::O_TRUNC;
                        }
                    }
                    Err(Error::Errno(errno::EISDIR))
                        if of & oflag::O_WRONLY != 0 || of & oflag::O_CREAT != 0 =>
                    {
                        if (excl(flags) || flags & COPYFILE_DATA != 0)
                            && flags & COPYFILE_UNPACK == 0
                        {
                            return err(errno::EISDIR);
                        }
                        of &= !(oflag::O_WRONLY | oflag::O_CREAT | oflag::O_TRUNC | oflag::O_EXCL);
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
}

/// copyfile_internal: the work once both descriptors are open.
fn run<S: Sys + ?Sized>(sys: &mut S, job: &mut Job<'_, '_>) -> Result<()> {
    let flags = job.flags;
    if flags & COPYFILE_PACK != 0 {
        let r = pack(sys, job);
        if r.is_err() && !job.dst.is_empty() {
            let _ = sys.unlink(job.dst);
        }
        return r;
    }
    if flags & COPYFILE_UNPACK != 0 {
        return unpack(sys, job);
    }
    quarantine(sys, job)?;
    if flags & COPYFILE_XATTR != 0 {
        match copy_xattrs(sys, job) {
            Ok(()) | Err(Error::Errno(errno::ENOTSUP | errno::EPERM)) => {}
            Err(e) => return Err(e),
        }
    }
    if flags & (COPYFILE_DATA | COPYFILE_DATA_SPARSE) != 0 {
        if let Err(e) = copy_data(sys, job) {
            if !job.dst.is_empty() {
                let _ = sys.unlink(job.dst);
            }
            return Err(e);
        }
    }
    // COPYFILE_ACL: there is no ACL to carry (README, Stubs); the mode goes with STAT.
    if flags & COPYFILE_STAT != 0 {
        stat(sys, job)?;
    }
    Ok(())
}

/// The source's quarantine goes to every copy, whatever the flags (as copyfile applies its
/// quarantine info). Carried as the raw attribute value; a failure is reported and ignored.
fn quarantine<S: Sys + ?Sized>(sys: &mut S, job: &mut Job<'_, '_>) -> Result<()> {
    let Ok(v) = xattr_get(sys, job.src_fd, XATTR_QUARANTINE_NAME) else {
        return Ok(());
    };
    if sys
        .fsetxattr(job.dst_fd, XATTR_QUARANTINE_NAME, &v)
        .is_err()
    {
        job.cb(
            COPYFILE_COPY_XATTR,
            COPYFILE_ERR,
            Some(XATTR_QUARANTINE_NAME),
        )?;
    }
    Ok(())
}

fn copy_xattrs<S: Sys + ?Sized>(sys: &mut S, job: &mut Job<'_, '_>) -> Result<()> {
    for name in xattr_names(sys, job.dst_fd)? {
        if name != XATTR_QUARANTINE_NAME {
            let _ = sys.fremovexattr(job.dst_fd, &name);
        }
    }
    let mut ret = Ok(());
    for name in xattr_names(sys, job.src_fd)? {
        if name == XATTR_QUARANTINE_NAME {
            continue;
        }
        if job.cb(COPYFILE_COPY_XATTR, COPYFILE_START, Some(&name))? == COPYFILE_SKIP {
            continue;
        }
        let Ok(v) = xattr_get(sys, job.src_fd, &name) else {
            continue;
        };
        job.set_copied(0);
        match sys.fsetxattr(job.dst_fd, &name, &v) {
            Ok(()) => {
                job.set_copied(v.len() as u64);
                job.cb(COPYFILE_COPY_XATTR, COPYFILE_FINISH, Some(&name))?;
            }
            Err(e) => {
                if has_cb(&job.st) {
                    job.cb(COPYFILE_COPY_XATTR, COPYFILE_ERR, Some(&name))?;
                } else {
                    ret = Err(e);
                }
            }
        }
    }
    ret
}

fn copy_data<S: Sys + ?Sized>(sys: &mut S, job: &mut Job<'_, '_>) -> Result<()> {
    if job.sb.kind() != S_IFREG {
        return Ok(());
    }
    job.set_copied(0);
    let mut buf = alloc::vec![0u8; 16 * 1024];
    loop {
        let n = sys.read(job.src_fd, &mut buf)?;
        if n == 0 {
            return Ok(());
        }
        write_all(sys, job.dst_fd, &buf[..n])?;
        job.add_copied(n as u64);
        if job.cb(COPYFILE_COPY_DATA, COPYFILE_PROGRESS, None)? == COPYFILE_SKIP {
            return Ok(());
        }
    }
}

/// copyfile_stat: times, owner, mode, BSD flags, in that order. Failures are ignored, as
/// copyfile ignores them.
fn stat<S: Sys + ?Sized>(sys: &mut S, job: &mut Job<'_, '_>) -> Result<()> {
    let sb = job.sb;
    let mut perms = sb.mode & 0o7777;
    if job.forbid_suid {
        perms &= !(S_ISUID | S_ISGID);
    }
    let fd = job.dst_fd;
    let _ = sys.futimes(fd, sb.atime, sb.mtime);
    let _ = sys.fchown(fd, sb.uid, sb.gid);
    let _ = sys.fchmod(fd, perms);
    let mut want = sb.flags & !OMIT_FLAGS;
    if job.make_invisible {
        want |= UF_HIDDEN;
    }
    let cur = sys.fstat(fd).map(|s| s.flags).unwrap_or(0);
    let _ = sys.fchflags(fd, (want & !PRESERVE_FLAGS) | (cur & PRESERVE_FLAGS));
    Ok(())
}

/// COPYFILE_PACK: the source's FinderInfo, xattrs and resource fork into an AppleDouble file.
fn pack<S: Sys + ?Sized>(sys: &mut S, job: &mut Job<'_, '_>) -> Result<()> {
    let mut finfo = [0u8; ad::FINFO_LEN];
    let mut rsrc = Vec::new();
    let mut attrs = Vec::new();
    if job.flags & COPYFILE_XATTR != 0 {
        let mut names = xattr_names(sys, job.src_fd)?;
        ad::sort_names(&mut names);
        let mut kept = Vec::new();
        for name in names {
            if name != XATTR_FINDERINFO_NAME
                && name != XATTR_RESOURCEFORK_NAME
                && job.cb(COPYFILE_COPY_XATTR, COPYFILE_START, Some(&name))? == COPYFILE_SKIP
            {
                continue;
            }
            kept.push(name);
        }
        let mut has_rsrc = false;
        for name in kept {
            if name == XATTR_FINDERINFO_NAME {
                if job.cb(COPYFILE_COPY_XATTR, COPYFILE_START, Some(&name))? == COPYFILE_SKIP {
                    continue;
                }
                match xattr_get(sys, job.src_fd, &name) {
                    Ok(v) if v.len() == ad::FINFO_LEN => {
                        finfo.copy_from_slice(&v);
                        job.cb(COPYFILE_COPY_XATTR, COPYFILE_FINISH, Some(&name))?;
                    }
                    Ok(_) => {}
                    Err(_) => {
                        job.cb(COPYFILE_COPY_XATTR, COPYFILE_ERR, Some(&name))?;
                    }
                }
            } else if name == XATTR_RESOURCEFORK_NAME {
                has_rsrc = true;
            } else {
                job.set_copied(0);
                job.cb(COPYFILE_COPY_XATTR, COPYFILE_PROGRESS, Some(&name))?;
                let v = match xattr_get(sys, job.src_fd, &name) {
                    Ok(v) => v,
                    Err(_) => {
                        job.cb(COPYFILE_COPY_XATTR, COPYFILE_ERR, Some(&name))?;
                        Vec::new()
                    }
                };
                if !v.is_empty() {
                    job.cb(COPYFILE_COPY_XATTR, COPYFILE_FINISH, Some(&name))?;
                }
                attrs.push((name, v));
            }
        }
        if has_rsrc {
            let name = XATTR_RESOURCEFORK_NAME;
            if job.cb(COPYFILE_COPY_XATTR, COPYFILE_START, Some(name))? != COPYFILE_SKIP {
                rsrc = xattr_get(sys, job.src_fd, name)?;
                job.cb(COPYFILE_COPY_XATTR, COPYFILE_FINISH, Some(name))?;
            }
        }
    }
    let file = ad::pack(&finfo, &attrs, &rsrc)?;
    write_all(sys, job.dst_fd, &file)?;
    stat(sys, job)
}

/// COPYFILE_UNPACK: an AppleDouble source applied to the destination's metadata.
fn unpack<S: Sys + ?Sized>(sys: &mut S, job: &mut Job<'_, '_>) -> Result<()> {
    let file = read_all(sys, job.src_fd)?;
    let u = ad::unpack(&file)?;
    for name in xattr_names(sys, job.dst_fd)? {
        let _ = sys.fremovexattr(job.dst_fd, &name);
    }
    let mut acl = None;
    for (name, v) in &u.attrs {
        if name == XATTR_SECURITY_NAME {
            if !v.is_empty() {
                acl = Some(v);
            }
            continue;
        }
        if name != XATTR_QUARANTINE_NAME {
            job.set_copied(0);
            job.cb(COPYFILE_COPY_XATTR, COPYFILE_START, Some(name))?;
        }
        match sys.fsetxattr(job.dst_fd, name, v) {
            Ok(()) => {
                job.set_copied(v.len() as u64);
                job.cb(COPYFILE_COPY_XATTR, COPYFILE_FINISH, Some(name))?;
            }
            Err(e) => {
                if has_cb(&job.st) {
                    job.cb(COPYFILE_COPY_XATTR, COPYFILE_ERR, Some(name))?;
                } else {
                    return Err(e);
                }
            }
        }
    }
    if let Some(fi) = u.finfo {
        let name = XATTR_FINDERINFO_NAME;
        if job.cb(COPYFILE_COPY_XATTR, COPYFILE_START, Some(name))? != COPYFILE_SKIP {
            if let Err(e) = sys.fsetxattr(job.dst_fd, name, &fi) {
                job.cb(COPYFILE_COPY_XATTR, COPYFILE_ERR, Some(name))?;
                return Err(e);
            }
            job.cb(COPYFILE_COPY_XATTR, COPYFILE_FINISH, Some(name))?;
            if u16::from_be_bytes([fi[8], fi[9]]) & FINDER_INVISIBLE != 0 {
                job.make_invisible = true;
            }
        }
    }
    if let Some(r) = &u.rsrc {
        let name = XATTR_RESOURCEFORK_NAME;
        if job.cb(COPYFILE_COPY_XATTR, COPYFILE_START, Some(name))? != COPYFILE_SKIP {
            if let Err(e) = sys.fsetxattr(job.dst_fd, name, r) {
                job.cb(COPYFILE_COPY_XATTR, COPYFILE_ERR, Some(name))?;
                return Err(e);
            }
            job.cb(COPYFILE_COPY_XATTR, COPYFILE_FINISH, Some(name))?;
        }
    }
    if acl.is_some() {
        // Applying an ACL needs acl_from_text and an ACL store; neither exists yet.
        return unsupported(sys, "copyfile_unpack_acl");
    }
    if job.flags & COPYFILE_STAT != 0 {
        stat(sys, job)?;
    }
    Ok(())
}

// ----- COPYFILE_RECURSIVE

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ev {
    /// A directory before its contents.
    D,
    /// A directory after its contents (or after a skip).
    Dp,
    /// A file or anything not a directory or symlink.
    F,
    Sl,
}

/// copytree: an fts-order walk of `src`. Symlinks are copied in a second pass, after every
/// directory and file, so a link never stands where a directory is about to be made.
fn copytree<S: Sys + ?Sized>(
    sys: &mut S,
    src: &[u8],
    dst: &[u8],
    mut state: Option<&mut State<'_>>,
    flags: u32,
) -> Result<()> {
    if flags
        & (COPYFILE_MOVE
            | COPYFILE_UNLINK
            | COPYFILE_CHECK
            | COPYFILE_PACK
            | COPYFILE_UNPACK
            | COPYFILE_CLONE_FORCE)
        != 0
    {
        return err(errno::EINVAL);
    }
    let f = flags
        & (COPYFILE_ALL
            | COPYFILE_NOFOLLOW
            | COPYFILE_VERBOSE
            | COPYFILE_EXCL
            | COPYFILE_CLONE
            | COPYFILE_DATA_SPARSE);
    let sst = sys.stat(src, f & COPYFILE_NOFOLLOW_SRC == 0)?;
    let srcisdir = sst.kind() == S_IFDIR;
    let dstisdir = match sys.stat(dst, f & COPYFILE_NOFOLLOW_DST == 0) {
        Ok(d) => d.kind() == S_IFDIR,
        Err(Error::Errno(errno::ENOENT)) => false,
        Err(e) => return Err(e),
    };
    // Destination of each source path: dst + sep + path[offset..].
    let (sep, offset): (&[u8], usize) = if dstisdir {
        let o = src.iter().rposition(|c| *c == b'/').map_or(0, |i| i + 1);
        (b"/", o)
    } else {
        let mut o = src.len();
        if srcisdir && src.ends_with(b"/") {
            o -= 1;
        }
        (b"", o)
    };
    let follow_root = flags & (COPYFILE_NOFOLLOW_SRC | COPYFILE_CLONE) == 0;
    let mut t = Tree {
        dst,
        sep,
        offset,
        f,
    };
    for pass in 0..2 {
        match t.walk(sys, &mut state, src, follow_root, pass) {
            Ok(()) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

struct Tree<'d> {
    dst: &'d [u8],
    sep: &'d [u8],
    offset: usize,
    f: u32,
}

impl Tree<'_> {
    fn dst_of(&self, path: &[u8]) -> Vec<u8> {
        let mut v = self.dst.to_vec();
        v.extend_from_slice(self.sep);
        v.extend_from_slice(path.get(self.offset..).unwrap_or(b""));
        v
    }

    /// Visits `path` and, for a directory, its contents. Pass 0 handles everything but
    /// symlinks; pass 1 only symlinks.
    fn walk<S: Sys + ?Sized>(
        &mut self,
        sys: &mut S,
        state: &mut Option<&mut State<'_>>,
        path: &[u8],
        follow: bool,
        pass: u8,
    ) -> Result<()> {
        let st = match sys.stat(path, follow) {
            Ok(s) => s,
            Err(e) => {
                // FTS_NS: reported as RECURSE_ERROR.
                let d = self.dst_of(path);
                if has_cb(state) {
                    let r = notify(state, COPYFILE_RECURSE_ERROR, COPYFILE_ERR, path, &d, None)?;
                    if r == COPYFILE_SKIP || r == COPYFILE_CONTINUE {
                        return Ok(());
                    }
                }
                return Err(e);
            }
        };
        let ev = match st.kind() {
            S_IFDIR => Ev::D,
            S_IFLNK => Ev::Sl,
            _ => Ev::F,
        };
        if ev == Ev::Sl {
            return if pass == 1 {
                self.one(sys, state, path, Ev::Sl).map(|_| ())
            } else {
                Ok(())
            };
        }
        if ev == Ev::F {
            return if pass == 0 {
                self.one(sys, state, path, Ev::F).map(|_| ())
            } else {
                Ok(())
            };
        }
        let descend = if pass == 0 {
            self.one(sys, state, path, Ev::D)?
        } else {
            true
        };
        if descend {
            let names = match sys.readdir(path) {
                Ok(n) => n,
                Err(e) => {
                    let d = self.dst_of(path);
                    if has_cb(state) {
                        let r =
                            notify(state, COPYFILE_RECURSE_ERROR, COPYFILE_ERR, path, &d, None)?;
                        if r == COPYFILE_SKIP || r == COPYFILE_CONTINUE {
                            Vec::new()
                        } else {
                            return Err(e);
                        }
                    } else {
                        return Err(e);
                    }
                }
            };
            for n in names {
                let child = join(path, &n);
                self.walk(sys, state, &child, false, pass)?;
            }
        }
        if pass == 0 {
            self.one(sys, state, path, Ev::Dp)?;
        }
        Ok(())
    }

    /// One fts entry. Returns false when a directory was skipped (do not descend).
    fn one<S: Sys + ?Sized>(
        &mut self,
        sys: &mut S,
        state: &mut Option<&mut State<'_>>,
        path: &[u8],
        ev: Ev,
    ) -> Result<bool> {
        let d = self.dst_of(path);
        let cb = has_cb(state);
        if ev == Ev::Dp {
            let what = COPYFILE_RECURSE_DIR_CLEANUP;
            if notify(state, what, COPYFILE_START, path, &d, None)? == COPYFILE_SKIP {
                return Ok(true);
            }
            let fl = (self.f & COPYFILE_NOFOLLOW) | COPYFILE_STAT;
            match copyfile(sys, path, &d, state.as_deref_mut(), fl) {
                Ok(_) => {
                    notify(state, what, COPYFILE_FINISH, path, &d, None)?;
                }
                Err(e) => {
                    if !cb {
                        return Err(e);
                    }
                    notify(state, what, COPYFILE_ERR, path, &d, None)?;
                }
            }
            return Ok(true);
        }
        let what = if ev == Ev::D {
            COPYFILE_RECURSE_DIR
        } else {
            COPYFILE_RECURSE_FILE
        };
        if notify(state, what, COPYFILE_START, path, &d, None)? == COPYFILE_SKIP {
            // A skipped directory is not entered; fts still visits it in postorder.
            return Ok(false);
        }
        let fl = if ev == Ev::D {
            self.f & !COPYFILE_STAT
        } else {
            self.f
        };
        match copyfile(sys, path, &d, state.as_deref_mut(), fl) {
            Ok(_) => {
                notify(state, what, COPYFILE_FINISH, path, &d, None)?;
            }
            Err(e) => {
                if !cb {
                    return Err(e);
                }
                notify(state, what, COPYFILE_ERR, path, &d, None)?;
            }
        }
        Ok(true)
    }
}
