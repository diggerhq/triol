//! Test configuration only: a stand-in for F06's process table behind `Lifecycle`, with
//! F06's observable rules (inherit, file actions in order with xnu's `PSFA_CLOSE` EBADF,
//! close-on-exec, all-or-nothing spawn, exec that keeps the caller on failure, zombies
//! until reaped, orphans to pid 1). The real F06 crate is exercised by `f06/`.
#![allow(dead_code)]

use std::collections::BTreeMap;
use tirol_spawn::*;

pub const FDS: i32 = 32;

#[derive(Clone, Debug)]
pub struct P {
    pub pid: Pid,
    pub ppid: Pid,
    pub state: PState,
    /// fd -> (what, cloexec)
    pub fds: BTreeMap<i32, (String, bool)>,
    pub path: Vec<u8>,
    pub argv: Vec<Vec<u8>>,
}

#[derive(Default)]
pub struct Stub {
    pub procs: Vec<P>,
    pub files: BTreeMap<Vec<u8>, (Vec<u8>, bool)>,
    pub lastpid: Pid,
    pub clock: u64,
    pub loads: Vec<(Pid, Vec<u8>, Vec<Vec<u8>>)>,
    pub discards: u32,
}

/// A thin arm64 MH_EXECUTE header (32 bytes).
pub fn macho(cputype: u32, subtype: u32, filetype: u32, magic: u32) -> Vec<u8> {
    let mut v = Vec::new();
    for w in [magic, cputype, subtype, filetype, 0, 0, 0, 0] {
        v.extend_from_slice(&w.to_le_bytes());
    }
    v
}

pub fn arm64() -> Vec<u8> {
    macho(0x0100_000c, 0, 2, 0xfeed_facf)
}

impl Stub {
    pub fn new() -> Stub {
        let mut s = Stub {
            lastpid: 1,
            clock: 1_700_000_000,
            ..Default::default()
        };
        let mut fds = BTreeMap::new();
        for i in 0..3 {
            fds.insert(i, (format!("console{i}"), false));
        }
        s.procs.push(P {
            pid: 1,
            ppid: 0,
            state: PState::Live,
            fds,
            path: b"/sbin/launchd".to_vec(),
            argv: vec![],
        });
        for p in [
            "/bin/sh",
            "/bin/true",
            "/bin/cat",
            "/usr/bin/env",
            "/sbin/launchd",
        ] {
            s.add(p, &arm64(), true);
        }
        s
    }

    pub fn add(&mut self, path: &str, data: &[u8], exec: bool) {
        self.files
            .insert(path.as_bytes().to_vec(), (data.to_vec(), exec));
    }

    fn get(&self, pid: Pid) -> Option<&P> {
        self.procs.iter().find(|p| p.pid == pid)
    }
    fn get_mut(&mut self, pid: Pid) -> Option<&mut P> {
        self.procs.iter_mut().find(|p| p.pid == pid)
    }

    pub fn fds(&self, pid: Pid) -> Vec<i32> {
        self.get(pid)
            .map(|p| p.fds.keys().copied().collect())
            .unwrap_or_default()
    }

    pub fn open_fd(&mut self, pid: Pid, fd: i32, what: &str, cloexec: bool) {
        self.get_mut(pid)
            .unwrap()
            .fds
            .insert(fd, (what.to_string(), cloexec));
    }

    pub fn exit(&mut self, pid: Pid, code: i32) {
        let p = self.get_mut(pid).unwrap();
        p.state = PState::Zombie((code & 0xff) << 8);
        p.fds.clear();
        for c in self.procs.iter_mut() {
            if c.ppid == pid {
                c.ppid = 1;
            }
        }
    }

    pub fn reap(&mut self, pid: Pid) {
        let i = self.procs.iter().position(|p| p.pid == pid).unwrap();
        assert!(matches!(self.procs[i].state, PState::Zombie(_)));
        self.procs.remove(i);
    }

    fn load(&mut self, pid: Pid, path: &[u8], argv: &[&[u8]]) -> Result<()> {
        match self.files.get(path) {
            None => Err(Errno::ENOENT.into()),
            Some((d, _)) if d.len() < 4 || d[..4] != 0xfeed_facfu32.to_le_bytes() => {
                Err(Errno::ENOEXEC.into())
            }
            Some(_) => {
                self.loads.push((
                    pid,
                    path.to_vec(),
                    argv.iter().map(|a| a.to_vec()).collect(),
                ));
                Ok(())
            }
        }
    }
}

