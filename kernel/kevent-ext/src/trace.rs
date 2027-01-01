//! Trace runner (SEMANTICS.md section 10): replays `vectors/*.trace` against
//! the engine, with descriptors from F07's layer over F01 (`kernel/vfs`) and
//! a fake port table. Test configuration only (`std` feature).

extern crate std;

use std::boxed::Box;
use std::collections::{BTreeMap, VecDeque};
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

use crate::abi::{self, errno::*, Kev};
use crate::engine::{Call, Engine, Outcome, Ports, Rcv, Target, WaitId, Wake};
use tirol_events::fdlayer::{FdLayer, EAGAIN, EPIPE};
use tirol_vfs::Vfs;

pub const FD_MAX: i32 = 15;
pub const PORTS_MAX: usize = 4;
pub const PORT_QUEUE: usize = 4;
pub const NUMER: u32 = 125;
pub const DENOM: u32 = 3;
pub const ENOSPC: i32 = 28;

pub type TraceEngine = Engine<6, 16, 4>;
pub type Table = FdLayer<Box<Vfs>>;

/// The port fake: receive rights with queues of message sizes.
#[derive(Default)]
pub struct FakePorts {
    made: u32,
    ports: BTreeMap<u32, VecDeque<u64>>,
}

impl FakePorts {
    pub fn create(&mut self) -> Result<u32, i32> {
        if self.ports.len() >= PORTS_MAX {
            return Err(ENOMEM);
        }
        self.made += 1;
        let name = self.made * 0x100 + 3;
        self.ports.insert(name, VecDeque::new());
        Ok(name)
    }
    pub fn send(&mut self, name: u32, size: u64) -> Result<(), i32> {
        let q = self.ports.get_mut(&name).ok_or(EINVAL)?;
        if q.len() >= PORT_QUEUE {
            return Err(ENOSPC);
        }
        q.push_back(size);
        Ok(())
    }
    pub fn recv(&mut self, name: u32) -> Result<Option<u64>, i32> {
        Ok(self.ports.get_mut(&name).ok_or(EINVAL)?.pop_front())
    }
    pub fn destroy(&mut self, name: u32) -> Result<(), i32> {
        self.ports.remove(&name).map(|_| ()).ok_or(EINVAL)
    }
}

