mod common;
use common::*;
use tirol_spawn::attr::*;
use tirol_spawn::*;

fn e<T: std::fmt::Debug>(r: Result<T>) -> Error {
    r.unwrap_err()
}

/// Undefined flag bits are ignored, as on xnu (coordinator decision 2027-01-01; Mac
/// capture pending), and the known flags beside them still apply.
#[test]
fn undefined_flag_bits_ignored_known_flags_apply() {
    for f in [0x0010u16, 0x0020, 0x1000, 0x1030] {
        let mut sys = Sys::new();
        let pid = sys
            .spawn(1, "/bin/true", &["true"], &Attr::flags(f))
            .unwrap();
        assert_eq!(sys.lc.state(pid), PState::Live, "{f:#x}");
        // No known flag: the child stays in the parent's group.
        assert_eq!(sys.s.getpgid(&sys.lc, 1, pid), Ok(1), "{f:#x}");
    }
    // SETPGROUP beside an undefined bit still gives the child its own group.
    let mut sys = Sys::new();
    let pid = sys
        .spawn(
            1,
            "/bin/true",
            &["true"],
            &Attr::flags(0x1000 | POSIX_SPAWN_SETPGROUP),
        )
        .unwrap();
    assert_eq!(sys.s.getpgid(&sys.lc, 1, pid), Ok(pid));
    // SETSID beside an undefined bit still makes a session.
    let pid = sys
        .spawn(
            1,
            "/bin/true",
            &["true"],
            &Attr::flags(0x0010 | POSIX_SPAWN_SETSID),
        )
        .unwrap();
    assert_eq!(sys.s.getsid(&sys.lc, 1, pid), Ok(pid));
    // An unmodelled Darwin flag beside an undefined bit is still refused, with no child.
    let before = sys.lc.procs.len();
    let r = sys.spawn(
        1,
        "/bin/true",
        &["true"],
        &Attr::flags(0x1000 | POSIX_SPAWN_START_SUSPENDED),
    );
    assert_eq!(r, Err(Error::Unsupported("spawn_start_suspended")));
    assert_eq!(sys.lc.procs.len(), before);
}

#[test]
fn macho_positive_and_image_errors() {
    let mut sys = Sys::new();
    let pid = sys
        .spawn(1, "/bin/cat", &["cat", "x"], &Attr::NONE)
        .unwrap();
    assert_eq!(pid, 2);
    assert_eq!(sys.last_argv(), ["cat", "x"]);
    let cases: &[(&str, Vec<u8>, Error)] = &[
        (
            "/x/cigam",
            0xfeed_facfu32.to_be_bytes().to_vec(),
            Errno::EBADARCH.into(),
        ),
        (
            "/x/m32",
            macho(0x0c, 0, 2, 0xfeed_face),
            Errno::EBADARCH.into(),
        ),
        (
            "/x/x86",
            macho(0x0100_0007, 3, 2, 0xfeed_facf),
            Errno::EBADARCH.into(),
        ),
        (
            "/x/dylib",
            macho(0x0100_000c, 0, 6, 0xfeed_facf),
            Errno::ENOEXEC.into(),
        ),
        (
            "/x/arm64e",
            macho(0x0100_000c, 2, 2, 0xfeed_facf),
            Error::Unsupported("exec_arm64e"),
        ),
        (
            "/x/sub9",
            macho(0x0100_000c, 9, 2, 0xfeed_facf),
            Errno::EBADARCH.into(),
        ),
        (
            "/x/fat",
            vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 1],
            Error::Unsupported("exec_fat"),
        ),
        (
            "/x/elf",
            b"\x7fELF\x02\x01\x01".to_vec(),
            Errno::ENOEXEC.into(),
        ),
        ("/x/empty", vec![], Errno::ENOEXEC.into()),
    ];
    for (p, data, want) in cases {
        sys.lc.add(p, data, true);
        assert_eq!(e(sys.spawn(1, p, &["x"], &Attr::NONE)), *want, "{p}");
    }
    // Capability bits in the subtype do not matter (CPU_SUBTYPE_MASK).
    sys.lc.add(
        "/x/caps",
        &macho(0x0100_000c, 0x8000_0000, 2, 0xfeed_facf),
        true,
    );
    sys.spawn(1, "/x/caps", &["caps"], &Attr::NONE).unwrap();
    assert_eq!(
        e(sys.spawn(1, "/none", &["n"], &Attr::NONE)),
        Errno::ENOENT.into()
    );
    sys.lc.add("/x/noexec", &arm64(), false);
    assert_eq!(
        e(sys.spawn(1, "/x/noexec", &["n"], &Attr::NONE)),
        Errno::EACCES.into()
    );
    assert_eq!(sys.lc.procs.len(), 3);
}

