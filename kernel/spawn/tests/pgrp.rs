//! setpgid/setsid/getpgid/getsid error matrix (xnu kern_prot.c rules).
mod common;
use common::*;
use tirol_spawn::*;

/// launchd(1) -> sh (session leader) -> child; sh also forks `pre`, a child that has not
/// exec'd yet. Only spawned children exist here, so "not exec'd" is the caller itself.
#[test]
fn setpgid_matrix() {
    let mut sys = Sys::new();
    let sh = sys
        .spawn(
            1,
            "/bin/sh",
            &["sh"],
            &Attr::flags(attr::POSIX_SPAWN_SETSID),
        )
        .unwrap();
    let kid = sys.spawn(sh, "/bin/cat", &["cat"], &Attr::NONE).unwrap();
    let other = sys.spawn(1, "/bin/true", &["t"], &Attr::NONE).unwrap();
    let lc = &sys.lc;
    let s = &mut sys.s;
    // Target exec'd: EACCES (every spawned child has P_EXEC).
    assert_eq!(s.setpgid(lc, sh, kid, 0), Err(Errno::EACCES.into()));
    // Not a descendant: ESRCH. Unknown: ESRCH.
    assert_eq!(s.setpgid(lc, sh, other, 0), Err(Errno::ESRCH.into()));
    assert_eq!(s.setpgid(lc, sh, 99, 0), Err(Errno::ESRCH.into()));
    // Descendant in another session: EPERM (checked before P_EXEC).
    assert_eq!(s.setpgid(lc, 1, kid, 0), Err(Errno::EPERM.into()));
    // A session leader cannot move: EPERM.
    assert_eq!(s.setpgid(lc, sh, 0, 0), Err(Errno::EPERM.into()));
    assert_eq!(s.setpgid(lc, 1, 1, 0), Err(Errno::EPERM.into()));
    // Self: negative EINVAL; own pid fine; an existing group of the session fine;
    // a missing group EPERM; a group of another session EPERM.
    assert_eq!(s.setpgid(lc, kid, 0, -1), Err(Errno::EINVAL.into()));
    assert_eq!(s.setpgid(lc, kid, 0, 0), Ok(()));
    assert_eq!(s.getpgid(lc, kid, 0), Ok(kid));
    assert_eq!(s.setpgid(lc, kid, kid, sh), Ok(()));
    assert_eq!(s.getpgid(lc, 1, kid), Ok(sh));
    assert_eq!(s.setpgid(lc, kid, 0, 42), Err(Errno::EPERM.into()));
    assert_eq!(s.setpgid(lc, kid, 0, 1), Err(Errno::EPERM.into()));
    // A process whose own group has gone: may join its old pgid again while a member
    // (zombie or live) remains.
    assert_eq!(s.setpgid(lc, other, 0, 0), Ok(()));
    assert_eq!(s.setpgid(lc, other, 0, 1), Ok(()));
    s.check(lc).unwrap();
}

#[test]
fn setsid_rules_and_zombie_groups() {
    let mut sys = Sys::new();
    let a = sys.spawn(1, "/bin/sh", &["sh"], &Attr::NONE).unwrap();
    let b = sys.spawn(a, "/bin/cat", &["cat"], &Attr::NONE).unwrap();
    // b moves into group b; a member of group b then blocks a setsid by... b itself.
    assert_eq!(sys.s.setpgid(&sys.lc, b, 0, 0), Ok(()));
    assert_eq!(sys.s.setsid(&sys.lc, b), Err(Errno::EPERM.into()));
    // a is not a group leader: setsid works, once.
    assert_eq!(sys.s.setsid(&sys.lc, a), Ok(a));
    assert_eq!(sys.s.setsid(&sys.lc, a), Err(Errno::EPERM.into()));
    assert_eq!(sys.s.getsid(&sys.lc, 0, b), Ok(1));
    // A zombie keeps its group alive: no setsid named after it... and get* are ESRCH.
    let c = sys
        .spawn(
            1,
            "/bin/true",
            &["t"],
            &Attr::flags(attr::POSIX_SPAWN_SETPGROUP),
        )
        .unwrap();
    let d = sys.spawn(1, "/bin/true", &["t"], &Attr::NONE).unwrap();
    sys.exit(c, 3);
    assert_eq!(sys.s.getpgid(&sys.lc, 1, c), Err(Errno::ESRCH.into()));
    assert_eq!(sys.s.getsid(&sys.lc, 1, c), Err(Errno::ESRCH.into()));
    assert_eq!(sys.s.setpgid(&sys.lc, d, 0, c), Ok(()));
    sys.reap(c);
    sys.s.check(&sys.lc).unwrap();
    // Reaped: group c has only d now; after d leaves it, it is gone.
    assert_eq!(sys.s.setpgid(&sys.lc, d, 0, 1), Ok(()));
    assert_eq!(sys.s.setpgid(&sys.lc, d, 0, c), Err(Errno::EPERM.into()));
}
