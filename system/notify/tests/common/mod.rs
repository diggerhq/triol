//! Test-only stand-in for the guest: each process is an F04 task with its own A06 address
//! space and one RW message page; `Mach` copies the buffer into guest memory and calls
//! F04's real trap layer (`Ipc::trap`). Not a guest run.
//!
//! Stubs (README, "Stubs"):
//! - launchd (Y01, PR #194, not merged): process 0 runs F05's bootstrap server, which
//!   answers the same `check_in2`/`look_up2` routines Y01's launchd serves. The daemons
//!   check in by name and clients look them up exactly as they would with Y01.
//! - the audit trailer (F04 has none): when a process's send grows the queue of a watched
//!   server port, the harness records that process's pid for the message, and the server's
//!   `Host::sender` takes it when it receives. That is what the kernel's trailer would say.
//! - process start (F06 not merged): `add_proc` makes a task and installs its bootstrap
//!   send right with `Ipc::insert_send`.
#![allow(dead_code)]
use std::collections::VecDeque;
use tirol_mach::abi::{
    TRAP_MACH_MSG, TRAP_PORT_DEALLOCATE, TRAP_PORT_MOD_REFS, TRAP_REPLY_PORT, TRAP_TASK_SELF,
};
use tirol_mach::*;
use tirol_memory::*;
use tirol_mig::bootstrap::{self, Server};
use tirol_mig::port::{self as mport, Mach};
use tirol_mig::wire::*;
use tirol_notify::client::{pb, Conn};
use tirol_notify::distnoted::Distnoted;
use tirol_notify::host::Host;
use tirol_notify::notifyd::Notifyd;
use tirol_notify::pboard::Pboard;
use tirol_notify::wire::*;

pub const BASE: u64 = 0x4000_0000;
pub const PAGE: u64 = 16 * 1024;
pub const FRAMES: usize = 512;
pub const BUF: u64 = 0x10_0000;
pub const LAUNCHD: usize = 0;

struct NoHw;
impl HwSink for NoHw {
    fn push(&mut self, _: Action) {}
}

pub struct Proc {
    pub id: TaskId,
    pub space: AddressSpace<8>,
    pub me: u32,
    pub bootstrap: u32,
}

/// A server port whose senders are stamped.
pub struct Watch {
    pub task: TaskId,
    pub port: u32,
    pub senders: VecDeque<u32>,
}

pub struct Guest {
    pub ipc: Ipc,
    pub mem: SliceMemory<'static>,
    frames: FrameAllocator<FRAMES>,
    pub procs: Vec<Option<Proc>>,
    pub unsupported: Vec<String>,
    pub watches: Vec<Watch>,
    /// When the system has nothing left to run, this process dies (a test hook for an
    /// owner quitting while a reader waits on its promise).
    pub kill_when_idle: Option<usize>,
}

pub fn pid_of(p: usize) -> u32 {
    p as u32 + 1
}

