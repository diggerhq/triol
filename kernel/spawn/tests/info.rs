//! proc_pidinfo / proc_listpids layouts and errors.
mod common;
use common::*;
use tirol_spawn::info::*;
use tirol_spawn::*;

fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn cstr(b: &[u8]) -> &[u8] {
    &b[..b.iter().position(|c| *c == 0).unwrap()]
}

#[test]
fn bsdinfo_layout() {
    let mut sys = Sys::new();
    sys.lc.add(
        "/usr/libexec/a_rather_long_daemon_name_here",
        &arm64(),
        true,
    );
    let sh = sys
        .spawn(
            1,
            "/bin/sh",
            &["sh"],
            &Attr::flags(attr::POSIX_SPAWN_SETSID),
        )
        .unwrap();
    let p = sys
        .spawn(
            sh,
            "/usr/libexec/a_rather_long_daemon_name_here",
            &["d"],
            &Attr::NONE,
        )
        .unwrap();
    let mut b = [0xaau8; 200];
    let n = sys
        .s
        .proc_pidinfo(&sys.lc, 1, p, PROC_PIDTBSDINFO, 0, &mut b)
        .unwrap();
    assert_eq!(n, 136);
    assert_eq!(u32at(&b, 0), PROC_FLAG_LP64 | PROC_FLAG_EXEC);
    assert_eq!(u32at(&b, 4), SRUN);
    assert_eq!(u32at(&b, 8), 0);
    assert_eq!(u32at(&b, 12), p as u32);
    assert_eq!(u32at(&b, 16), sh as u32);
    for k in 0..6 {
        assert_eq!(u32at(&b, 20 + 4 * k), 0);
    }
    assert_eq!(&b[48..64], b"a_rather_long_d\0");
    assert_eq!(&b[64..96], b"a_rather_long_daemon_name_here\0\0");
    assert_eq!(u32at(&b, 96), FDS as u32);
    assert_eq!(u32at(&b, 100), sh as u32);
    assert_eq!(u32at(&b, 108), NODEV);
    assert_eq!(u64at(&b, 120), 1_700_000_000);
    assert_eq!(u64at(&b, 128), 250_000);
    assert_eq!(b[136], 0xaa, "nothing written past the record");
    // The leader carries SLEADER.
    sys.s
        .proc_pidinfo(&sys.lc, 1, sh, PROC_PIDTBSDINFO, 0, &mut b)
        .unwrap();
    assert_eq!(
        u32at(&b, 0),
        PROC_FLAG_LP64 | PROC_FLAG_EXEC | PROC_FLAG_SLEADER
    );
    // pid 1 never exec'd here.
    sys.s
        .proc_pidinfo(&sys.lc, 1, 1, PROC_PIDTBSDINFO, 0, &mut b)
        .unwrap();
    assert_eq!(u32at(&b, 0), PROC_FLAG_LP64 | PROC_FLAG_SLEADER);
    assert_eq!(cstr(&b[48..64]), b"launchd");
}

