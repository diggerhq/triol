//! STUB (F01 stand-in) for the F07 QEMU harness: a minimal per-process
//! descriptor table with pipes and kqueue descriptors.
//!
//! Replaced by: F01's descriptor layer (`kernel/bsd`, PR #32, unmerged) once
//! merged. It exists only so the harness can drive the hub through
//! [`Files`]; it models the same objects as the host-side fake table in
//! `src/trace.rs` (pipe capacity 64, descriptors 3..=15, lowest free number
//! first), with real byte buffers. Pipes never block on read or write: an
//! empty read or a full write gives EAGAIN. Blocking is only done through
//! kevent/poll, which is what F07 tests.

use tirol_events::events::{Files, Level, Probe};

pub const FD_MIN: i32 = 3;
pub const FD_MAX: i32 = 15;
pub const PIPE_CAP: usize = 64;
const NPIPES: usize = 6;

/// Darwin errno values the stub returns besides those in `abi::errno`.
pub const EPIPE: i32 = 32;
pub const EAGAIN: i32 = 35;
pub const ENFILE: i32 = 23;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Obj {
    Free,
    PipeRead { pipe: usize, file: u64 },
    PipeWrite { pipe: usize, file: u64 },
    Kqueue { file: u64 },
}

#[derive(Clone, Copy)]
struct Pipe {
    used: bool,
    buf: [u8; PIPE_CAP],
    head: usize,
    len: usize,
    read_fd: Option<i32>,
    write_fd: Option<i32>,
}

const EMPTY_PIPE: Pipe = Pipe {
    used: false,
    buf: [0; PIPE_CAP],
    head: 0,
    len: 0,
    read_fd: None,
    write_fd: None,
};

pub struct Fds {
    fds: [Obj; FD_MAX as usize + 1],
    pipes: [Pipe; NPIPES],
    next_file: u64,
}

/// What a successful close released.
pub struct Closed {
    /// The other end of a pipe, still open: its readiness changed.
    pub peer: Option<i32>,
}

impl Fds {
    pub const fn new() -> Self {
        Self {
            fds: [Obj::Free; FD_MAX as usize + 1],
            pipes: [EMPTY_PIPE; NPIPES],
            next_file: 0,
        }
    }

    fn obj(&self, fd: i32) -> Obj {
        if (FD_MIN..=FD_MAX).contains(&fd) {
            self.fds[fd as usize]
        } else {
            Obj::Free
        }
    }

    fn free_fd(&self, skip: i32) -> Option<i32> {
        (FD_MIN..=FD_MAX).find(|&f| f != skip && self.fds[f as usize] == Obj::Free)
    }

    fn file(&mut self) -> u64 {
        self.next_file += 1;
        self.next_file
    }

    pub fn is_open(&self, fd: i32) -> bool {
        self.obj(fd) != Obj::Free
    }

    pub fn pipe(&mut self) -> Result<(i32, i32), i32> {
        let r = self.free_fd(-1).ok_or(tirol_events::abi::errno::EMFILE)?;
        let w = self.free_fd(r).ok_or(tirol_events::abi::errno::EMFILE)?;
        let p = self.pipes.iter().position(|p| !p.used).ok_or(ENFILE)?;
        self.pipes[p] = Pipe {
            used: true,
            read_fd: Some(r),
            write_fd: Some(w),
            ..EMPTY_PIPE
        };
        let (fr, fw) = (self.file(), self.file());
        self.fds[r as usize] = Obj::PipeRead { pipe: p, file: fr };
        self.fds[w as usize] = Obj::PipeWrite { pipe: p, file: fw };
        Ok((r, w))
    }

    pub fn kqueue(&mut self) -> Result<i32, i32> {
        let fd = self.free_fd(-1).ok_or(tirol_events::abi::errno::EMFILE)?;
        let file = self.file();
        self.fds[fd as usize] = Obj::Kqueue { file };
        Ok(fd)
    }

    pub fn close(&mut self, fd: i32) -> Result<Closed, i32> {
        let o = self.obj(fd);
        let peer = match o {
            Obj::Free => return Err(tirol_events::abi::errno::EBADF),
            Obj::PipeRead { pipe, .. } => {
                let p = &mut self.pipes[pipe];
                p.read_fd = None;
                p.len = 0;
                p.write_fd
            }
            Obj::PipeWrite { pipe, .. } => {
                let p = &mut self.pipes[pipe];
                p.write_fd = None;
                p.read_fd
            }
            Obj::Kqueue { .. } => None,
        };
        if let Obj::PipeRead { pipe, .. } | Obj::PipeWrite { pipe, .. } = o {
            let p = &mut self.pipes[pipe];
            if p.read_fd.is_none() && p.write_fd.is_none() {
                *p = EMPTY_PIPE;
            }
        }
        self.fds[fd as usize] = Obj::Free;
        Ok(Closed { peer })
    }

    /// Returns bytes taken and the write end whose readiness changed.
    pub fn read(&mut self, fd: i32, out: &mut [u8]) -> Result<(usize, Option<i32>), i32> {
        let Obj::PipeRead { pipe, .. } = self.obj(fd) else {
            return Err(tirol_events::abi::errno::EBADF);
        };
        let p = &mut self.pipes[pipe];
        if p.len == 0 {
            return if p.write_fd.is_none() {
                Ok((0, None))
            } else {
                Err(EAGAIN)
            };
        }
        let n = out.len().min(p.len);
        for b in out[..n].iter_mut() {
            *b = p.buf[p.head];
            p.head = (p.head + 1) % PIPE_CAP;
        }
        p.len -= n;
        Ok((n, p.write_fd))
    }

    /// Returns bytes accepted and the read end whose readiness changed.
    pub fn write(&mut self, fd: i32, data: &[u8]) -> Result<(usize, Option<i32>), i32> {
        let Obj::PipeWrite { pipe, .. } = self.obj(fd) else {
            return Err(tirol_events::abi::errno::EBADF);
        };
        let p = &mut self.pipes[pipe];
        if p.read_fd.is_none() {
            return Err(EPIPE);
        }
        let n = data.len().min(PIPE_CAP - p.len);
        if n == 0 && !data.is_empty() {
            return Err(EAGAIN);
        }
        for &b in &data[..n] {
            p.buf[(p.head + p.len) % PIPE_CAP] = b;
            p.len += 1;
        }
        Ok((n, p.read_fd))
    }
}

impl Files for Fds {
    fn probe(&self, fd: i32) -> Option<Probe> {
        Some(match self.obj(fd) {
            Obj::Free => return None,
            Obj::PipeRead { pipe, file } => {
                let p = &self.pipes[pipe];
                Probe {
                    file,
                    read: Some(Level {
                        data: p.len as i64,
                        eof: p.write_fd.is_none(),
                    }),
                    write: None,
                }
            }
            Obj::PipeWrite { pipe, file } => {
                let p = &self.pipes[pipe];
                Probe {
                    file,
                    read: None,
                    write: Some(Level {
                        data: (PIPE_CAP - p.len) as i64,
                        eof: p.read_fd.is_none(),
                    }),
                }
            }
            Obj::Kqueue { file } => Probe {
                file,
                read: None,
                write: None,
            },
        })
    }
}
