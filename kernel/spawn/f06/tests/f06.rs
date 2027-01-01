//! K11 over the real F06 table and F01 files. The loader is a test stand-in (F06's own
//! tests plug real B05 tasks behind the same trait); it refuses anything that is not a
//! thin arm64 MH_EXECUTE, so a wrong exec-switch decision shows up as a failed load.
use tirol_process as f06;
use tirol_spawn::attr::*;
use tirol_spawn::info::*;
use tirol_spawn::*;
use tirol_spawn_f06::F06;
use tirol_vfs::consts::{AT_FDCWD, O_CREAT, O_RDONLY, O_WRONLY};
use tirol_vfs::Vfs;

struct Img {
    path: Vec<u8>,
}

/// The loader cannot borrow the file system F06 also borrows during a spawn, so it
/// checks the copy of each file taken when the test wrote it.
struct Files(Vec<(Vec<u8>, Vec<u8>)>);

impl f06::Exec for Files {
    type Image = Img;
    fn load(&mut self, _pid: f06::Pid, path: &[u8], _args: &f06::Args) -> f06::Result<Img> {
        let Some((_, d)) = self.0.iter().find(|(p, _)| p == path) else {
            return Err(f06::Errno::ENOENT.into());
        };
        if d.len() < 16 || d[..4] != 0xfeed_facfu32.to_le_bytes() || d[12] != 2 {
            return Err(f06::Errno::ENOEXEC.into());
        }
        Ok(Img {
            path: path.to_vec(),
        })
    }
    fn release(&mut self, _pid: f06::Pid, _img: Img) {}
}

fn arm64() -> Vec<u8> {
    let mut v = Vec::new();
    for w in [0xfeed_facfu32, 0x0100_000c, 0, 2, 0, 0, 0, 0] {
        v.extend_from_slice(&w.to_le_bytes());
    }
    v
}

struct Sys {
    vfs: Box<Vfs>,
    t: Box<f06::Procs<Img>>,
    x: Files,
    reader: tirol_vfs::Proc,
    s: Spawner,
}

macro_rules! lcm {
    ($s:expr) => {
        &mut F06 {
            vfs: &mut $s.vfs,
            t: &mut $s.t,
            x: &mut $s.x,
            reader: &mut $s.reader,
            clock: (1_700_000_000, 5),
        }
    };
}

macro_rules! lc {
    ($s:expr) => {
        &F06 {
            vfs: &mut $s.vfs,
            t: &mut $s.t,
            x: &mut $s.x,
            reader: &mut $s.reader,
            clock: (1_700_000_000, 5),
        }
    };
}

impl Sys {
    fn new() -> Sys {
        let mut vfs = Box::new(Vfs::new());
        let t = Box::new(f06::Procs::new(&mut vfs));
        let reader = vfs.new_proc();
        let mut s = Sys {
            vfs,
            t,
            x: Files(vec![]),
            reader,
            s: Spawner::new(Cred::of(0, 0), b"/sbin/launchd"),
        };
        for d in [&b"/bin"[..], b"/sbin", b"/usr", b"/usr/bin", b"/s", b"/tmp"] {
            s.vfs.mkdir(&mut s.reader, AT_FDCWD, d, 0o755).unwrap();
        }
        for p in [
            "/sbin/launchd",
            "/bin/sh",
            "/bin/cat",
            "/bin/true",
            "/usr/bin/env",
        ] {
            s.add(p, &arm64(), 0o755);
        }
        s
    }

    fn add(&mut self, path: &str, data: &[u8], mode: u32) {
        let fd = self
            .vfs
            .open(
                &mut self.reader,
                AT_FDCWD,
                path.as_bytes(),
                O_CREAT | O_WRONLY,
                mode,
            )
            .unwrap();
        self.vfs.write(&mut self.reader, fd, data).unwrap();
        self.vfs.close(&mut self.reader, fd).unwrap();
        self.x.0.push((path.as_bytes().to_vec(), data.to_vec()));
    }

