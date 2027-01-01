//! removefile(3): remove a file, or with REMOVEFILE_RECURSIVE a whole tree, with confirm,
//! status and error callbacks.
//!
//! The walk is physical (symlinks are removed, never followed) and visits entries in fts order:
//! a directory before its contents, then again after them. Behaviour follows the documented
//! interface and Apple's APSL-2.0 removefile, read for facts; the code is original.

use crate::flags::*;
use crate::sys::*;
use alloc::boxed::Box;

/// Longest path accepted, as PATH_MAX (the terminating NUL included).
pub const PATH_MAX: usize = 1024;

/// `(path) -> REMOVEFILE_PROCEED | REMOVEFILE_SKIP | REMOVEFILE_STOP`.
pub type Callback<'a> = dyn FnMut(&[u8], i32) -> i32 + 'a;

/// `removefile_state_t`. Each callback gets the path and the current error number.
#[derive(Default)]
pub struct RemoveState<'a> {
    /// Called before each file and each directory (in preorder).
    pub confirm: Option<Box<Callback<'a>>>,
    /// Called after each file and each directory (in postorder) is removed.
    pub status: Option<Box<Callback<'a>>>,
    /// Called when removing an entry fails.
    pub error: Option<Box<Callback<'a>>>,
    /// REMOVEFILE_STATE_ERRNO.
    pub errnum: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ev {
    D,
    Dp,
    F,
    /// No stat: the error is carried.
    Ns(i32),
}

struct Walk<'s, 'a> {
    st: &'s mut RemoveState<'a>,
    flags: u32,
    rval: Result<()>,
    stop: bool,
}

/// `removefile(path, state, flags)`.
pub fn removefile<S: Sys + ?Sized>(
    sys: &mut S,
    path: &[u8],
    state: Option<&mut RemoveState<'_>>,
    mut flags: u32,
) -> Result<()> {
    if path.is_empty() {
        // An empty path names nothing, as lstat("") fails.
        return err(errno::ENOENT);
    }
    if path.len() >= PATH_MAX {
        return err(errno::ENAMETOOLONG);
    }
    let mut local = RemoveState::default();
    let st = match state {
        Some(s) => s,
        None => &mut local,
    };
    if flags & REMOVEFILE_SECURE != 0 {
        // Overwriting passes before unlinking are not implemented.
        return unsupported(sys, "removefile_secure");
    }
    if flags & REMOVEFILE_RECURSIVE_SLIM != 0 {
        if st.confirm.is_some() || st.status.is_some() || st.error.is_some() {
            st.errnum = errno::EINVAL;
            return err(errno::EINVAL);
        }
        flags |= REMOVEFILE_RECURSIVE;
    }
    st.errnum = 0;
    let mut w = Walk {
        st,
        flags,
        rval: Ok(()),
        stop: false,
    };
    w.visit(sys, path, true);
    let r = w.rval;
    if r.is_err() {
        let e = w.st.errnum;
        return Err(Error::Errno(if e == 0 { errno::EIO } else { e }));
    }
    Ok(())
}

impl Walk<'_, '_> {
    fn visit<S: Sys + ?Sized>(&mut self, sys: &mut S, path: &[u8], root: bool) {
        let ev = match sys.stat(path, false) {
            Ok(s) if s.kind() == S_IFDIR => Ev::D,
            Ok(_) => Ev::F,
            Err(e) => Ev::Ns(e.errno()),
        };
        let res = self.entry(sys, path, ev, root);
        if self.stop || ev != Ev::D {
            return;
        }
        let skip = res == REMOVEFILE_SKIP;
        if !skip && self.flags & REMOVEFILE_RECURSIVE != 0 {
            match sys.readdir(path) {
                Ok(names) => {
                    for n in names {
                        self.visit(sys, &join(path, &n), false);
                        if self.stop {
                            return;
                        }
                    }
                }
                Err(e) => {
                    // FTS_DNR: reported, then the directory is still visited in postorder.
                    self.entry(sys, path, Ev::Ns(e.errno()), root);
                    if self.stop {
                        return;
                    }
                }
            }
        }
        if !skip {
            self.entry(sys, path, Ev::Dp, root);
        }
    }

    /// One fts entry: confirm, act, report. Returns the callback verdict for it.
    fn entry<S: Sys + ?Sized>(&mut self, sys: &mut S, path: &[u8], ev: Ev, root: bool) -> i32 {
        let mut res = REMOVEFILE_PROCEED;
        if ev != Ev::Dp {
            let e = self.st.errnum;
            if let Some(cb) = self.st.confirm.as_mut() {
                res = cb(path, e);
            }
        }
        if res == REMOVEFILE_PROCEED {
            self.st.errnum = 0;
            let r = match ev {
                Ev::D => Ok(()),
                Ev::Ns(e) => Err(Error::Errno(e)),
                Ev::Dp => {
                    let keep = self.flags & REMOVEFILE_KEEP_PARENT != 0 && root;
                    if self.flags & REMOVEFILE_RECURSIVE != 0 && !keep {
                        sys.rmdir(path)
                    } else {
                        Ok(())
                    }
                }
                Ev::F => sys.unlink(path),
            };
            self.rval = r.inspect_err(|e| self.st.errnum = e.errno());
            let e = self.st.errnum;
            if e != 0 {
                // Vanished entries below the root are not the caller's business.
                if (e != errno::ENOENT && e != errno::ENOTDIR) || root {
                    if let Some(cb) = self.st.error.as_mut() {
                        res = cb(path, e);
                        if res == REMOVEFILE_PROCEED || res == REMOVEFILE_SKIP {
                            self.rval = Ok(());
                        }
                    } else {
                        res = REMOVEFILE_STOP;
                    }
                }
            } else if ev != Ev::D {
                if let Some(cb) = self.st.status.as_mut() {
                    res = cb(path, 0);
                }
            }
        }
        if res == REMOVEFILE_STOP {
            self.stop = true;
        }
        res
    }
}