impl Guest {
    pub fn new() -> Guest {
        let ram: &'static mut [u8] =
            Box::leak(vec![0xAAu8; FRAMES * PAGE as usize].into_boxed_slice());
        Guest {
            ipc: Ipc::new(),
            mem: SliceMemory::new(BASE, ram).unwrap(),
            frames: FrameAllocator::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &[]).unwrap(),
            procs: vec![],
            unsupported: vec![],
            watches: vec![],
            kill_when_idle: None,
        }
    }

    pub fn add_proc(&mut self) -> usize {
        let i = self.procs.len();
        let layout = Layout {
            lo: PAGE,
            hi: 1 << 47,
        };
        let mut s = AddressSpace::<8>::new(&mut self.frames, 1 + i as u16, layout).unwrap();
        s.map_zeroed(
            &mut self.frames,
            &mut self.mem,
            &mut NoHw,
            BUF,
            PAGE,
            Perm::RW,
            Perm::RW,
        )
        .unwrap();
        let id = self.ipc.create_task().unwrap();
        self.procs.push(Some(Proc {
            id,
            space: s,
            me: 0,
            bootstrap: 0,
        }));
        let me = ret(self.call(i, TRAP_TASK_SELF, &[]));
        self.p(i).me = me;
        i
    }

    pub fn p(&mut self, i: usize) -> &mut Proc {
        self.procs[i].as_mut().expect("process exited")
    }

    pub fn alive(&self, i: usize) -> bool {
        self.procs[i].is_some()
    }

    pub fn id(&self, p: usize) -> TaskId {
        self.procs[p].as_ref().expect("process exited").id
    }

    /// The process dies: its task and all its rights go (B05 task teardown).
    pub fn kill_task(&mut self, p: usize) {
        let id = self.id(p);
        self.ipc.destroy_task(id);
        self.procs[p] = None;
        self.watches.retain(|w| w.task != id);
    }

    pub fn call(&mut self, p: usize, trap: u32, args: &[u64]) -> Trap {
        let mut a = [0u64; 8];
        a[..args.len()].copy_from_slice(args);
        let pr = self.procs[p].as_ref().unwrap();
        let x16 = (-(i64::from(trap))) as u64;
        self.ipc.trap(pr.id, &pr.space, &mut self.mem, x16, &a, 0)
    }

    pub fn resume(&mut self, p: usize) -> Trap {
        let pr = self.procs[p].as_ref().unwrap();
        self.ipc.resume(pr.id, &pr.space, &mut self.mem, 0)
    }

    pub fn audit(&self) {
        self.ipc.audit().unwrap();
    }

    pub fn names(&self, p: usize) -> usize {
        self.ipc.live_names(self.id(p))
    }

    fn queue_lens(&self) -> Vec<usize> {
        self.watches
            .iter()
            .map(|w| self.ipc.queued(w.task, w.port).unwrap_or(0))
            .collect()
    }
}

fn ret(t: Trap) -> u32 {
    match t {
        Trap::Return(v) => v as u32,
        other => panic!("trap gave {other:?}"),
    }
}

/// `Mach` and `Host` for process `p`. A call that blocks runs `on_block` (the rest of the
/// system) and resumes, until it completes.
pub struct Port<'a> {
    pub g: &'a mut Guest,
    pub p: usize,
    pub on_block: Option<&'a mut dyn FnMut(&mut Guest)>,
}

impl<'a> Port<'a> {
    pub fn new(g: &'a mut Guest, p: usize) -> Self {
        Port {
            g,
            p,
            on_block: None,
        }
    }
}

impl Mach for Port<'_> {
    fn msg(
        &mut self,
        buf: &mut [u8],
        option: u32,
        send: u32,
        rcv: u32,
        name: u32,
        timeout: u32,
    ) -> u32 {
        let n = (send.max(rcv) as usize).min(buf.len());
        let pr = self.g.procs[self.p].as_ref().unwrap();
        pr.space.copy_out(&mut self.g.mem, BUF, &buf[..n]).unwrap();
        let args = [
            BUF,
            u64::from(option),
            u64::from(send),
            u64::from(rcv),
            u64::from(name),
            u64::from(timeout),
            0,
        ];
        let sending = option & SEND_MSG != 0;
        let before = self.g.queue_lens();
        let mut t = self.g.call(self.p, TRAP_MACH_MSG, &args);
        if sending {
            // The audit-trailer stub: stamp what this send put on a server's queue.
            let after = self.g.queue_lens();
            let mut grew = false;
            for (i, (b, a)) in before.iter().zip(after.iter()).enumerate() {
                for _ in *b..*a {
                    self.g.watches[i].senders.push_back(pid_of(self.p));
                    grew = true;
                }
            }
            if !grew && matches!(t, Trap::Block) && option & RCV_MSG == 0 {
                let dest = u32::from_le_bytes(buf[8..12].try_into().unwrap());
                let me = self.g.id(self.p);
                let to = self.g.ipc.task_of_name(me, dest);
                assert!(
                    !self.g.watches.iter().any(|w| Some(w.task) == to),
                    "send to a full server queue: the sender stub cannot stamp it"
                );
            }
        }
        let mut rounds = 0;
        while matches!(t, Trap::Block) {
            rounds += 1;
            assert!(rounds < 16, "process {} stays blocked", self.p);
            let f = self
                .on_block
                .as_mut()
                .expect("blocked with nothing else to run");
            f(self.g);
            t = self.g.resume(self.p);
        }
        let kr = ret(t);
        if option & RCV_MSG != 0 && kr == 0 {
            let len = buf.len();
            let pr = self.g.procs[self.p].as_ref().unwrap();
            pr.space.copy_in(&self.g.mem, BUF, &mut buf[..len]).unwrap();
        }
        kr
    }
    fn reply_port(&mut self) -> u32 {
        ret(self.g.call(self.p, TRAP_REPLY_PORT, &[]))
    }
    fn deallocate(&mut self, name: u32) -> u32 {
        let me = self.g.p(self.p).me;
        ret(self.g.call(
            self.p,
            TRAP_PORT_DEALLOCATE,
            &[u64::from(me), u64::from(name)],
        ))
    }
    fn mod_refs(&mut self, name: u32, right: u32, delta: i32) -> u32 {
        let me = self.g.p(self.p).me;
        ret(self.g.call(
            self.p,
            TRAP_PORT_MOD_REFS,
            &[
                u64::from(me),
                u64::from(name),
                u64::from(right),
                delta as u32 as u64,
            ],
        ))
    }
}

