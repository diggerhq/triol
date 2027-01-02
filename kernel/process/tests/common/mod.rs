//! Test harness: a fake loader (test configuration only) and a system that checks the
//! table's invariants after every call.
#![allow(dead_code)]

use tirol_process::*;
use tirol_vfs::Vfs;

/// Programs the fake loader knows. `/bin/bad` exists but is not an executable.
pub const PROGRAMS: &[&[u8]] = &[
    b"/bin/true",
    b"/bin/sleep",
    b"/bin/cat",
    b"/bin/yes",
    b"/bin/sh",
];
pub const BAD: &[u8] = b"/bin/bad";

#[derive(Debug, PartialEq, Eq)]
pub struct Img {
    pub pid: Pid,
    pub id: u32,
    pub path: Vec<u8>,
}

/// Counts images so a leak or a double release is visible.
#[derive(Default)]
pub struct Fake {
    pub next: u32,
    pub live: Vec<(Pid, u32)>,
    pub loads: u32,
    pub releases: u32,
}

impl Exec for Fake {
    type Image = Img;
    fn load(&mut self, pid: Pid, path: &[u8], _args: &Args) -> Result<Img> {
        if path == BAD {
            return Err(Errno::ENOEXEC.into());
        }
        if !PROGRAMS.contains(&path) {
            return Err(Errno::ENOENT.into());
        }
        self.next += 1;
        self.loads += 1;
        self.live.push((pid, self.next));
        Ok(Img {
            pid,
            id: self.next,
            path: path.to_vec(),
        })
    }
    fn release(&mut self, pid: Pid, img: Img) {
        assert_eq!(pid, img.pid, "image released for the wrong pid");
        let at = self
            .live
            .iter()
            .position(|e| *e == (img.pid, img.id))
            .expect("release of an image that is not live");
        self.live.remove(at);
        self.releases += 1;
    }
}

pub struct Sys {
    pub vfs: Box<Vfs>,
    pub t: Box<Procs<Img>>,
    pub x: Fake,
}

pub type Args2<'a> = (&'a [&'a [u8]], &'a [&'a [u8]]);

impl Sys {
    pub fn new() -> Self {
        let mut vfs = Box::new(Vfs::new());
        let t = Box::new(Procs::new(&mut vfs));
        let s = Sys {
            vfs,
            t,
            x: Fake::default(),
        };
        s.ok();
        s
    }
    pub fn with_lastpid(last: Pid) -> Self {
        let mut vfs = Box::new(Vfs::new());
        let t = Box::new(Procs::with_lastpid(&mut vfs, last));
        Sys {
            vfs,
            t,
            x: Fake::default(),
        }
    }
    /// Invariants, plus: every image the loader holds belongs to a live process.
    pub fn ok(&self) {
        self.t.check().expect("table invariant");
        for (pid, id) in &self.x.live {
            let img = self.t.image(*pid).expect("loader image without a process");
            assert_eq!(img.id, *id);
            assert_eq!(self.t.state(*pid), State::Live);
        }
    }
    /// Nothing left but pid 1 with its console, and the F01 holder empty.
    pub fn clean(&self) {
        self.ok();
        assert_eq!(self.t.processes(), 1, "processes left");
        assert_eq!(self.t.zombies(), 0, "zombies left");
        assert_eq!(self.t.live_pipes(), 0, "pipes left");
        assert_eq!(self.t.open_fds(), 3, "descriptors left");
        assert!(self.x.live.is_empty(), "images left");
        assert_eq!(self.x.loads, self.x.releases);
        assert_eq!(self.vfs.live_open_files(), 0, "F01 open files left");
    }
    pub fn spawn(&mut self, parent: Pid, path: &[u8], a: &[FileAction<'_>]) -> Result<Pid> {
        self.spawn_args(parent, path, (&[path], &[]), a)
    }
    pub fn spawn_args(
        &mut self,
        parent: Pid,
        path: &[u8],
        (argv, envp): Args2<'_>,
        a: &[FileAction<'_>],
    ) -> Result<Pid> {
        let r = self
            .t
            .spawn(&mut self.vfs, &mut self.x, parent, path, argv, envp, a, 0);
        self.ok();
        r
    }
    pub fn exec(&mut self, pid: Pid, path: &[u8], argv: &[&[u8]], envp: &[&[u8]]) -> Result<()> {
        let r = self
            .t
            .execve(&mut self.vfs, &mut self.x, pid, path, argv, envp);
        self.ok();
        r
    }
    pub fn exit(&mut self, pid: Pid, code: i32) {
        self.t.exit(&mut self.vfs, &mut self.x, pid, code).unwrap();
        self.ok();
    }
    pub fn kill(&mut self, caller: Pid, pid: Pid, sig: i32) -> Result<()> {
        let r = self.t.kill(&mut self.vfs, &mut self.x, caller, pid, sig);
        self.ok();
        r
    }
    pub fn wait(&mut self, caller: Pid, sel: Pid, opt: i32) -> Result<Waited> {
        let r = self.t.wait4(caller, sel, opt);
        self.ok();
        r
    }
    pub fn reaped(&mut self, caller: Pid, sel: Pid) -> (Pid, i32) {
        match self.wait(caller, sel, 0) {
            Ok(Waited::Reaped { pid, status }) => (pid, status),
            r => panic!("expected a reap, got {r:?}"),
        }
    }
    pub fn pipe(&mut self, caller: Pid) -> (i32, i32) {
        let r = self.t.pipe(caller).unwrap();
        self.ok();
        r
    }
    pub fn close(&mut self, caller: Pid, fd: i32) -> Result<()> {
        let r = self.t.close(&mut self.vfs, caller, fd);
        self.ok();
        r
    }
    pub fn read(&mut self, caller: Pid, fd: i32, buf: &mut [u8]) -> Result<Io> {
        let r = self.t.read(&mut self.vfs, caller, fd, buf);
        self.ok();
        r
    }
    pub fn write(&mut self, caller: Pid, fd: i32, b: &[u8]) -> Result<Io> {
        let r = self.t.write(&mut self.vfs, &mut self.x, caller, fd, b);
        self.ok();
        r
    }
}

pub fn errno<T: core::fmt::Debug>(r: Result<T>) -> Errno {
    match r {
        Err(Error::Errno(e)) => e,
        r => panic!("expected an errno, got {r:?}"),
    }
}

pub fn unsupported<T: core::fmt::Debug>(r: Result<T>) -> &'static str {
    match r {
        Err(Error::Unsupported(w)) => {
            assert!(
                !w.is_empty()
                    && w.len() <= 32
                    && w.bytes()
                        .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_'),
                "unsupported name {w:?}"
            );
            w
        }
        r => panic!("expected Unsupported, got {r:?}"),
    }
}
