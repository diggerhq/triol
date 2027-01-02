//! Test-only stand-ins (listed under "Stubs" in the README):
//! - `Guest`: B05 tasks, each with an A06 address space holding one RW message page;
//!   `Mach` copies the buffer into guest memory and calls F04's real trap layer
//!   (`Ipc::trap`). Not a guest run.
//! - Y01 launchd: F05's bootstrap `Server` in task `LAUNCHD`, declaring the daemon's
//!   MachServices name, with the launcher seeding each task's bootstrap send right (the
//!   shape PR #194 serves: check_in2 402, look_up2 404).
//! - `MemFs`: the guest file system (BSD open/write/rename), with injected failures.
//! - `cf`: the CFPreferences entry points R03 will expose, over `Client`.
#![allow(dead_code)]
pub mod cf;
pub mod json;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use tirol_mach::abi::{TRAP_MACH_MSG, TRAP_PORT_DEALLOCATE, TRAP_PORT_MOD_REFS, TRAP_REPLY_PORT};
use tirol_mach::*;
use tirol_memory::*;
use tirol_mig::bootstrap::{self, Server};
use tirol_mig::port::{self as migport, Mach};
use tirol_prefs::client::Client;
use tirol_prefs::fs::{Fs, IoError};
use tirol_prefs::proto::SERVICE;
use tirol_prefs::server;
use tirol_prefs::store::Prefs;

pub const BASE: u64 = 0x4000_0000;
pub const PAGE: u64 = 16 * 1024;
pub const FRAMES: usize = 96;
pub const BUF: u64 = 0x10_0000;
pub const HOME: &str = "/Users/tester";
pub const HOST: &str = "5A4D3C2B-1E0F-4A1B-8C2D-3E4F5A6B7C8D";

pub const LAUNCHD: usize = 0;
pub const DAEMON: usize = 1;
/// First client task.
pub const C0: usize = 2;

struct NoHw;
impl HwSink for NoHw {
    fn push(&mut self, _: Action) {}
}

pub struct Proc {
    pub id: TaskId,
    pub space: AddressSpace<8>,
}

pub struct Guest {
    pub unsupported: Vec<String>,
    pub ipc: Ipc,
    pub mem: SliceMemory<'static>,
    frames: FrameAllocator<FRAMES>,
    pub procs: Vec<Proc>,
    pub me: Vec<u32>,
}

fn ret(t: Trap) -> u32 {
    match t {
        Trap::Return(v) => v as u32,
        other => panic!("trap gave {other:?}"),
    }
}

impl Guest {
    pub fn new(n: usize) -> Guest {
        let ram: &'static mut [u8] =
            Box::leak(vec![0xAAu8; FRAMES * PAGE as usize].into_boxed_slice());
        let mut g = Guest {
            unsupported: vec![],
            ipc: Ipc::new(),
            mem: SliceMemory::new(BASE, ram).unwrap(),
            frames: FrameAllocator::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &[]).unwrap(),
            procs: vec![],
            me: vec![],
        };
        for i in 0..n {
            let layout = Layout {
                lo: PAGE,
                hi: 1 << 47,
            };
            let mut s = AddressSpace::<8>::new(&mut g.frames, 1 + i as u16, layout).unwrap();
            s.map_zeroed(
                &mut g.frames,
                &mut g.mem,
                &mut NoHw,
                BUF,
                PAGE,
                Perm::RW,
                Perm::RW,
            )
            .unwrap();
            let id = g.ipc.create_task().unwrap();
            g.procs.push(Proc { id, space: s });
            let me = ret(g.call(i, tirol_mach::abi::TRAP_TASK_SELF, &[]));
            g.me.push(me);
        }
        g
    }

    pub fn id(&self, p: usize) -> TaskId {
        self.procs[p].id
    }

    pub fn call(&mut self, p: usize, trap: u32, args: &[u64]) -> Trap {
        let mut a = [0u64; 8];
        a[..args.len()].copy_from_slice(args);
        let pr = &self.procs[p];
        let x16 = (-(i64::from(trap))) as u64;
        self.ipc.trap(pr.id, &pr.space, &mut self.mem, x16, &a, 0)
    }

    pub fn resume(&mut self, p: usize) -> Trap {
        let pr = &self.procs[p];
        self.ipc.resume(pr.id, &pr.space, &mut self.mem, 0)
    }
}

// ---------------------------------------------------------------- file system

#[derive(Default)]
pub struct MemFsInner {
    pub files: BTreeMap<String, Vec<u8>>,
    /// Fail this many upcoming `replace` calls with EIO.
    pub fail_replace: usize,
    pub replaces: usize,
}