impl Host for Port<'_> {
    fn sender(&mut self, port: u32) -> Option<u32> {
        let me = self.g.id(self.p);
        self.g
            .watches
            .iter_mut()
            .find(|w| w.task == me && w.port == port)?
            .senders
            .pop_front()
    }
    fn unsupported(&mut self, what: &str) {
        assert!(
            !what.is_empty()
                && what.len() <= 32
                && what
                    .bytes()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == b'_'),
            "bad T0 name {what}"
        );
        println!("T0 UNSUPPORTED {what}");
        self.g.unsupported.push(what.into());
    }
}

/// The servers, each in its own process.
pub struct Sys {
    pub ld: Server,
    pub nd: (usize, Notifyd),
    pub dn: (usize, Distnoted),
    pub pb: (usize, Pboard),
}

impl Sys {
    /// Serve every queued request once around. Returns how many were taken.
    pub fn serve(&mut self, g: &mut Guest) -> usize {
        let mut n = mport::serve_all(&mut Port::new(g, LAUNCHD), &mut self.ld);
        if g.alive(self.nd.0) {
            n += self.nd.1.serve_all(&mut Port::new(g, self.nd.0));
        }
        if g.alive(self.dn.0) {
            n += self.dn.1.serve_all(&mut Port::new(g, self.dn.0));
        }
        if g.alive(self.pb.0) {
            n += self.pb.1.serve_all(&mut Port::new(g, self.pb.0));
        }
        n
    }
}

/// A pasteboard owner's run loop: answers promise requests with the data it holds.
pub struct Agent {
    pub p: usize,
    pub promises: u32,
    pub pb: Conn,
    pub data: Vec<(Vec<u8>, Vec<u8>)>,
    pub asked: Vec<pb::Provide>,
    pub answers: Vec<u32>,
}

impl Agent {
    fn step(&mut self, g: &mut Guest, sys: &mut Sys) -> usize {
        if !g.alive(self.p) {
            return 0;
        }
        let mut inner = |g: &mut Guest| {
            sys.serve(g);
        };
        let mut port = Port {
            g,
            p: self.p,
            on_block: Some(&mut inner),
        };
        let mut n = 0;
        while let Some(req) = pb::take(&mut port, self.promises) {
            n += 1;
            let data = self
                .data
                .iter()
                .find(|(t, _)| *t == req.ty)
                .map(|(_, d)| d.clone())
                .unwrap_or_default();
            let s = pb::fulfill(&mut port, &self.pb, &req, &data).unwrap();
            self.answers.push(s);
            self.asked.push(req);
        }
        n
    }
}

fn run(g: &mut Guest, sys: &mut Sys, agents: &mut [Agent]) {
    for _ in 0..64 {
        let mut n = sys.serve(g);
        for a in agents.iter_mut() {
            n += a.step(g, sys);
        }
        if n == 0 {
            match g.kill_when_idle.take() {
                Some(p) => g.kill_task(p),
                None => return,
            }
        }
    }
    panic!("system did not settle");
}

/// A client process's connections (one reply port shared by all three).
#[derive(Debug, Clone, Copy)]
pub struct Client {
    pub p: usize,
    pub pid: u32,
    pub reply: u32,
    pub nd: Conn,
    pub dn: Conn,
    pub pb: Conn,
}

pub struct World {
    pub g: Guest,
    pub sys: Sys,
    pub agents: Vec<Agent>,
}