#[test]
fn shortinfo_layout_and_zombies() {
    let mut sys = Sys::new();
    let p = sys
        .spawn(
            1,
            "/bin/cat",
            &["cat"],
            &Attr::flags(attr::POSIX_SPAWN_SETPGROUP),
        )
        .unwrap();
    sys.s
        .set_cred(
            p,
            Cred {
                uid: 501,
                gid: 20,
                ruid: 502,
                rgid: 21,
                svuid: 503,
                svgid: 22,
            },
        )
        .unwrap();
    let mut b = [0u8; 64];
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDT_SHORTBSDINFO, 0, &mut b),
        Ok(64)
    );
    assert_eq!(
        [u32at(&b, 0), u32at(&b, 4), u32at(&b, 8), u32at(&b, 12)],
        [p as u32, 1, p as u32, SRUN]
    );
    assert_eq!(&b[16..20], b"cat\0");
    assert_eq!(u32at(&b, 32), PROC_FLAG_LP64 | PROC_FLAG_EXEC);
    let ids: Vec<u32> = (0..6).map(|k| u32at(&b, 36 + 4 * k)).collect();
    assert_eq!(ids, [501, 20, 502, 21, 503, 22]);
    // Zombie: only with a nonzero arg (findzomb).
    sys.exit(p, 7);
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDT_SHORTBSDINFO, 0, &mut b),
        Err(Errno::ESRCH.into())
    );
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDT_SHORTBSDINFO, 1, &mut b),
        Ok(64)
    );
    assert_eq!(u32at(&b, 12), SZOMB);
    let mut f = [0u8; 136];
    sys.s
        .proc_pidinfo(&sys.lc, 1, p, PROC_PIDTBSDINFO, 1, &mut f)
        .unwrap();
    assert_eq!(u32at(&f, 0) & PROC_FLAG_INEXIT, PROC_FLAG_INEXIT);
    assert_eq!(u32at(&f, 8), 7 << 8);
    assert_eq!(u32at(&f, 96), 0, "a zombie has no descriptor table");
    let mut path = [0u8; 1024];
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDPATHINFO, 1, &mut path),
        Err(Errno::ESRCH.into())
    );
    sys.reap(p);
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDT_SHORTBSDINFO, 1, &mut b),
        Err(Errno::ESRCH.into())
    );
}

#[test]
fn pidinfo_errors() {
    let mut sys = Sys::new();
    let p = sys.spawn(1, "/bin/cat", &["cat"], &Attr::NONE).unwrap();
    let q = sys.spawn(1, "/bin/cat", &["cat"], &Attr::NONE).unwrap();
    sys.s.set_cred(p, USER).unwrap();
    let mut big = [0u8; 8192];
    // Short buffers: ENOMEM.
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDTBSDINFO, 0, &mut big[..135]),
        Err(Errno::ENOMEM.into())
    );
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDT_SHORTBSDINFO, 0, &mut big[..63]),
        Err(Errno::ENOMEM.into())
    );
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDPATHINFO, 0, &mut big[..1023]),
        Err(Errno::ENOMEM.into())
    );
    // PATHINFO over 4 * MAXPATHLEN: EOVERFLOW.
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDPATHINFO, 0, &mut big[..4097]),
        Err(Errno::EOVERFLOW.into())
    );
    // Full record of another user's process: EPERM; the short one is allowed.
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, p, q, PROC_PIDTBSDINFO, 0, &mut big),
        Err(Errno::EPERM.into())
    );
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, p, q, PROC_PIDT_SHORTBSDINFO, 0, &mut big),
        Ok(64)
    );
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, p, p, PROC_PIDTBSDINFO, 0, &mut big),
        Ok(136)
    );
    // Unknown pid ESRCH; unmodelled flavors and the kernel task: T0 UNSUPPORTED.
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, 55, PROC_PIDTBSDINFO, 0, &mut big),
        Err(Errno::ESRCH.into())
    );
    assert_eq!(
        sys.s.proc_pidinfo(&sys.lc, 1, p, 4, 0, &mut big),
        Err(Error::Unsupported("pidinfo_flavor"))
    );
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, 0, PROC_PIDTBSDINFO, 0, &mut big),
        Err(Error::Unsupported("pidinfo_kernel_task"))
    );
}

#[test]
fn pathinfo() {
    let mut sys = Sys::new();
    sys.lc.add("/s/job", b"#!/usr/bin/env sh\n", true);
    let p = sys.spawn(1, "/s/job", &["job"], &Attr::NONE).unwrap();
    let mut b = [0xffu8; 4096];
    assert_eq!(
        sys.s
            .proc_pidinfo(&sys.lc, 1, p, PROC_PIDPATHINFO, 0, &mut b),
        Ok(0)
    );
    // The text is the interpreter.
    assert_eq!(cstr(&b), b"/usr/bin/env");
    assert!(b[12..].iter().all(|c| *c == 0), "whole buffer written");
    let mut s = [0u8; 64];
    sys.s
        .proc_pidinfo(&sys.lc, 1, p, PROC_PIDT_SHORTBSDINFO, 0, &mut s)
        .unwrap();
    assert_eq!(cstr(&s[16..32]), b"env");
}

