//! Host harness shared by the integration tests: a user address space, real
//! F01 descriptors (through F07's layer), real F04 ports behind the
//! [`Ports`] trait, and a one-vCPU "scheduler" that parks blocked calls and
//! runs workqueue threads for thread requests.
#![allow(dead_code)]

use std::boxed::Box;

use tirol_events::fdlayer::FdLayer;
use tirol_kevent_ext::abi::{self, Kev};
use tirol_kevent_ext::calls::{self, Pending, Sys, UserMem};
use tirol_kevent_ext::engine::{Engine, Ports, Rcv, Target, Wake};
use tirol_mach::abi as mabi;
use tirol_mach::msg::{encode_send, parse_send, Desc, MAX_RECV};
use tirol_mach::{Ipc, MsgErr, TaskId};
use tirol_vfs::Vfs;

pub const BASE: u64 = 0x1000_0000;
pub const MEM: usize = 0x10000;
pub const CHANGES: u64 = BASE;
pub const EVENTS: u64 = BASE + 0x4000;
pub const TIMESPEC: u64 = BASE + 0x8000;
pub const RCVBUF: u64 = BASE + 0x9000;

pub type Eng = Engine<8, 32, 4>;

/// Flat user memory at BASE; everything else faults.
pub struct Mem(pub Vec<u8>);

impl Mem {
    pub fn new() -> Self {
        Mem(vec![0; MEM])
    }
    fn range(&self, va: u64, n: usize) -> Option<std::ops::Range<usize>> {
        let off = va.checked_sub(BASE)? as usize;
        let end = off.checked_add(n)?;
        (end <= self.0.len()).then_some(off..end)
    }
    pub fn put(&mut self, va: u64, b: &[u8]) {
        let r = self.range(va, b.len()).expect("in range");
        self.0[r].copy_from_slice(b);
    }
    pub fn get(&self, va: u64, n: usize) -> Vec<u8> {
        self.0[self.range(va, n).expect("in range")].to_vec()
    }
}

impl UserMem for Mem {
    fn read(&self, va: u64, buf: &mut [u8]) -> bool {
        match self.range(va, buf.len()) {
            Some(r) => {
                buf.copy_from_slice(&self.0[r]);
                true
            }
            None => false,
        }
    }
    fn write(&mut self, va: u64, buf: &[u8]) -> bool {
        match self.range(va, buf.len()) {
            Some(r) => {
                self.0[r].copy_from_slice(buf);
                true
            }
            None => false,
        }
    }
}

/// F04's IPC for one task, as the engine sees it. A direct receive writes the
/// message into the task's memory (through a staging copy here).
pub struct MachPorts {
    pub ipc: Box<Ipc>,
    pub task: TaskId,
    pub staged: Vec<(u64, Vec<u8>)>,
}

impl Ports for MachPorts {
    fn queued(&self, name: u32) -> Option<usize> {
        self.ipc.queued(self.task, name)
    }
    fn receive(&mut self, name: u32, buf: u64, size: u64, large: bool) -> Rcv {
        // F04 has no MACH_RCV_LARGE (it always destroys a too-large message);
        // the scenarios never set it.
        assert!(!large, "F04 has no MACH_RCV_LARGE");
        let mut got = Vec::new();
        let r = self.ipc.receive(
            self.task,
            name,
            size.min(u32::MAX as u64) as u32,
            &mut |b| {
                got.extend_from_slice(b);
                true
            },
        );
        match r {
            Ok(()) => {
                let n = got.len() as u64;
                self.staged.push((buf, got));
                Rcv { kr: 0, size: n }
            }
            Err(MsgErr::Ret(kr)) => Rcv { kr, size: 0 },
            Err(e) => panic!("receive: {e:?}"),
        }
    }
}

pub struct World {
    pub eng: Eng,
    pub files: FdLayer<Box<Vfs>>,
    pub ports: MachPorts,
    pub mem: Mem,
    pub now: u64,
    /// Waits woken and not yet resumed.
    pub woken: Vec<tirol_events::events::WaitId>,
    /// Thread requests posted and not yet run.
    pub requests: Vec<Target>,
}

