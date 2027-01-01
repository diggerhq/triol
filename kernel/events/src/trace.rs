//! Trace runner (SEMANTICS.md section 9): replays `vectors/*.trace` against the
//! hub with a fake descriptor table of pipes and kqueues. Test configuration
//! only (`std` feature); the real file layer is F01.

extern crate std;

use std::collections::BTreeMap;
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

use crate::abi::{self, errno::*, KEvent, PollFd};
use crate::events::{Buf, Files, Hub, Level, Outcome, Probe, WaitId};

pub const FD_MIN: i32 = 3;
pub const FD_MAX: i32 = 15;
pub const PIPE_CAP: i64 = 64;
/// Trace-only errno for writes to a pipe with no reader.
pub const EPIPE: i32 = 32;

pub type TraceHub = Hub<4, 16, 4, 8>;

#[derive(Clone, Copy, Debug)]
enum Obj {
    PipeRead { pipe: usize, file: u64 },
    PipeWrite { pipe: usize, file: u64 },
    Kqueue { file: u64 },
}

#[derive(Clone, Copy, Debug, Default)]
struct Pipe {
    buffered: i64,
    read_fd: Option<i32>,
    write_fd: Option<i32>,
}

/// Fake file layer: descriptors 3..=15, pipes, kqueue descriptors.
#[derive(Default)]
pub struct Table {
    fds: BTreeMap<i32, Obj>,
    pipes: Vec<Pipe>,
    next_file: u64,
}