#[test]
fn file_actions_positive_and_negative() {
    let mut sys = Sys::new();
    sys.lc.add("/tmp/out", b"", true);
    sys.lc.open_fd(1, 5, "pipe", false);
    sys.lc.open_fd(1, 6, "secret", true);
    let fa = [
        FileAction::Open {
            fd: 1,
            path: b"/tmp/out",
            oflag: 0x601,
            mode: 0o644,
        },
        FileAction::Dup2 { from: 1, to: 2 },
        FileAction::Close(0),
    ];
    let pid = sys
        .spawn_fa(1, "/bin/true", &["true"], &fa, &Attr::NONE)
        .unwrap();
    assert_eq!(sys.lc.fds(pid), [1, 2, 5]);
    // Close of a descriptor that is not open fails the spawn (xnu PSFA_CLOSE: EBADF).
    let bad = [FileAction::Close(9)];
    assert_eq!(
        sys.spawn_fa(1, "/bin/true", &["t"], &bad, &Attr::NONE),
        Err(Errno::EBADF.into())
    );
    assert_eq!(sys.lc.procs.len(), 2);
}

#[test]
fn cloexec_default_keeps_only_named_descriptors() {
    let mut sys = Sys::new();
    sys.lc.add("/tmp/log", b"", true);
    for fd in [5, 6, 7] {
        sys.lc.open_fd(1, fd, "f", false);
    }
    let fa = [
        FileAction::Inherit(0),
        FileAction::Dup2 { from: 5, to: 1 },
        FileAction::Open {
            fd: 9,
            path: b"/tmp/log",
            oflag: 0,
            mode: 0,
        },
    ];
    let pid = sys
        .spawn_fa(
            1,
            "/bin/true",
            &["t"],
            &fa,
            &Attr::flags(POSIX_SPAWN_CLOEXEC_DEFAULT),
        )
        .unwrap();
    assert_eq!(sys.lc.fds(pid), [0, 1, 9]);
    // Without it, everything not close-on-exec is inherited.
    let pid = sys
        .spawn_fa(1, "/bin/true", &["t"], &fa, &Attr::NONE)
        .unwrap();
    assert_eq!(sys.lc.fds(pid), [0, 1, 2, 5, 6, 7, 9]);
    // No actions at all: nothing survives.
    let pid = sys
        .spawn(
            1,
            "/bin/true",
            &["t"],
            &Attr::flags(POSIX_SPAWN_CLOEXEC_DEFAULT),
        )
        .unwrap();
    assert_eq!(sys.lc.fds(pid), Vec::<i32>::new());
}

#[test]
fn resetids_uses_parent_real_ids() {
    let mut sys = Sys::new();
    let p = sys.spawn(1, "/bin/sh", &["sh"], &Attr::NONE).unwrap();
    let suid = Cred {
        uid: 0,
        gid: 0,
        ruid: 501,
        rgid: 20,
        svuid: 0,
        svgid: 0,
    };
    sys.s.set_cred(p, suid).unwrap();
    let a = sys.spawn(p, "/bin/true", &["t"], &Attr::NONE).unwrap();
    assert_eq!(sys.s.cred(a), Some(suid));
    let b = sys
        .spawn(p, "/bin/true", &["t"], &Attr::flags(POSIX_SPAWN_RESETIDS))
        .unwrap();
    assert_eq!(sys.s.cred(b), Some(Cred::of(501, 20)));
}

#[test]
fn sigmask_beyond_cantmask_is_unsupported() {
    let mut sys = Sys::new();
    let mut a = Attr::flags(POSIX_SPAWN_SETSIGMASK);
    a.sigmask = SIGCANTMASK; // SIGKILL|SIGSTOP are dropped by xnu: an empty mask.
    sys.spawn(1, "/bin/true", &["t"], &a).unwrap();
    a.sigmask |= 1 << 1; // SIGINT
    assert_eq!(
        sys.spawn(1, "/bin/true", &["t"], &a),
        Err(Error::Unsupported("spawn_sigmask"))
    );
}

#[test]
fn setpgroup_and_setsid() {
    let mut sys = Sys::new();
    let sh = sys
        .spawn(1, "/bin/sh", &["sh"], &Attr::flags(POSIX_SPAWN_SETSID))
        .unwrap();
    assert_eq!(sys.s.getsid(&sys.lc, 1, sh), Ok(sh));
    assert_eq!(sys.s.getpgid(&sys.lc, 1, sh), Ok(sh));
    // A job: first child leads a new group, second joins it.
    let lead = sys
        .spawn(
            sh,
            "/bin/cat",
            &["cat"],
            &Attr::flags(POSIX_SPAWN_SETPGROUP),
        )
        .unwrap();
    let mut join = Attr::flags(POSIX_SPAWN_SETPGROUP);
    join.pgroup = lead;
    let mem = sys.spawn(sh, "/bin/cat", &["cat"], &join).unwrap();
    assert_eq!(sys.s.getpgid(&sys.lc, sh, mem), Ok(lead));
    assert_eq!(sys.s.getsid(&sys.lc, sh, mem), Ok(sh));
    // Inherited without attributes.
    let plain = sys.spawn(sh, "/bin/true", &["t"], &Attr::NONE).unwrap();
    assert_eq!(sys.s.getpgid(&sys.lc, 0, plain), Ok(sh));
    // Joining a group of another session: EPERM, child discarded.
    let mut other = Attr::flags(POSIX_SPAWN_SETPGROUP);
    other.pgroup = 1;
    let n = sys.lc.procs.len();
    assert_eq!(
        sys.spawn(sh, "/bin/true", &["t"], &other),
        Err(Errno::EPERM.into())
    );
    // Negative pgroup: EINVAL.
    other.pgroup = -3;
    assert_eq!(
        sys.spawn(sh, "/bin/true", &["t"], &other),
        Err(Errno::EINVAL.into())
    );
    // A group that does not exist: EPERM.
    other.pgroup = 99;
    assert_eq!(
        sys.spawn(sh, "/bin/true", &["t"], &other),
        Err(Errno::EPERM.into())
    );
    assert_eq!(sys.lc.procs.len(), n);
    assert_eq!(sys.lc.discards, 3);
}