pub fn ms(v: u64) -> u64 {
    v * 1_000_000
}

impl World {
    pub fn new() -> Self {
        let mut ipc = Box::new(Ipc::new());
        let task = ipc.create_task().expect("task");
        World {
            eng: Eng::new(125, 3),
            files: FdLayer::new(Box::new(Vfs::new()), 15),
            ports: MachPorts {
                ipc,
                task,
                staged: Vec::new(),
            },
            mem: Mem::new(),
            now: 0,
            woken: Vec::new(),
            requests: Vec::new(),
        }
    }

    fn sink(woken: &mut Vec<tirol_events::events::WaitId>, req: &mut Vec<Target>, w: Wake) {
        match w {
            Wake::Wait(id) => woken.push(id),
            Wake::Thread(t) => {
                if !req.contains(&t) {
                    req.push(t)
                }
            }
        }
    }

    fn flush_staged(&mut self) {
        for (va, b) in self.ports.staged.drain(..) {
            self.mem.put(va, &b);
        }
    }

    pub fn kqueue(&mut self) -> i32 {
        let fd = self.files.kqueue().expect("fd");
        self.eng.kqueue(fd).expect("kqueue");
        fd
    }

    /// A raw trap: x16 = nr, x0..x7 = a.
    pub fn trap(&mut self, nr: u64, a: [u64; 8]) -> Sys {
        let (woken, req) = (&mut self.woken, &mut self.requests);
        let r = calls::syscall(
            &mut self.eng,
            &self.files,
            &mut self.ports,
            &mut self.mem,
            nr,
            a,
            self.now,
            &mut |w| Self::sink(woken, req, w),
        )
        .expect("kevent call");
        self.flush_staged();
        r
    }

    fn put_changes(&mut self, form: calls::Form, ch: &[Kev]) {
        for (i, c) in ch.iter().enumerate() {
            match form {
                calls::Form::K64 => self.mem.put(CHANGES + 48 * i as u64, &c.encode64()),
                calls::Form::Qos => self.mem.put(CHANGES + 72 * i as u64, &c.encode_qos()),
            }
        }
    }

    pub fn events(&self, form: calls::Form, n: usize) -> Vec<Kev> {
        (0..n)
            .map(|i| match form {
                calls::Form::K64 => {
                    let b = self.mem.get(EVENTS + 48 * i as u64, 48);
                    Kev::decode64(b.as_slice().try_into().unwrap())
                }
                calls::Form::Qos => {
                    let b = self.mem.get(EVENTS + 72 * i as u64, 72);
                    Kev::decode_qos(b.as_slice().try_into().unwrap())
                }
            })
            .collect()
    }

    /// kevent64(kq, changes, nevents, flags, timeout ms or forever).
    pub fn kevent64(&mut self, kq: i32, ch: &[Kev], ne: usize, flags: u32, t: Option<u64>) -> Sys {
        self.put_changes(calls::Form::K64, ch);
        let ts = match t {
            None => 0,
            Some(v) => {
                let mut b = [0u8; 16];
                b[..8].copy_from_slice(&((v / 1000) as i64).to_le_bytes());
                b[8..].copy_from_slice(&(((v % 1000) * 1_000_000) as i64).to_le_bytes());
                self.mem.put(TIMESPEC, &b);
                TIMESPEC
            }
        };
        let a = [
            kq as i64 as u64,
            CHANGES,
            ch.len() as u64,
            EVENTS,
            ne as u64,
            flags as u64,
            ts,
            0,
        ];
        self.trap(abi::SYS_KEVENT64, a)
    }

    /// kevent_qos(kq, changes, nevents, NULL, NULL, flags).
    pub fn kevent_qos(&mut self, kq: i32, ch: &[Kev], ne: usize, flags: u32) -> Sys {
        self.put_changes(calls::Form::Qos, ch);
        let a = [
            kq as i64 as u64,
            CHANGES,
            ch.len() as u64,
            EVENTS,
            ne as u64,
            0,
            0,
            flags as u64,
        ];
        self.trap(abi::SYS_KEVENT_QOS, a)
    }