#[test]
fn listpids_order_types_and_sizes() {
    let mut sys = Sys::new();
    let a = sys
        .spawn(
            1,
            "/bin/sh",
            &["sh"],
            &Attr::flags(attr::POSIX_SPAWN_SETSID),
        )
        .unwrap();
    let b = sys.spawn(a, "/bin/cat", &["c"], &Attr::NONE).unwrap();
    let c = sys.spawn(a, "/bin/cat", &["c"], &Attr::NONE).unwrap();
    let d = sys.spawn(1, "/bin/true", &["t"], &Attr::NONE).unwrap();
    sys.s.set_cred(d, USER).unwrap();
    sys.exit(b, 0);
    sys.exit(d, 0);
    let list = |sys: &mut Sys, kind, ti| {
        let mut buf = [0u8; 256];
        let n = sys
            .s
            .proc_listpids(&sys.lc, kind, ti, Some(&mut buf))
            .unwrap();
        (0..n / 4)
            .map(|i| u32at(&buf, 4 * i) as i32)
            .collect::<Vec<_>>()
    };
    // allproc newest first, then zombies latest exit first.
    assert_eq!(list(&mut sys, PROC_ALL_PIDS, 0), [c, a, 1, d, b]);
    assert_eq!(list(&mut sys, PROC_PPID_ONLY, a as u32), [c, b]);
    assert_eq!(list(&mut sys, PROC_PGRP_ONLY, a as u32), [c, a, b]);
    assert_eq!(list(&mut sys, PROC_UID_ONLY, 501), [d]);
    assert_eq!(list(&mut sys, PROC_RUID_ONLY, 0), [c, a, 1, b]);
    assert_eq!(list(&mut sys, PROC_TTY_ONLY, 0), Vec::<i32>::new());
    assert_eq!(list(&mut sys, 99, 0), Vec::<i32>::new());
    // NULL buffer: (nprocs + 20) * 4. Short buffer: truncated; under 4 bytes ENOMEM.
    assert_eq!(
        sys.s.proc_listpids(&sys.lc, PROC_ALL_PIDS, 0, None),
        Ok(25 * 4)
    );
    let mut small = [0u8; 9];
    assert_eq!(
        sys.s
            .proc_listpids(&sys.lc, PROC_ALL_PIDS, 0, Some(&mut small)),
        Ok(8)
    );
    assert_eq!(
        sys.s
            .proc_listpids(&sys.lc, PROC_ALL_PIDS, 0, Some(&mut small[..3])),
        Err(Errno::ENOMEM.into())
    );
}

#[test]
fn pjobc_counts_members_with_parent_in_other_group_same_session() {
    let mut sys = Sys::new();
    let sh = sys
        .spawn(
            1,
            "/bin/sh",
            &["sh"],
            &Attr::flags(attr::POSIX_SPAWN_SETSID),
        )
        .unwrap();
    let j = sys
        .spawn(
            sh,
            "/bin/cat",
            &["c"],
            &Attr::flags(attr::POSIX_SPAWN_SETPGROUP),
        )
        .unwrap();
    let mut join = Attr::flags(attr::POSIX_SPAWN_SETPGROUP);
    join.pgroup = j;
    sys.spawn(sh, "/bin/cat", &["c"], &join).unwrap();
    let mut b = [0u8; 136];
    sys.s
        .proc_pidinfo(&sys.lc, 1, j, PROC_PIDTBSDINFO, 0, &mut b)
        .unwrap();
    assert_eq!(u32at(&b, 104), 2);
    // sh's group: sh's parent (1) is in another session: not counted.
    sys.s
        .proc_pidinfo(&sys.lc, 1, sh, PROC_PIDTBSDINFO, 0, &mut b)
        .unwrap();
    assert_eq!(u32at(&b, 104), 0);
}