impl Lifecycle for Stub {
    fn fd_limit(&self) -> i32 {
        FDS
    }
    fn state(&self, pid: Pid) -> PState {
        self.get(pid).map(|p| p.state).unwrap_or(PState::Free)
    }
    fn ppid(&self, pid: Pid) -> Option<Pid> {
        self.get(pid).map(|p| p.ppid)
    }
    fn fd_open(&self, pid: Pid, fd: i32) -> bool {
        self.get(pid).is_some_and(|p| p.fds.contains_key(&fd))
    }
    fn pids(&self, out: &mut [Pid]) -> usize {
        for (i, p) in self.procs.iter().enumerate() {
            out[i] = p.pid;
        }
        self.procs.len()
    }
    fn head(&mut self, _pid: Pid, path: &[u8], buf: &mut [u8]) -> Result<usize> {
        match self.files.get(path) {
            None => Err(Errno::ENOENT.into()),
            Some((_, false)) => Err(Errno::EACCES.into()),
            Some((d, true)) => {
                let n = d.len().min(buf.len());
                buf[..n].copy_from_slice(&d[..n]);
                Ok(n)
            }
        }
    }
    fn spawn(
        &mut self,
        parent: Pid,
        path: &[u8],
        argv: &[&[u8]],
        _envp: &[&[u8]],
        actions: &[FileAction<'_>],
    ) -> Result<Pid> {
        let mut fds = self
            .get(parent)
            .ok_or(Error::Errno(Errno::ESRCH))?
            .fds
            .clone();
        for a in actions {
            match *a {
                FileAction::Open { fd, path, .. } => {
                    if !(0..FDS).contains(&fd) {
                        return Err(Errno::EBADF.into());
                    }
                    if !self.files.contains_key(path) {
                        return Err(Errno::ENOENT.into());
                    }
                    fds.insert(fd, (String::from_utf8_lossy(path).into_owned(), false));
                }
                FileAction::Close(fd) => {
                    if fds.remove(&fd).is_none() {
                        return Err(Errno::EBADF.into());
                    }
                }
                FileAction::Dup2 { from, to } => {
                    let Some(e) = fds.get(&from).cloned() else {
                        return Err(Errno::EBADF.into());
                    };
                    if !(0..FDS).contains(&to) {
                        return Err(Errno::EBADF.into());
                    }
                    if from != to {
                        fds.insert(to, (e.0, false));
                    }
                }
                FileAction::Inherit(fd) => match fds.get_mut(&fd) {
                    Some(e) => e.1 = false,
                    None => return Err(Errno::EBADF.into()),
                },
            }
        }
        fds.retain(|_, e| !e.1);
        let mut pid = self.lastpid + 1;
        while self.get(pid).is_some() {
            pid += 1;
        }
        self.load(pid, path, argv)?;
        self.lastpid = pid;
        self.procs.push(P {
            pid,
            ppid: parent,
            state: PState::Live,
            fds,
            path: path.to_vec(),
            argv: argv.iter().map(|a| a.to_vec()).collect(),
        });
        Ok(pid)
    }
    fn execve(&mut self, pid: Pid, path: &[u8], argv: &[&[u8]], _envp: &[&[u8]]) -> Result<()> {
        self.load(pid, path, argv)?;
        let p = self.get_mut(pid).unwrap();
        p.path = path.to_vec();
        p.argv = argv.iter().map(|a| a.to_vec()).collect();
        p.fds.retain(|_, e| !e.1);
        Ok(())
    }
    fn discard(&mut self, parent: Pid, child: Pid) {
        let i = self.procs.iter().position(|p| p.pid == child).unwrap();
        assert_eq!(self.procs[i].ppid, parent);
        self.procs.remove(i);
        self.discards += 1;
    }
    fn now(&self) -> (u64, u64) {
        (self.clock, 250_000)
    }
}

pub struct Sys {
    pub lc: Stub,
    pub s: Spawner,
}

pub const ROOT: Cred = Cred::of(0, 0);
pub const USER: Cred = Cred::of(501, 20);

impl Sys {
    pub fn new() -> Sys {
        Sys {
            lc: Stub::new(),
            s: Spawner::new(ROOT, b"/sbin/launchd"),
        }
    }

    pub fn spawn(&mut self, parent: Pid, path: &str, argv: &[&str], attr: &Attr) -> Result<Pid> {
        self.spawn_fa(parent, path, argv, &[], attr)
    }

    pub fn spawn_fa(
        &mut self,
        parent: Pid,
        path: &str,
        argv: &[&str],
        fa: &[FileAction<'_>],
        attr: &Attr,
    ) -> Result<Pid> {
        let av: Vec<&[u8]> = argv.iter().map(|a| a.as_bytes()).collect();
        let r = self.s.spawn(
            &mut self.lc,
            parent,
            path.as_bytes(),
            &av,
            &[b"PATH=/bin"],
            fa,
            attr,
        );
        self.s.check(&self.lc).unwrap();
        r
    }

    pub fn last_argv(&self) -> Vec<String> {
        self.lc
            .loads
            .last()
            .unwrap()
            .2
            .iter()
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect()
    }

    pub fn exit(&mut self, pid: Pid, code: i32) {
        self.lc.exit(pid, code);
        self.s.sync(&self.lc);
    }

    pub fn reap(&mut self, pid: Pid) {
        self.lc.reap(pid);
        self.s.sync(&self.lc);
    }
}