    /// kevent_id(id, changes, nevents, NULL, NULL, flags).
    pub fn kevent_id(&mut self, id: u64, ch: &[Kev], ne: usize, flags: u32) -> Sys {
        self.put_changes(calls::Form::Qos, ch);
        let a = [
            id,
            CHANGES,
            ch.len() as u64,
            EVENTS,
            ne as u64,
            0,
            0,
            flags as u64,
        ];
        self.trap(abi::SYS_KEVENT_ID, a)
    }

    pub fn resume(&mut self, p: Pending) -> Sys {
        let r = calls::resume(
            &mut self.eng,
            &self.files,
            &mut self.ports,
            &mut self.mem,
            p,
            self.now,
        );
        self.flush_staged();
        r
    }

    /// Advance the clock to `t` ms.
    pub fn clock(&mut self, t: u64) {
        self.now = ms(t);
        let (woken, req) = (&mut self.woken, &mut self.requests);
        self.eng
            .advance(self.now, &mut |w| Self::sink(woken, req, w));
    }

    /// Run one workqueue thread for the oldest request: the upcall asks the
    /// engine for the kqueue's events (as K01's thread would).
    pub fn run_thread(&mut self) -> Option<(Target, Vec<Kev>)> {
        if self.requests.is_empty() {
            return None;
        }
        let t = self.requests.remove(0);
        let mut out = [Kev::default(); 8];
        let (woken, req) = (&mut self.woken, &mut self.requests);
        let n = self
            .eng
            .service(&self.files, &mut self.ports, t, &mut out, &mut |w| {
                Self::sink(woken, req, w)
            })
            .ok()?;
        self.flush_staged();
        Some((t, out[..n].to_vec()))
    }

    // ---- F04 ---------------------------------------------------------------

    pub fn port(&mut self) -> u32 {
        self.ports.ipc.alloc_receive(self.ports.task).expect("port")
    }

    /// mach_msg send of `data` to `name` (MAKE_SEND from our receive right),
    /// then the port hook.
    pub fn send(&mut self, name: u32, id: i32, data: &[u8]) {
        let mut b = [0u8; 512];
        let n = encode_send(
            &mut b,
            (name, mabi::MAKE_SEND),
            (0, 0),
            id,
            None::<&[Desc]>,
            data,
        );
        let m = parse_send(&b[..n]).expect("parse");
        self.ports.ipc.send(self.ports.task, &m).expect("send");
        let (woken, req) = (&mut self.woken, &mut self.requests);
        self.eng
            .port_changed(&self.ports, name, &mut |w| Self::sink(woken, req, w));
    }

    /// A plain mach_msg receive by the program, then the port hook.
    pub fn recv(&mut self, name: u32) -> Vec<u8> {
        let mut got = Vec::new();
        self.ports
            .ipc
            .receive(self.ports.task, name, MAX_RECV as u32, &mut |b| {
                got.extend_from_slice(b);
                true
            })
            .expect("recv");
        let (woken, req) = (&mut self.woken, &mut self.requests);
        self.eng
            .port_changed(&self.ports, name, &mut |w| Self::sink(woken, req, w));
        got
    }

    /// Drop the receive right: the port dies, then the hook.
    pub fn destroy(&mut self, name: u32) {
        let kr = self
            .ports
            .ipc
            .mod_refs(self.ports.task, name, mabi::RIGHT_RECEIVE, -1);
        assert_eq!(kr, 0);
        let (woken, req) = (&mut self.woken, &mut self.requests);
        self.eng.port_gone(name, &mut |w| Self::sink(woken, req, w));
    }
}

pub fn kev(filter: i16, ident: u64, flags: u16, fflags: u32, data: i64, udata: u64) -> Kev {
    Kev {
        ident,
        filter,
        flags,
        fflags,
        data,
        udata,
        ..Kev::default()
    }
}

pub fn done(s: Sys) -> usize {
    match s {
        Sys::Ret(Ok(n)) => n as usize,
        other => panic!("expected a count, got {other:?}"),
    }
}