#[test]
fn setexec_replaces_caller() {
    let mut sys = Sys::new();
    let p = sys.spawn(1, "/bin/sh", &["sh"], &Attr::NONE).unwrap();
    let r = sys.spawn(
        p,
        "/bin/cat",
        &["cat", "f"],
        &Attr::flags(POSIX_SPAWN_SETEXEC),
    );
    assert_eq!(r, Ok(p));
    assert_eq!(sys.lc.procs.len(), 2);
    assert_eq!(sys.lc.procs[1].path, b"/bin/cat");
    let mut buf = [0u8; 64];
    sys.s
        .proc_pidinfo(&sys.lc, 1, p, info::PROC_PIDT_SHORTBSDINFO, 0, &mut buf)
        .unwrap();
    assert_eq!(&buf[16..20], b"cat\0");
    // SETEXEC|SETSID for a non-leader works and makes it a leader.
    let r = sys.spawn(
        p,
        "/bin/true",
        &["t"],
        &Attr::flags(POSIX_SPAWN_SETEXEC | POSIX_SPAWN_SETSID),
    );
    assert_eq!(r, Ok(p));
    assert_eq!(sys.s.getsid(&sys.lc, 0, p), Ok(p));
    // Now a leader: SETSID again fails and the caller keeps its image.
    let loads = sys.lc.loads.len();
    let r = sys.spawn(
        p,
        "/bin/cat",
        &["cat"],
        &Attr::flags(POSIX_SPAWN_SETEXEC | POSIX_SPAWN_SETSID),
    );
    assert_eq!(r, Err(Errno::EPERM.into()));
    assert_eq!(sys.lc.loads.len(), loads);
    assert_eq!(sys.lc.procs[1].path, b"/bin/true");
    // File actions with SETEXEC are not modelled.
    let r = sys.spawn_fa(
        p,
        "/bin/cat",
        &["c"],
        &[FileAction::Close(0)],
        &Attr::flags(POSIX_SPAWN_SETEXEC),
    );
    assert_eq!(r, Err(Error::Unsupported("spawn_setexec_actions")));
}

#[test]
fn execve_script_and_failure_keeps_caller() {
    let mut sys = Sys::new();
    sys.lc.add("/s/run", b"#!/bin/sh -e\nexit 0\n", true);
    let p = sys.spawn(1, "/bin/true", &["t"], &Attr::NONE).unwrap();
    sys.s
        .execve(&mut sys.lc, p, b"/s/run", &[b"run", b"go"], &[])
        .unwrap();
    assert_eq!(sys.last_argv(), ["/bin/sh", "-e", "/s/run", "go"]);
    assert_eq!(sys.lc.procs[1].path, b"/bin/sh");
    let r = sys.s.execve(&mut sys.lc, p, b"/none", &[b"n"], &[]);
    assert_eq!(r, Err(Errno::ENOENT.into()));
    assert_eq!(sys.lc.procs[1].path, b"/bin/sh");
    // Zombie or unknown caller: ESRCH.
    sys.exit(p, 0);
    assert_eq!(
        sys.s.execve(&mut sys.lc, p, b"/bin/true", &[b"t"], &[]),
        Err(Errno::ESRCH.into())
    );
    assert_eq!(
        sys.spawn(p, "/bin/true", &["t"], &Attr::NONE),
        Err(Errno::ESRCH.into())
    );
    assert_eq!(
        sys.spawn(77, "/bin/true", &["t"], &Attr::NONE),
        Err(Errno::ESRCH.into())
    );
}

#[test]
fn table_full_is_eagain_without_child() {
    let mut sys = Sys::new();
    for _ in 1..MAX_PROCS {
        sys.spawn(1, "/bin/true", &["t"], &Attr::NONE).unwrap();
    }
    assert_eq!(
        sys.spawn(1, "/bin/true", &["t"], &Attr::NONE),
        Err(Errno::EAGAIN.into())
    );
    assert_eq!(sys.lc.procs.len(), MAX_PROCS);
}

#[test]
fn check_catches_processes_spawned_around_k11() {
    let mut sys = Sys::new();
    sys.s.check(&sys.lc).unwrap();
    // A spawn straight through the lifecycle bypasses groups and sessions.
    Lifecycle::spawn(&mut sys.lc, 1, b"/bin/true", &[b"t"], &[], &[]).unwrap();
    assert!(sys.s.check(&sys.lc).is_err());
}