/// Shared so a test can edit files behind the daemon's back.
#[derive(Clone, Default)]
pub struct MemFs(pub Rc<RefCell<MemFsInner>>);

impl Fs for MemFs {
    fn read(&mut self, path: &str) -> std::result::Result<Option<Vec<u8>>, IoError> {
        Ok(self.0.borrow().files.get(path).cloned())
    }
    fn replace(&mut self, path: &str, bytes: &[u8]) -> std::result::Result<(), IoError> {
        let mut i = self.0.borrow_mut();
        if i.fail_replace > 0 {
            i.fail_replace -= 1;
            return Err(IoError(5));
        }
        i.replaces += 1;
        i.files.insert(path.to_string(), bytes.to_vec());
        Ok(())
    }
}

impl MemFs {
    pub fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.0.borrow().files.get(path).cloned()
    }
    pub fn put(&self, path: &str, b: &[u8]) {
        self.0
            .borrow_mut()
            .files
            .insert(path.to_string(), b.to_vec());
    }
}

// ---------------------------------------------------------------- world

pub struct Servers {
    pub launchd: Server,
    pub prefs: Option<(Prefs<MemFs>, u32)>,
}

/// `Mach` for task `p`. A call that blocks runs launchd and the daemon until both are
/// idle, then resumes (one vCPU, no scheduler: the servers run while the client waits).
pub struct Port<'a> {
    pub g: &'a mut Guest,
    pub p: usize,
    pub servers: Option<&'a mut Servers>,
}

pub fn run_servers(g: &mut Guest, s: &mut Servers) {
    loop {
        let mut n = migport::serve_all(
            &mut Port {
                g,
                p: LAUNCHD,
                servers: None,
            },
            &mut s.launchd,
        );
        if let Some((prefs, svc)) = s.prefs.as_mut() {
            loop {
                let r = server::serve_one(
                    &mut Port {
                        g,
                        p: DAEMON,
                        servers: None,
                    },
                    *svc,
                    prefs,
                );
                if std::env::var("PREFS_TRACE").is_ok() {
                    eprintln!("daemon: {r:?}");
                }
                if matches!(r, server::Served::Idle | server::Served::Failed(_)) {
                    break;
                }
                n += 1;
            }
        }
        if n == 0 {
            break;
        }
    }
}