/// Start a daemon process: it checks in `name` with the launchd stub and its port is
/// watched for senders.
fn start_daemon(g: &mut Guest, ld: &mut Server, bp: u32, name: &[u8]) -> (usize, u32) {
    let p = g.add_proc();
    let b = g.ipc.insert_send(g.id(LAUNCHD), bp, g.id(p)).unwrap();
    g.p(p).bootstrap = b;
    let mut serve_ld = |g: &mut Guest| {
        mport::serve_all(&mut Port::new(g, LAUNCHD), ld);
    };
    let mut port = Port {
        g,
        p,
        on_block: Some(&mut serve_ld),
    };
    let reply = port.reply_port();
    let svc = bootstrap::check_in(&mut port, b, reply, name).expect("check in");
    let task = g.id(p);
    g.watches.push(Watch {
        task,
        port: svc,
        senders: VecDeque::new(),
    });
    (p, svc)
}

impl World {
    pub fn new() -> World {
        let mut g = Guest::new();
        let l = g.add_proc();
        assert_eq!(l, LAUNCHD);
        let bp = Port::new(&mut g, LAUNCHD).reply_port();
        let mut ld = Server::new(bp);
        for name in [NOTIFY_SERVICE_NAME, DN_SERVICE_NAME, PB_SERVICE_NAME] {
            mport::add_service(&mut Port::new(&mut g, LAUNCHD), &mut ld, name).unwrap();
        }
        let (np, nport) = start_daemon(&mut g, &mut ld, bp, NOTIFY_SERVICE_NAME);
        let (dp, dport) = start_daemon(&mut g, &mut ld, bp, DN_SERVICE_NAME);
        let (pp, pport) = start_daemon(&mut g, &mut ld, bp, PB_SERVICE_NAME);
        World {
            g,
            sys: Sys {
                ld,
                nd: (np, Notifyd::new(nport, pid_of(np))),
                dn: (dp, Distnoted::new(dport)),
                pb: (pp, Pboard::new(pport)),
            },
            agents: vec![],
        }
    }

    pub fn settle(&mut self) {
        run(&mut self.g, &mut self.sys, &mut self.agents);
    }

    /// A new process that looked up all three services.
    pub fn client(&mut self) -> Client {
        let p = self.g.add_proc();
        let bp = self.sys.ld.bootstrap();
        let b = self
            .g
            .ipc
            .insert_send(self.g.id(LAUNCHD), bp, self.g.id(p))
            .unwrap();
        self.g.p(p).bootstrap = b;
        self.as_proc(p, |m| {
            let reply = m.reply_port();
            let look = |m: &mut Port, n: &[u8]| Conn {
                server: bootstrap::look_up(m, b, reply, n).expect("look up"),
                reply,
            };
            let nd = look(m, NOTIFY_SERVICE_NAME);
            let dn = look(m, DN_SERVICE_NAME);
            let pb = look(m, PB_SERVICE_NAME);
            Client {
                p,
                pid: pid_of(p),
                reply,
                nd,
                dn,
                pb,
            }
        })
    }

    /// Run `f` as process `p`; whenever it blocks, the rest of the system runs.
    pub fn as_proc<R>(&mut self, p: usize, f: impl FnOnce(&mut Port) -> R) -> R {
        let (g, sys, agents) = (&mut self.g, &mut self.sys, &mut self.agents);
        let mut on_block = |g: &mut Guest| run(g, sys, agents);
        let mut port = Port {
            g,
            p,
            on_block: Some(&mut on_block),
        };
        let r = f(&mut port);
        self.settle();
        r
    }

    /// A new receive right in process `p`.
    pub fn port(&mut self, p: usize) -> u32 {
        Port::new(&mut self.g, p).reply_port()
    }

    /// Make `c` a pasteboard owner whose run loop keeps promises from `data`.
    pub fn agent(&mut self, c: &Client, promises: u32, data: &[(&[u8], &[u8])]) {
        self.agents.push(Agent {
            p: c.p,
            promises,
            pb: c.pb,
            data: data.iter().map(|(t, d)| (t.to_vec(), d.to_vec())).collect(),
            asked: vec![],
            answers: vec![],
        });
    }

    pub fn kill(&mut self, c: &Client) {
        self.g.kill_task(c.p);
        self.settle();
    }

    /// F04's own invariant check, and no daemon holding more names than its state needs.
    pub fn audit(&self) {
        self.g.audit();
    }
}