impl Ports for FakePorts {
    fn queued(&self, name: u32) -> Option<usize> {
        self.ports.get(&name).map(|q| q.len())
    }
    fn receive(&mut self, name: u32, _buf: u64, size: u64, large: bool) -> Rcv {
        let q = self.ports.get_mut(&name).expect("receive on a live port");
        let need = q.front().copied().expect("receive with a message") + 8;
        if need <= size {
            q.pop_front();
            Rcv {
                kr: abi::MACH_MSG_SUCCESS,
                size: need,
            }
        } else {
            if !large {
                q.pop_front();
            }
            Rcv {
                kr: abi::MACH_RCV_TOO_LARGE,
                size: need,
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    K64,
    Qos,
}

struct Blocked {
    id: WaitId,
    form: Form,
    nevents: usize,
}

/// One trace run.
pub struct Runner {
    pub eng: TraceEngine,
    pub files: Table,
    pub ports: FakePorts,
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
        ENOSPC => "ENOSPC".into(),
        abi::EEXIST => "EEXIST".into(),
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
    ("vanished", abi::EV_VANISHED as u64),
];
const OUT_FLAGS: &[(&str, u64)] = &[
    ("oneshot", abi::EV_ONESHOT as u64),
    ("clear", abi::EV_CLEAR as u64),
    ("receipt", abi::EV_RECEIPT as u64),
    ("dispatch", abi::EV_DISPATCH as u64),
    ("udata_specific", abi::EV_UDATA_SPECIFIC as u64),
    ("vanished", abi::EV_VANISHED as u64),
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
    ("leeway", abi::NOTE_LEEWAY as u64),
    ("critical", abi::NOTE_CRITICAL as u64),
    ("background", abi::NOTE_BACKGROUND as u64),
    ("continuous", abi::NOTE_MACH_CONTINUOUS_TIME as u64),
    ("machtime", abi::NOTE_MACHTIME as u64),
    ("rcv_msg", abi::MACH_RCV_MSG as u64),
    ("rcv_large", abi::MACH_RCV_LARGE as u64),
];
const KFLAGS: &[(&str, u64)] = &[
    ("immediate", abi::KEVENT_FLAG_IMMEDIATE as u64),
    ("error_events", abi::KEVENT_FLAG_ERROR_EVENTS as u64),
    ("workq", abi::KEVENT_FLAG_WORKQ as u64),
    ("workloop", abi::KEVENT_FLAG_WORKLOOP as u64),
    ("must_exist", abi::KEVENT_FLAG_DYNAMIC_KQ_MUST_EXIST as u64),
    (
        "must_not_exist",
        abi::KEVENT_FLAG_DYNAMIC_KQ_MUST_NOT_EXIST as u64,
    ),
];

fn parse_filter(s: &str) -> Result<i16, String> {
    Ok(match s {
        "read" => abi::EVFILT_READ,
        "write" => abi::EVFILT_WRITE,
        "timer" => abi::EVFILT_TIMER,
        "machport" => abi::EVFILT_MACHPORT,
        "user" => abi::EVFILT_USER,
        "proc" => abi::EVFILT_PROC,
        "workloop" => abi::EVFILT_WORKLOOP,
        n => n.parse().map_err(|_| format!("bad filter {n}"))?,
    })
}

fn print_filter(f: i16) -> String {
    match f {
        abi::EVFILT_READ => "read".into(),
        abi::EVFILT_WRITE => "write".into(),
        abi::EVFILT_TIMER => "timer".into(),
        abi::EVFILT_MACHPORT => "machport".into(),
        abi::EVFILT_USER => "user".into(),
        n => n.to_string(),
    }
}

fn parse_num<T: core::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad number {s}"))
}

fn parse_change(s: &str) -> Result<Kev, String> {
    let f: Vec<&str> = s.split(',').collect();
    if !(6..=9).contains(&f.len()) {
        return Err(format!("change needs 6 to 9 fields: {s}"));
    }
    let opt = |i: usize| -> Result<i64, String> { f.get(i).map_or(Ok(0), |v| parse_num(v)) };
    Ok(Kev {
        filter: parse_filter(f[0])?,
        ident: parse_num(f[1])?,
        flags: parse_bits(f[2], CHANGE_FLAGS)? as u16,
        fflags: parse_bits(f[3], FFLAGS)? as u32,
        data: parse_num(f[4])?,
        udata: parse_num(f[5])?,
        qos: opt(6)? as i32,
        ext: [opt(7)? as u64, opt(8)? as u64, 0, 0],
        xflags: 0,
    })
}

fn parse_q(s: &str) -> Result<Target, String> {
    if s == "wq" {
        return Ok(Target::Workq);
    }
    let id = s
        .strip_prefix("wl:")
        .ok_or(format!("bad queue {s}"))
        .and_then(parse_num)?;
    Ok(Target::Workloop(id))
}

fn print_q(t: Target) -> String {
    match t {
        Target::Workq => "wq".into(),
        Target::Workloop(id) => format!("wl:{id}"),
        Target::Fd(fd) => format!("fd:{fd}"),
    }
}

/// Everything one operation asked of the scheduler.
#[derive(Default)]
struct Sink {
    waits: Vec<WaitId>,
    requests: Vec<Target>,
}

impl Sink {
    fn push(&mut self, w: Wake) {
        match w {
            Wake::Wait(id) => self.waits.push(id),
            Wake::Thread(t) => self.requests.push(t),
        }
    }
}

impl Runner {
    pub fn new() -> Self {
        Self {
            eng: TraceEngine::new(NUMER, DENOM),
            files: FdLayer::new(Box::new(Vfs::new()), FD_MAX),
            ports: FakePorts::default(),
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

    /// The `wake`, `request` and `unsupported` lines of one operation.
    fn tail(&mut self, sink: Sink) {
        let mut woken: Vec<(u64, String)> = Vec::new();
        for (name, b) in &self.blocked {
            if sink.waits.contains(&b.id) {
                woken.push((self.eng.block_seq(b.id).unwrap_or(u64::MAX), name.clone()));
            }
        }
        if !woken.is_empty() {
            woken.sort();
            let names: Vec<&str> = woken.iter().map(|(_, n)| n.as_str()).collect();
            let l = format!("wake {}", names.join(" "));
            self.line(&l);
        }
        for t in sink.requests {
            let l = format!("request {}", print_q(t));
            self.line(&l);
        }
        let mut unsup = Vec::new();
        self.eng
            .take_unsupported(&mut |u| unsup.push(u.to_string()));
        for u in unsup {
            let l = format!("unsupported {u}");
            self.line(&l);
        }
    }

    fn events(&mut self, form: Form, ev: &[Kev]) {
        for e in ev {
            let l = format!(
                "  ev {} {} {} {:#x} {} {} {} {} {}",
                e.ident,
                print_filter(e.filter),
                print_bits(e.flags as u64, OUT_FLAGS),
                e.fflags,
                e.data,
                e.udata,
                if form == Form::K64 { 0 } else { e.qos },
                e.ext[0],
                e.ext[1]
            );
            self.line(&l);
        }
    }

    fn result(
        &mut self,
        op: &str,
        name: &str,
        form: Form,
        nevents: usize,
        r: Result<Outcome, i32>,
        ev: &[Kev],
    ) {
        match r {
            Err(e) => {
                self.blocked.remove(name);
                let l = format!("{op} {name} err {}", errno_name(e));
                self.line(&l);
            }
            Ok(Outcome::Block(id)) => {
                let l = format!("{op} {name} blocked");
                self.line(&l);
                self.blocked
                    .insert(name.into(), Blocked { id, form, nevents });
            }
            Ok(Outcome::Done(n)) => {
                self.blocked.remove(name);
                let l = format!("{op} {name} = {n}");
                self.line(&l);
                self.events(form, &ev[..n]);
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
        let mut sink = Sink::default();
        let now = self.now();
        let need = |n: usize| -> Result<(), String> {
            if a.len() < n {
                Err(format!("too few arguments: {text}"))
            } else {
                Ok(())
            }
        };
        match a[0] {
            "pipe" => match self.files.pipe() {
                Err(e) => {
                    let l = format!("pipe err {}", errno_name(e));
                    self.line(&l);
                }
                Ok((r, w)) => {
                    let l = format!("pipe {r} {w}");
                    self.line(&l);
                }
            },
            "write" | "read" => {
                need(3)?;
                let fd: i32 = parse_num(a[1])?;
                let n: usize = parse_num::<i64>(a[2])?.max(0) as usize;
                let mut buf = vec![0u8; n];
                let r = if a[0] == "write" {
                    self.files.write(fd, &buf)
                } else {
                    self.files.read(fd, &mut buf)
                };
                let changed = match r {
                    Ok((k, c)) => {
                        let l = format!("{} {fd} {k}", a[0]);
                        self.line(&l);
                        c
                    }
                    Err(EAGAIN) => {
                        let l = format!("{} {fd} 0", a[0]);
                        self.line(&l);
                        Default::default()
                    }
                    Err(e) => {
                        let l = format!("{} {fd} err {}", a[0], errno_name(e));
                        self.line(&l);
                        return Ok(());
                    }
                };
                for f in changed.iter() {
                    self.eng.fd_changed(&self.files, f, &mut |w| sink.push(w));
                }
            }
            "close" => {
                need(2)?;
                let fd: i32 = parse_num(a[1])?;
                let changed = match self.files.close(fd) {
                    Ok(c) => c,
                    Err(e) => {
                        let l = format!("close {fd} err {}", errno_name(e));
                        self.line(&l);
                        return Ok(());
                    }
                };
                let l = format!("close {fd} ok");
                self.line(&l);
                self.eng.fd_closed(fd, &mut |w| sink.push(w));
                for p in changed.iter() {
                    self.eng.fd_changed(&self.files, p, &mut |w| sink.push(w));
                }
            }
            "kqueue" => match self.files.kqueue() {
                Err(e) => {
                    let l = format!("kqueue err {}", errno_name(e));
                    self.line(&l);
                }
                Ok(fd) => match self.eng.kqueue(fd) {
                    Err(e) => {
                        let _ = self.files.close(fd);
                        let l = format!("kqueue err {}", errno_name(e));
                        self.line(&l);
                    }
                    Ok(()) => {
                        let l = format!("kqueue {fd}");
                        self.line(&l);
                    }
                },
            },
            "port" => {
                let l = match self.ports.create() {
                    Ok(n) => format!("port {n}"),
                    Err(e) => format!("port err {}", errno_name(e)),
                };
                self.line(&l);
            }
            "send" => {
                need(3)?;
                let name: u32 = parse_num(a[1])?;
                let size: u64 = parse_num(a[2])?;
                match self.ports.send(name, size) {
                    Ok(()) => {
                        let l = format!("send {name} ok");
                        self.line(&l);
                        self.eng
                            .port_changed(&self.ports, name, &mut |w| sink.push(w));
                    }
                    Err(e) => {
                        let l = format!("send {name} err {}", errno_name(e));
                        self.line(&l);
                    }
                }
            }
            "recv" => {
                need(2)?;
                let name: u32 = parse_num(a[1])?;
                match self.ports.recv(name) {
                    Ok(Some(size)) => {
                        let l = format!("recv {name} {size}");
                        self.line(&l);
                        self.eng
                            .port_changed(&self.ports, name, &mut |w| sink.push(w));
                    }
                    Ok(None) => {
                        let l = format!("recv {name} empty");
                        self.line(&l);
                    }
                    Err(e) => {
                        let l = format!("recv {name} err {}", errno_name(e));
                        self.line(&l);
                    }
                }
            }
            "destroy" => {
                need(2)?;
                let name: u32 = parse_num(a[1])?;
                match self.ports.destroy(name) {
                    Ok(()) => {
                        let l = format!("destroy {name} ok");
                        self.line(&l);
                        self.eng.port_gone(name, &mut |w| sink.push(w));
                    }
                    Err(e) => {
                        let l = format!("destroy {name} err {}", errno_name(e));
                        self.line(&l);
                    }
                }
            }
            "kevent" => {
                need(7)?;
                let name = a[2];
                if self.blocked.contains_key(name) {
                    return Err(format!("name {name} is blocked"));
                }
                let nevents: usize = parse_num(a[4])?;
                let (call, form) = match a[1] {
                    "64" => {
                        let timeout = match a[5] {
                            "inf" => None,
                            t => Some(ms(parse_num(t)?)),
                        };
                        (
                            Call::Kevent64 {
                                kq: parse_num(a[3])?,
                                timeout,
                            },
                            Form::K64,
                        )
                    }
                    "qos" => (
                        Call::KeventQos {
                            kq: parse_num(a[3])?,
                        },
                        Form::Qos,
                    ),
                    "id" => (
                        Call::KeventId {
                            id: parse_num(a[3])?,
                        },
                        Form::Qos,
                    ),
                    c => return Err(format!("bad call {c}")),
                };
                if form == Form::Qos && a[5] != "-" {
                    return Err(format!("timeout must be - for {}", a[1]));
                }
                let kflags = parse_bits(a[6], KFLAGS)? as u32;
                let mut changes = a[7..]
                    .iter()
                    .map(|c| parse_change(c))
                    .collect::<Result<Vec<_>, _>>()?;
                if form == Form::K64 {
                    // kevent64_s has no qos field.
                    for c in &mut changes {
                        c.qos = 0;
                    }
                }
                let mut ev = vec![Kev::default(); nevents];
                let r = self.eng.kevent(
                    &self.files,
                    &mut self.ports,
                    call,
                    kflags,
                    &changes,
                    &mut ev,
                    now,
                    &mut |w| sink.push(w),
                );
                self.result("kevent", name, form, nevents, r, &ev);
            }
            "service" => {
                need(2)?;
                let t = parse_q(a[1])?;
                let mut ev = vec![Kev::default(); 8];
                let r = self
                    .eng
                    .service(&self.files, &mut self.ports, t, &mut ev, &mut |w| {
                        sink.push(w)
                    })
                    .map(Outcome::Done);
                self.result("service", a[1], Form::Qos, 8, r, &ev);
            }
            "resume" => {
                need(2)?;
                let name = a[1];
                let Some(b) = self.blocked.remove(name) else {
                    let l = format!("resume {name} err ENOWAIT");
                    self.line(&l);
                    return Ok(());
                };
                let mut ev = vec![Kev::default(); b.nevents];
                let r = self
                    .eng
                    .resume(&self.files, &mut self.ports, b.id, &mut ev, now);
                self.result("kevent", name, b.form, b.nevents, r, &ev);
            }
            "cancel" => {
                need(2)?;
                let name = a[1];
                let live = match self.blocked.remove(name) {
                    Some(b) => self.eng.cancel(b.id),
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
                self.eng.advance(self.now(), &mut |w| sink.push(w));
            }
            "check" => {
                let l = match self.eng.check() {
                    Ok(()) => format!(
                        "check ok kqueues={} knotes={} waits={}",
                        self.eng.live_kqueues(),
                        self.eng.live_knotes(),
                        self.eng.live_waiters()
                    ),
                    Err(e) => format!("check fail {e}"),
                };
                self.line(&l);
            }
            op => return Err(format!("unknown operation {op}")),
        }
        self.tail(sink);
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