impl server::Runtime for Port<'_> {
    fn unsupported(&mut self, what: &'static str) {
        self.g
            .unsupported
            .push(format!("T0 UNSUPPORTED {} {what}", self.p));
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
        self.g.procs[self.p]
            .space
            .copy_out(&mut self.g.mem, BUF, &buf[..n])
            .unwrap();
        let args = [
            BUF,
            u64::from(option),
            u64::from(send),
            u64::from(rcv),
            u64::from(name),
            u64::from(timeout),
            0,
        ];
        let mut t = self.g.call(self.p, TRAP_MACH_MSG, &args);
        if std::env::var("PREFS_TRACE").is_ok() {
            eprintln!(
                "task {} msg opt {option:#x} send {send} rcv {rcv} name {name:#x} -> {t:?} id {}",
                self.p,
                u32::from_le_bytes(buf[20..24].try_into().unwrap())
            );
        }
        if matches!(t, Trap::Block) {
            let s = self
                .servers
                .as_mut()
                .expect("blocked with no server to run");
            run_servers(self.g, s);
            t = self.g.resume(self.p);
        }
        let kr = ret(t);
        if option & tirol_mig::wire::RCV_MSG != 0 && kr == 0 {
            let n = buf.len();
            self.g.procs[self.p]
                .space
                .copy_in(&self.g.mem, BUF, &mut buf[..n])
                .unwrap();
        }
        kr
    }
    fn reply_port(&mut self) -> u32 {
        ret(self.g.call(self.p, TRAP_REPLY_PORT, &[]))
    }
    fn deallocate(&mut self, name: u32) -> u32 {
        let me = self.g.me[self.p];
        ret(self.g.call(
            self.p,
            TRAP_PORT_DEALLOCATE,
            &[u64::from(me), u64::from(name)],
        ))
    }
    fn mod_refs(&mut self, name: u32, right: u32, delta: i32) -> u32 {
        let me = self.g.me[self.p];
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

/// launchd + daemon + `clients` client tasks, each client with a `Client` connected
/// through `bootstrap_look_up`.
pub struct World {
    pub g: Guest,
    pub s: Servers,
    pub fs: MemFs,
    /// Each task's bootstrap send right.
    pub bp: Vec<u32>,
    pub endpoints: Vec<(u32, u32)>,
    pub clients: Vec<Option<Client>>,
    pub ntasks: usize,
}

impl World {
    pub fn new(clients: usize) -> World {
        Self::with(clients, MemFs::default(), false)
    }

    pub fn with(clients: usize, fs: MemFs, system: bool) -> World {
        let ntasks = C0 + clients;
        let mut g = Guest::new(ntasks);
        let mut p = Port {
            g: &mut g,
            p: LAUNCHD,
            servers: None,
        };
        let bport = p.reply_port();
        let mut launchd = Server::new(bport);
        migport::add_service(&mut p, &mut launchd, SERVICE).unwrap();
        let mut bp = vec![0];
        for t in 1..ntasks {
            bp.push(g.ipc.insert_send(g.id(LAUNCHD), bport, g.id(t)).unwrap());
        }
        let mut w = World {
            g,
            s: Servers {
                launchd,
                prefs: None,
            },
            fs: fs.clone(),
            bp,
            clients: vec![],
            endpoints: vec![],
            ntasks,
        };
        // The daemon checks in (launchd starts it on demand; here, at boot).
        let (b, svc) = {
            let b = w.bp[DAEMON];
            let mut p = w.port(DAEMON);
            let reply = p.reply_port();
            let svc = bootstrap::check_in(&mut p, b, reply, SERVICE).unwrap();
            p.mod_refs(reply, tirol_mig::wire::RIGHT_RECEIVE, -1);
            (b, svc)
        };
        let _ = b;
        w.s.prefs = Some((Prefs::new(fs, HOME, HOST, system), svc));
        for c in 0..clients {
            let t = C0 + c;
            let b = w.bp[t];
            let mut p = w.port(t);
            let reply = p.reply_port();
            let svc = bootstrap::look_up(&mut p, b, reply, SERVICE).unwrap();
            w.endpoints.push((svc, reply));
            w.clients.push(Some(Client::new(svc, reply)));
        }
        w.audit();
        w
    }

    pub fn port(&mut self, t: usize) -> Port<'_> {
        Port {
            g: &mut self.g,
            p: t,
            servers: Some(&mut self.s),
        }
    }

    /// Run `f` as client `c` (0-based).
    pub fn client<R>(&mut self, c: usize, f: impl FnOnce(&mut Client, &mut Port) -> R) -> R {
        let mut cl = self.clients[c].take().unwrap();
        let r = {
            let mut p = self.port(C0 + c);
            f(&mut cl, &mut p)
        };
        self.clients[c] = Some(cl);
        r
    }

    pub fn prefs(&mut self) -> &mut Prefs<MemFs> {
        &mut self.s.prefs.as_mut().unwrap().0
    }

    /// Let the daemon run (deliver notices) without a client blocking.
    pub fn idle(&mut self) {
        run_servers(&mut self.g, &mut self.s);
    }

    pub fn audit(&self) {
        self.g.ipc.audit().unwrap();
    }

    /// Kill client task `c` (its rights die with it).
    pub fn kill(&mut self, c: usize) {
        self.clients[c] = None;
        let id = self.g.id(C0 + c);
        self.g.ipc.destroy_task(id);
        self.audit();
    }

    /// Daemon and launchd shut down, every task exits: no port may remain.
    pub fn teardown(mut self) {
        for c in 0..self.clients.len() {
            if let Some(cl) = self.clients[c].take() {
                let mut p = Port {
                    g: &mut self.g,
                    p: C0 + c,
                    servers: None,
                };
                cl.close(&mut p);
            }
        }
        let (mut prefs, svc) = self.s.prefs.take().unwrap();
        // Notices to closed observers reveal the dead names; then shut down.
        server::notify(
            &mut Port {
                g: &mut self.g,
                p: DAEMON,
                servers: None,
            },
            &mut prefs,
        );
        server::shutdown(
            &mut Port {
                g: &mut self.g,
                p: DAEMON,
                servers: None,
            },
            svc,
            &mut prefs,
        );
        assert_eq!(prefs.observers(), 0);
        self.audit();
        migport::shutdown(
            &mut Port {
                g: &mut self.g,
                p: LAUNCHD,
                servers: None,
            },
            &mut self.s.launchd,
        );
        self.audit();
        // The daemon holds only its task-self and bootstrap names now.
        assert!(
            self.g.ipc.live_names(self.g.id(DAEMON)) <= 2,
            "daemon leaked a right: {} names",
            self.g.ipc.live_names(self.g.id(DAEMON))
        );
        for t in 0..self.ntasks {
            let id = self.g.id(t);
            self.g.ipc.destroy_task(id);
            self.audit();
        }
        assert_eq!(self.g.ipc.live_ports(), 0, "ports leaked");
    }
}