    fn spawn(
        &mut self,
        parent: Pid,
        path: &str,
        argv: &[&str],
        fa: &[FileAction<'_>],
        attr: &Attr,
    ) -> Result<Pid> {
        let av: Vec<&[u8]> = argv.iter().map(|a| a.as_bytes()).collect();
        let r = self.s.spawn(
            lcm!(self),
            parent,
            path.as_bytes(),
            &av,
            &[b"HOME=/"],
            fa,
            attr,
        );
        self.check();
        r
    }

    fn check(&mut self) {
        self.t.check().unwrap();
        self.s.check(lc!(self)).unwrap();
    }

    fn argv(&self, pid: Pid) -> Vec<String> {
        let a = self.t.args(pid).unwrap();
        (0..a.argc())
            .map(|i| String::from_utf8_lossy(a.arg(i).unwrap()).into_owned())
            .collect()
    }

    fn fds(&self, pid: Pid) -> Vec<i32> {
        (0..f06::FDS as i32)
            .filter(|fd| self.t.fd(pid, *fd) != f06::Fd::Free)
            .collect()
    }
}

#[test]
fn undefined_flags_ignored_unmodelled_flags_refused() {
    let mut s = Sys::new();
    // Undefined bits are ignored, as on xnu; SETPGROUP beside one still applies.
    for f in [0x0010u16, 0x0020, 0x1000] {
        let pid = s
            .spawn(
                1,
                "/bin/true",
                &["true"],
                &[],
                &Attr::flags(f | POSIX_SPAWN_SETPGROUP),
            )
            .unwrap();
        assert_eq!(s.s.getpgid(lc!(s), 1, pid), Ok(pid), "{f:#x}");
    }
    assert_eq!(s.t.processes(), 4);
    // Unmodelled Darwin flags are T0 UNSUPPORTED, never success.
    let r = s.spawn(
        1,
        "/bin/true",
        &["true"],
        &[],
        &Attr::flags(POSIX_SPAWN_START_SUSPENDED),
    );
    assert_eq!(r, Err(Error::Unsupported("spawn_start_suspended")));
    assert_eq!(s.t.processes(), 4);
}

#[test]
fn spawn_with_file_actions_wait_and_pidinfo() {
    let mut s = Sys::new();
    let fa = [
        FileAction::Open {
            fd: 3,
            path: b"/tmp/out",
            oflag: O_CREAT | O_WRONLY,
            mode: 0o644,
        },
        FileAction::Dup2 { from: 3, to: 1 },
        FileAction::Close(0),
    ];
    let attr = Attr::flags(POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_CLOEXEC_DEFAULT);
    let c = s.spawn(1, "/bin/cat", &["cat", "-u"], &fa, &attr).unwrap();
    assert_eq!(s.fds(c), [1, 3]);
    assert!(matches!(s.t.fd(c, 1), f06::Fd::File(_)));
    assert_eq!(s.argv(c), ["cat", "-u"]);
    assert_eq!(s.t.image(c).unwrap().path, b"/bin/cat");
    let mut b = [0u8; 136];
    assert_eq!(
        s.s.proc_pidinfo(lc!(s), 1, c, PROC_PIDTBSDINFO, 0, &mut b),
        Ok(136)
    );
    assert_eq!(&b[48..52], b"cat\0");
    assert_eq!(
        u32::from_le_bytes(b[100..104].try_into().unwrap()),
        c as u32
    );
    assert_eq!(u32::from_le_bytes(b[96..100].try_into().unwrap()), 32);
    // Exit, then the zombie is visible only with findzomb; after wait4 it is gone.
    s.t.exit(&mut s.vfs, &mut s.x, c, 3).unwrap();
    assert_eq!(
        s.s.proc_pidinfo(lc!(s), 1, c, PROC_PIDT_SHORTBSDINFO, 0, &mut b),
        Err(Errno::ESRCH.into())
    );
    assert_eq!(
        s.s.proc_pidinfo(lc!(s), 1, c, PROC_PIDT_SHORTBSDINFO, 1, &mut b),
        Ok(64)
    );
    assert_eq!(u32::from_le_bytes(b[12..16].try_into().unwrap()), SZOMB);
    assert_eq!(
        s.t.wait4(1, c, 0),
        Ok(f06::Waited::Reaped {
            pid: c,
            status: 3 << 8
        })
    );
    assert_eq!(
        s.s.proc_pidinfo(lc!(s), 1, c, PROC_PIDT_SHORTBSDINFO, 1, &mut b),
        Err(Errno::ESRCH.into())
    );
    s.check();
    // The file action's open really happened in F01.
    assert!(s.vfs.stat(&s.reader, AT_FDCWD, b"/tmp/out", true).is_ok());
}

#[test]
fn script_exec_on_f06() {
    let mut s = Sys::new();
    s.add("/s/job", b"#!/usr/bin/env sh -e\necho hi\n", 0o755);
    s.add("/s/plain", b"#!/bin/sh\n", 0o644);
    s.add("/s/nested", b"#!/s/job\n", 0o755);
    let c = s
        .spawn(1, "/s/job", &["job", "x"], &[], &Attr::NONE)
        .unwrap();
    assert_eq!(s.argv(c), ["/usr/bin/env", "sh", "-e", "/s/job", "x"]);
    assert_eq!(s.t.image(c).unwrap().path, b"/usr/bin/env");
    let mut p = [0u8; 1024];
    s.s.proc_pidinfo(lc!(s), 1, c, PROC_PIDPATHINFO, 0, &mut p)
        .unwrap();
    assert_eq!(&p[..13], b"/usr/bin/env\0");
    assert_eq!(
        s.spawn(1, "/s/plain", &["p"], &[], &Attr::NONE),
        Err(Errno::EACCES.into())
    );
    assert_eq!(
        s.spawn(1, "/s/nested", &["n"], &[], &Attr::NONE),
        Err(Errno::ENOEXEC.into())
    );
    assert_eq!(
        s.spawn(1, "/s", &["d"], &[], &Attr::NONE),
        Err(Errno::EACCES.into())
    );
    assert_eq!(
        s.spawn(1, "/nope", &["d"], &[], &Attr::NONE),
        Err(Errno::ENOENT.into())
    );
    // execve of a script keeps pid, group and session.
    let sh = s
        .spawn(1, "/bin/sh", &["sh"], &[], &Attr::flags(POSIX_SPAWN_SETSID))
        .unwrap();
    s.s.execve(lcm!(s), sh, b"/s/job", &[b"job"], &[]).unwrap();
    assert_eq!(s.argv(sh), ["/usr/bin/env", "sh", "-e", "/s/job"]);
    assert_eq!(s.s.getsid(lc!(s), 1, sh), Ok(sh));
    s.check();
}

#[test]
fn failed_setsid_after_setpgroup_leaves_no_trace() {
    let mut s = Sys::new();
    let attr = Attr::flags(POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_SETSID);
    assert_eq!(
        s.spawn(1, "/bin/true", &["t"], &[], &attr),
        Err(Errno::EPERM.into())
    );
    assert_eq!(s.t.processes(), 1);
    assert_eq!(s.t.zombies(), 0);
    assert_eq!(s.t.open_fds(), 3);
    assert_eq!(
        s.t.wait4(1, -1, f06::WNOHANG),
        Err(f06::Errno::ECHILD.into())
    );
    // Pid 1's file reader is untouched too.
    let fd = s
        .vfs
        .open(&mut s.reader, AT_FDCWD, b"/bin/sh", O_RDONLY, 0)
        .unwrap();
    s.vfs.close(&mut s.reader, fd).unwrap();
}

#[test]
fn listpids_over_f06() {
    let mut s = Sys::new();
    let a = s.spawn(1, "/bin/sh", &["sh"], &[], &Attr::NONE).unwrap();
    let b = s.spawn(a, "/bin/cat", &["c"], &[], &Attr::NONE).unwrap();
    s.t.exit(&mut s.vfs, &mut s.x, a, 0).unwrap(); // b goes to pid 1
    let mut buf = [0u8; 64];
    let n =
        s.s.proc_listpids(lc!(s), PROC_ALL_PIDS, 0, Some(&mut buf))
            .unwrap();
    let pids: Vec<i32> = (0..n / 4)
        .map(|i| i32::from_le_bytes(buf[4 * i..4 * i + 4].try_into().unwrap()))
        .collect();
    assert_eq!(pids, [b, 1, a]);
    let n =
        s.s.proc_listpids(lc!(s), PROC_PPID_ONLY, 1, Some(&mut buf))
            .unwrap();
    assert_eq!(n, 8, "b was reparented to 1 alongside a");
    s.check();
}