impl Files for Table {
    fn probe(&self, fd: i32) -> Option<Probe> {
        Some(match *self.fds.get(&fd)? {
            Obj::PipeRead { pipe, file } => {
                let p = self.pipes[pipe];
                Probe {
                    file,
                    read: Some(Level {
                        data: p.buffered,
                        eof: p.write_fd.is_none(),
                    }),
                    write: None,
                }
            }
            Obj::PipeWrite { pipe, file } => {
                let p = self.pipes[pipe];
                Probe {
                    file,
                    read: None,
                    write: Some(Level {
                        data: PIPE_CAP - p.buffered,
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

impl Table {
    fn free_fds(&self, n: usize) -> Option<Vec<i32>> {
        let v: Vec<i32> = (FD_MIN..=FD_MAX)
            .filter(|f| !self.fds.contains_key(f))
            .take(n)
            .collect();
        (v.len() == n).then_some(v)
    }
    fn file(&mut self) -> u64 {
        self.next_file += 1;
        self.next_file
    }
}

enum WaitBuf {
    Kevent(Vec<KEvent>),
    Poll(Vec<PollFd>),
}

struct Blocked {
    id: WaitId,
    buf: WaitBuf,
}

/// One trace run.
pub struct Runner {
    pub hub: TraceHub,
    pub files: Table,
    now_ms: u64,
    blocked: BTreeMap<String, Blocked>,
    out: String,
}

impl Default for Runner {
    fn default() -> Self {
        Self::new()
    }
}

fn ms(v: u64) -> u64 {
    v.saturating_mul(1_000_000)
}

pub fn errno_name(e: i32) -> String {
    match e {
        ENOENT => "ENOENT".into(),
        EBADF => "EBADF".into(),
        ENOMEM => "ENOMEM".into(),
        EINVAL => "EINVAL".into(),
        EMFILE => "EMFILE".into(),
        ENOTSUP => "ENOTSUP".into(),
        EPIPE => "EPIPE".into(),
        e => format!("E{e}"),
    }
}

fn parse_bits(s: &str, table: &[(&str, u64)]) -> Result<u64, String> {
    let mut v = 0;
    if s == "0" {
        return Ok(0);
    }
    for part in s.split('|') {
        if let Some(h) = part.strip_prefix("0x") {
            v |= u64::from_str_radix(h, 16).map_err(|_| format!("bad hex {part}"))?;
        } else if let Some((_, b)) = table.iter().find(|(n, _)| *n == part) {
            v |= b;
        } else {
            return Err(format!("unknown name {part}"));
        }
    }
    Ok(v)
}

fn print_bits(v: u64, table: &[(&str, u64)]) -> String {
    if v == 0 {
        return "0".into();
    }
    let mut parts = Vec::new();
    let mut rest = v;
    for (n, b) in table {
        if rest & b != 0 {
            parts.push(n.to_string());
            rest &= !b;
        }
    }
    if rest != 0 {
        parts.push(format!("{rest:#x}"));
    }
    parts.join("|")
}

const CHANGE_FLAGS: &[(&str, u64)] = &[
    ("add", abi::EV_ADD as u64),
    ("delete", abi::EV_DELETE as u64),
    ("enable", abi::EV_ENABLE as u64),
    ("disable", abi::EV_DISABLE as u64),
    ("oneshot", abi::EV_ONESHOT as u64),
    ("clear", abi::EV_CLEAR as u64),
    ("receipt", abi::EV_RECEIPT as u64),
    ("dispatch", abi::EV_DISPATCH as u64),
    ("udata_specific", abi::EV_UDATA_SPECIFIC as u64),
];
const OUT_FLAGS: &[(&str, u64)] = &[
    ("oneshot", abi::EV_ONESHOT as u64),
    ("clear", abi::EV_CLEAR as u64),
    ("receipt", abi::EV_RECEIPT as u64),
    ("dispatch", abi::EV_DISPATCH as u64),
    ("error", abi::EV_ERROR as u64),
    ("eof", abi::EV_EOF as u64),
];
const FFLAGS: &[(&str, u64)] = &[
    ("trigger", abi::NOTE_TRIGGER as u64),
    ("ffand", abi::NOTE_FFAND as u64),
    ("ffor", abi::NOTE_FFOR as u64),
    ("ffcopy", abi::NOTE_FFCOPY as u64),
    ("seconds", abi::NOTE_SECONDS as u64),
    ("useconds", abi::NOTE_USECONDS as u64),
    ("nseconds", abi::NOTE_NSECONDS as u64),
    ("absolute", abi::NOTE_ABSOLUTE as u64),
];
const POLL_BITS: &[(&str, u64)] = &[
    ("in", abi::POLLIN as u64),
    ("rdnorm", abi::POLLRDNORM as u64),
    ("out", abi::POLLOUT as u64),
    ("hup", abi::POLLHUP as u64),
    ("nval", abi::POLLNVAL as u64),
];

fn parse_filter(s: &str) -> Result<i16, String> {
    Ok(match s {
        "read" => abi::EVFILT_READ,
        "write" => abi::EVFILT_WRITE,
        "timer" => abi::EVFILT_TIMER,
        "user" => abi::EVFILT_USER,
        "proc" => abi::EVFILT_PROC,
        "vnode" => abi::EVFILT_VNODE,
        n => n.parse().map_err(|_| format!("bad filter {n}"))?,
    })
}

fn print_filter(f: i16) -> String {
    match f {
        abi::EVFILT_READ => "read".into(),
        abi::EVFILT_WRITE => "write".into(),
        abi::EVFILT_TIMER => "timer".into(),
        abi::EVFILT_USER => "user".into(),
        n => n.to_string(),
    }
}

fn parse_num<T: core::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad number {s}"))
}

fn parse_timeout(s: &str) -> Result<Option<u64>, String> {
    if s == "inf" {
        Ok(None)
    } else {
        Ok(Some(ms(parse_num(s)?)))
    }
}

fn parse_change(s: &str) -> Result<KEvent, String> {
    let f: Vec<&str> = s.split(',').collect();
    if f.len() != 6 {
        return Err(format!("change needs 6 fields: {s}"));
    }
    Ok(KEvent {
        filter: parse_filter(f[0])?,
        ident: parse_num(f[1])?,
        flags: parse_bits(f[2], CHANGE_FLAGS)? as u16,
        fflags: parse_bits(f[3], FFLAGS)? as u32,
        data: parse_num(f[4])?,
        udata: parse_num(f[5])?,
    })
}

impl Runner {
    pub fn new() -> Self {
        Self {
            hub: TraceHub::new(),
            files: Table::default(),
            now_ms: 0,
            blocked: BTreeMap::new(),
            out: String::new(),
        }
    }

    fn now(&self) -> u64 {
        ms(self.now_ms)
    }

    fn line(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    /// Print the `wake` line for the ids collected during one operation.
    fn wakes(&mut self, ids: Vec<WaitId>) {
        let mut woken: Vec<(u64, &String)> = Vec::new();
        for (name, b) in &self.blocked {
            if ids.contains(&b.id) {
                woken.push((self.hub.block_seq(b.id).unwrap_or(u64::MAX), name));
            }
        }
        if woken.is_empty() {
            return;
        }
        woken.sort();
        let names: Vec<&str> = woken.iter().map(|(_, n)| n.as_str()).collect();
        let l = format!("wake {}", names.join(" "));
        self.line(&l);
    }

    fn result(&mut self, op: &str, name: &str, r: Result<Outcome, i32>, buf: WaitBuf) {
        match r {
            Err(e) => {
                self.blocked.remove(name);
                let l = format!("{op} {name} err {}", errno_name(e));
                self.line(&l);
            }
            Ok(Outcome::Block(id)) => {
                let l = format!("{op} {name} blocked");
                self.line(&l);
                self.blocked.insert(name.into(), Blocked { id, buf });
            }
            Ok(Outcome::Done(n)) => {
                self.blocked.remove(name);
                let l = format!("{op} {name} = {n}");
                self.line(&l);
                match buf {
                    WaitBuf::Kevent(ev) => {
                        for e in &ev[..n] {
                            let l = format!(
                                "  ev {} {} {} {:#x} {} {}",
                                e.ident,
                                print_filter(e.filter),
                                print_bits(e.flags as u64, OUT_FLAGS),
                                e.fflags,
                                e.data,
                                e.udata
                            );
                            self.line(&l);
                        }
                    }
                    WaitBuf::Poll(fds) => {
                        for p in &fds {
                            let l = format!(
                                "  pfd {} {}",
                                p.fd,
                                print_bits(p.revents as u16 as u64, POLL_BITS)
                            );
                            self.line(&l);
                        }
                    }
                }
            }
        }
    }

    /// Run one trace line; Err is a malformed line (a trace error).
    pub fn op(&mut self, raw: &str) -> Result<(), String> {
        let text = raw.split('#').next().unwrap_or("").trim();
        if text.is_empty() {
            return Ok(());
        }
        let a: Vec<&str> = text.split_whitespace().collect();
        let mut ids: Vec<WaitId> = Vec::new();
        let now = self.now();
        let need = |n: usize| -> Result<(), String> {
            if a.len() < n {
                Err(format!("too few arguments: {text}"))
            } else {
                Ok(())
            }
        };
        match a[0] {
            "pipe" => match self.files.free_fds(2) {
                None => self.line("pipe err EMFILE"),
                Some(v) => {
                    let pipe = self.files.pipes.len();
                    self.files.pipes.push(Pipe {
                        buffered: 0,
                        read_fd: Some(v[0]),
                        write_fd: Some(v[1]),
                    });
                    let (fr, fw) = (self.files.file(), self.files.file());
                    self.files
                        .fds
                        .insert(v[0], Obj::PipeRead { pipe, file: fr });
                    self.files
                        .fds
                        .insert(v[1], Obj::PipeWrite { pipe, file: fw });
                    let l = format!("pipe {} {}", v[0], v[1]);
                    self.line(&l);
                }
            },
            "write" | "read" => {
                need(3)?;
                let fd: i32 = parse_num(a[1])?;
                let n: i64 = parse_num(a[2])?;
                let obj = self.files.fds.get(&fd).copied();
                let (pipe, writing) = match (a[0], obj) {
                    ("write", Some(Obj::PipeWrite { pipe, .. })) => (pipe, true),
                    ("read", Some(Obj::PipeRead { pipe, .. })) => (pipe, false),
                    _ => {
                        let l = format!("{} {fd} err EBADF", a[0]);
                        self.line(&l);
                        return Ok(());
                    }
                };
                let p = &mut self.files.pipes[pipe];
                if writing {
                    if p.read_fd.is_none() {
                        let l = format!("write {fd} err EPIPE");
                        self.line(&l);
                        return Ok(());
                    }
                    let k = n.max(0).min(PIPE_CAP - p.buffered);
                    p.buffered += k;
                    let peer = p.read_fd;
                    let l = format!("write {fd} {k}");
                    self.line(&l);
                    if let Some(r) = peer {
                        self.hub.fd_changed(&self.files, r, &mut |id| ids.push(id));
                    }
                } else {
                    let k = n.max(0).min(p.buffered);
                    p.buffered -= k;
                    let peer = p.write_fd;
                    let l = format!("read {fd} {k}");
                    self.line(&l);
                    if let Some(w) = peer {
                        self.hub.fd_changed(&self.files, w, &mut |id| ids.push(id));
                    }
                }
            }
            "close" => {
                need(2)?;
                let fd: i32 = parse_num(a[1])?;
                let Some(obj) = self.files.fds.remove(&fd) else {
                    let l = format!("close {fd} err EBADF");
                    self.line(&l);
                    return Ok(());
                };
                let peer = match obj {
                    Obj::PipeRead { pipe, .. } => {
                        let p = &mut self.files.pipes[pipe];
                        p.read_fd = None;
                        p.write_fd
                    }
                    Obj::PipeWrite { pipe, .. } => {
                        let p = &mut self.files.pipes[pipe];
                        p.write_fd = None;
                        p.read_fd
                    }
                    Obj::Kqueue { .. } => None,
                };
                let l = format!("close {fd} ok");
                self.line(&l);
                self.hub.fd_closed(fd, &mut |id| ids.push(id));
                if let Some(p) = peer {
                    self.hub.fd_changed(&self.files, p, &mut |id| ids.push(id));
                }
            }
            "kqueue" => match self.files.free_fds(1) {
                None => self.line("kqueue err EMFILE"),
                Some(v) => match self.hub.kqueue(v[0]) {
                    Err(e) => {
                        let l = format!("kqueue err {}", errno_name(e));
                        self.line(&l);
                    }
                    Ok(()) => {
                        let file = self.files.file();
                        self.files.fds.insert(v[0], Obj::Kqueue { file });
                        let l = format!("kqueue {}", v[0]);
                        self.line(&l);
                    }
                },
            },
            "kevent" => {
                need(5)?;
                let name = a[1];
                if self.blocked.contains_key(name) {
                    return Err(format!("name {name} is blocked"));
                }
                let kq: i32 = parse_num(a[2])?;
                let nevents: usize = parse_num(a[3])?;
                let timeout = parse_timeout(a[4])?;
                let changes = a[5..]
                    .iter()
                    .map(|c| parse_change(c))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut ev = vec![KEvent::default(); nevents];
                let r = self.hub.kevent(
                    &self.files,
                    kq,
                    &changes,
                    &mut ev,
                    timeout,
                    now,
                    &mut |id| ids.push(id),
                );
                // Wakes caused by the changes come before this call blocks,
                // so they never name the new wait.
                self.result("kevent", name, r, WaitBuf::Kevent(ev));
            }
            "poll" => {
                need(3)?;
                let name = a[1];
                if self.blocked.contains_key(name) {
                    return Err(format!("name {name} is blocked"));
                }
                let timeout = parse_timeout(a[2])?;
                let mut fds = Vec::new();
                for e in &a[3..] {
                    let (fd, ev) = e.split_once(':').ok_or(format!("bad pollfd {e}"))?;
                    fds.push(PollFd {
                        fd: parse_num(fd)?,
                        events: parse_bits(ev, POLL_BITS)? as i16,
                        revents: 0,
                    });
                }
                let r = self.hub.poll(&self.files, &mut fds, timeout, now);
                self.result("poll", name, r, WaitBuf::Poll(fds));
            }
            "resume" => {
                need(2)?;
                let name = a[1];
                let Some(mut b) = self.blocked.remove(name) else {
                    let l = format!("resume {name} err ENOWAIT");
                    self.line(&l);
                    return Ok(());
                };
                let (op, r) = match &mut b.buf {
                    WaitBuf::Kevent(ev) => (
                        "kevent",
                        self.hub.resume(&self.files, b.id, Buf::Kevent(ev), now),
                    ),
                    WaitBuf::Poll(fds) => (
                        "poll",
                        self.hub.resume(&self.files, b.id, Buf::Poll(fds), now),
                    ),
                };
                self.result(op, name, r, b.buf);
            }
            "cancel" => {
                need(2)?;
                let name = a[1];
                let live = match self.blocked.remove(name) {
                    Some(b) => self.hub.cancel(b.id),
                    None => false,
                };
                let l = format!("cancel {name} {}", if live { "live" } else { "dead" });
                self.line(&l);
            }
            "clock" => {
                need(2)?;
                let t: u64 = parse_num(a[1])?;
                if t < self.now_ms {
                    return Err(format!("clock goes backwards: {t}"));
                }
                self.now_ms = t;
                self.hub.advance(self.now(), &mut |id| ids.push(id));
            }
            "check" => {
                let l = match self.hub.check() {
                    Ok(()) => format!(
                        "check ok kqueues={} knotes={} waits={}",
                        self.hub.live_kqueues(),
                        self.hub.live_knotes(),
                        self.hub.live_waiters()
                    ),
                    Err(e) => format!("check fail {e}"),
                };
                self.line(&l);
            }
            op => return Err(format!("unknown operation {op}")),
        }
        self.wakes(ids);
        Ok(())
    }

    pub fn output(&self) -> &str {
        &self.out
    }
}

/// Replay a whole trace; Err names the failing line.
pub fn run(input: &str) -> Result<String, String> {
    let mut r = Runner::new();
    for (i, l) in input.lines().enumerate() {
        r.op(l).map_err(|e| format!("line {}: {e}", i + 1))?;
    }
    Ok(r.out)
}
