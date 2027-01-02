//! Test-only stand-in for B05/F06 and the guest: each process is an F04 task with its
//! own A06 address space and one RW message page; `Mach` copies the buffer into guest
//! memory and calls F04's real trap layer (`Ipc::trap`). `Host::spawn` creates a task and
//! installs its bootstrap port (F06 `posix_spawn` is not merged: this is the stub named
//! in the README). It is not a guest run.
#![allow(dead_code)]
use std::collections::BTreeMap;
use tirol_launchd::job::Job;
use tirol_launchd::launchd::{Fs, Host, Launchd};
use tirol_mach::abi::{
    TRAP_MACH_MSG, TRAP_PORT_DEALLOCATE, TRAP_PORT_MOD_REFS, TRAP_REPLY_PORT, TRAP_TASK_SELF,
};
use tirol_mach::*;
use tirol_memory::*;
use tirol_mig::codec::Request;
use tirol_mig::port::Mach;
use tirol_mig::wire::*;

pub const BASE: u64 = 0x4000_0000;
pub const PAGE: u64 = 16 * 1024;
pub const FRAMES: usize = 512;
pub const BUF: u64 = 0x10_0000;
/// launchd is process 0, pid 1.
pub const LAUNCHD: usize = 0;

struct NoHw;
impl HwSink for NoHw {
    fn push(&mut self, _: Action) {}
}

pub struct Proc {
    pub id: TaskId,
    pub space: AddressSpace<8>,
    pub me: u32,
    /// Its bootstrap special port (a send right name in its space), 0 for none.
    pub bootstrap: u32,
    pub program: String,
    pub args: Vec<String>,
    pub ran: bool,
}

pub struct Guest {
    pub ipc: Ipc,
    pub mem: SliceMemory<'static>,
    frames: FrameAllocator<FRAMES>,
    pub procs: Vec<Option<Proc>>,
    pub unsupported: Vec<String>,
    pub killed: Vec<(u32, u32)>,
    /// Make the next spawns fail with this errno.
    pub spawn_errno: Option<i32>,
}

pub fn pid_of(p: usize) -> u32 {
    p as u32 + 1
}
pub fn proc_of(pid: u32) -> usize {
    pid as usize - 1
}

impl Guest {
    pub fn new() -> Guest {
        let ram: &'static mut [u8] =
            Box::leak(vec![0xAAu8; FRAMES * PAGE as usize].into_boxed_slice());
        let mut g = Guest {
            ipc: Ipc::new(),
            mem: SliceMemory::new(BASE, ram).unwrap(),
            frames: FrameAllocator::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &[]).unwrap(),
            procs: vec![],
            unsupported: vec![],
            killed: vec![],
            spawn_errno: None,
        };
        g.add_proc("/sbin/launchd", &[]);
        g
    }

    pub fn add_proc(&mut self, program: &str, args: &[String]) -> usize {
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
            program: program.into(),
            args: args.to_vec(),
            ran: false,
        }));
        let me = ret(self.call(i, TRAP_TASK_SELF, &[]));
        self.p(i).me = me;
        i
    }

    pub fn p(&mut self, i: usize) -> &mut Proc {
        self.procs[i].as_mut().expect("process exited")
    }

    pub fn id(&self, p: usize) -> TaskId {
        self.procs[p].as_ref().unwrap().id
    }

    /// The process dies: its task and all its rights go (B05 task teardown).
    pub fn kill_task(&mut self, p: usize) {
        let id = self.id(p);
        self.ipc.destroy_task(id);
        self.procs[p] = None;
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
}

fn ret(t: Trap) -> u32 {
    match t {
        Trap::Return(v) => v as u32,
        other => panic!("trap gave {other:?}"),
    }
}

/// `Mach` (and, for process 0, `Host`) for process `p`. A call that blocks runs
/// `on_block` (the rest of the system) and resumes.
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
        let mut t = self.g.call(self.p, TRAP_MACH_MSG, &args);
        if matches!(t, Trap::Block) {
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
    fn spawn(&mut self, job: &Job, bootstrap: u32) -> std::result::Result<u32, i32> {
        if let Some(e) = self.g.spawn_errno {
            return Err(e);
        }
        let c = self.g.add_proc(&job.program, &job.args);
        let (from, to) = (self.g.id(self.p), self.g.id(c));
        let b = self.g.ipc.insert_send(from, bootstrap, to).ok_or(12)?;
        self.g.p(c).bootstrap = b;
        Ok(pid_of(c))
    }
    fn pending(&mut self, port: u32) -> bool {
        let id = self.g.id(self.p);
        self.g.ipc.queued(id, port).is_some_and(|n| n > 0)
    }
    fn kill(&mut self, pid: u32, sig: u32) -> i32 {
        self.g.killed.push((pid, sig));
        0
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
        self.g.unsupported.push(what.into());
    }
}

#[derive(Default)]
pub struct MapFs(pub BTreeMap<String, Vec<u8>>);

impl MapFs {
    pub fn put(&mut self, path: &str, b: &[u8]) {
        self.0.insert(path.into(), b.to_vec());
    }
}

impl Fs for MapFs {
    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }
    fn list(&mut self, dir: &str) -> Vec<String> {
        let pre = format!("{}/", dir.trim_end_matches('/'));
        let mut out: Vec<String> = self
            .0
            .keys()
            .filter_map(|k| k.strip_prefix(&pre))
            .map(|r| r.split('/').next().unwrap().to_string())
            .collect();
        out.dedup();
        out
    }
}

/// A program a spawned process runs: gets its port and bootstrap name, returns its exit
/// status.
pub type Program = fn(&mut Port, u32) -> i32;

pub struct World {
    pub g: Guest,
    pub ld: Launchd,
    pub fs: MapFs,
    /// Program path -> what it does (the test's "Mac-built" binaries).
    pub programs: BTreeMap<String, Program>,
    /// Bootstrap send right names of processes launchd did not start.
    pub outside: BTreeMap<usize, u32>,
}

/// Run everything that can run: launchd answers, newly spawned processes run to
/// completion (or until they block, which runs this again), exits are reported.
pub fn run_system(g: &mut Guest, ld: &mut Launchd, programs: &BTreeMap<String, Program>) {
    for _ in 0..64 {
        let n = ld.serve(&mut Port::new(g, LAUNCHD));
        let next = (0..g.procs.len())
            .find(|&i| g.procs[i].as_ref().is_some_and(|p| !p.ran && i != LAUNCHD));
        let Some(c) = next else {
            if n == 0 {
                return;
            }
            continue;
        };
        g.p(c).ran = true;
        let prog = g.p(c).program.clone();
        let bp = g.p(c).bootstrap;
        let status = match programs.get(&prog) {
            Some(f) => {
                let mut inner = |g: &mut Guest| run_system_inner(g, ld, programs);
                let mut port = Port {
                    g: &mut *g,
                    p: c,
                    on_block: Some(&mut inner),
                };
                f(&mut port, bp)
            }
            None => 127 << 8, // exec failed
        };
        g.kill_task(c);
        ld.exited(&mut Port::new(g, LAUNCHD), pid_of(c), status);
    }
    panic!("system did not settle");
}

fn run_system_inner(g: &mut Guest, ld: &mut Launchd, programs: &BTreeMap<String, Program>) {
    run_system(g, ld, programs)
}

impl World {
    pub fn new() -> World {
        World {
            g: Guest::new(),
            ld: Launchd::new(),
            fs: MapFs::default(),
            programs: BTreeMap::new(),
            outside: BTreeMap::new(),
        }
    }

    pub fn boot(&mut self) -> u32 {
        let p = self
            .ld
            .boot(&mut Port::new(&mut self.g, LAUNCHD), &mut self.fs)
            .unwrap();
        self.settle();
        p
    }

    pub fn login(&mut self, uid: u32, home: &str) -> u32 {
        let p = self
            .ld
            .login(
                &mut Port::new(&mut self.g, LAUNCHD),
                &mut self.fs,
                uid,
                home,
            )
            .unwrap();
        self.settle();
        p
    }

    pub fn settle(&mut self) {
        run_system(&mut self.g, &mut self.ld, &self.programs);
    }

    /// A process launchd did not start, given a send right to `domain_port`.
    pub fn outsider(&mut self, domain_port: u32) -> usize {
        let c = self.g.add_proc("/usr/bin/client", &[]);
        self.g.p(c).ran = true;
        let b = self
            .g
            .ipc
            .insert_send(self.g.id(LAUNCHD), domain_port, self.g.id(c))
            .unwrap();
        self.g.p(c).bootstrap = b;
        c
    }

    /// Run `f` as process `p`; whenever it blocks, the rest of the system runs.
    pub fn as_proc<R>(&mut self, p: usize, f: impl FnOnce(&mut Port, u32) -> R) -> R {
        let bp = self.g.p(p).bootstrap;
        let (g, ld, programs) = (&mut self.g, &mut self.ld, &self.programs);
        let mut inner = |g: &mut Guest| run_system(g, ld, programs);
        let mut port = Port {
            g,
            p,
            on_block: Some(&mut inner),
        };
        f(&mut port, bp)
    }

    pub fn exit(&mut self, p: usize, status: i32) {
        self.g.kill_task(p);
        self.ld
            .exited(&mut Port::new(&mut self.g, LAUNCHD), pid_of(p), status);
        self.settle();
    }

    pub fn launchctl(&mut self, uid: u32, argv: &[&str]) -> tirol_launchd::launchctl::Out {
        let out = tirol_launchd::launchctl::run(
            &mut self.ld,
            &mut Port::new(&mut self.g, LAUNCHD),
            &mut self.fs,
            uid,
            argv,
        );
        self.settle();
        out
    }

    /// Everything is torn down: launchd drops its state, every process exits; no port,
    /// message or name may remain.
    pub fn teardown(mut self) {
        self.ld.shutdown(&mut Port::new(&mut self.g, LAUNCHD));
        assert_eq!(self.ld.live_ports(), 0);
        self.g.audit();
        assert_eq!(self.g.names(LAUNCHD), 1, "launchd leaked a right");
        for p in 0..self.g.procs.len() {
            if self.g.procs[p].is_some() {
                self.g.kill_task(p);
                self.g.audit();
            }
        }
        assert_eq!(self.g.ipc.live_ports(), 0, "ports leaked");
        assert_eq!(self.g.ipc.live_kmsgs(), 0, "messages leaked");
    }
}

// ---------------------------------------------------------------- the echo pair

pub const ECHO_ID: i32 = 7000;

/// Client side of the pair: send `payload` to `svc` and wait for the echo.
pub fn echo_call(m: &mut Port, svc: u32, payload: &[u8]) -> std::result::Result<Vec<u8>, u32> {
    let reply = m.reply_port();
    let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
    let mut body = NDR.to_vec();
    body.extend_from_slice(payload);
    while body.len() % 4 != 0 {
        body.push(0);
    }
    let len = tirol_mig::codec::request(&mut buf, svc, reply, ECHO_ID, &body);
    let kr = m.msg(
        &mut buf,
        SEND_MSG | RCV_MSG,
        len as u32,
        (MAX_MSG + TRAILER_SIZE) as u32,
        reply,
        0,
    );
    m.mod_refs(reply, RIGHT_RECEIVE, -1);
    if kr != 0 {
        return Err(kr);
    }
    let r = Request::parse(&buf);
    assert_eq!(r.id, ECHO_ID + 100);
    Ok(r.body[8..].to_vec())
}

/// Server side: answer one request on `port` with its body, id + 100.
pub fn echo_serve(m: &mut Port, port: u32) -> u32 {
    let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
    let kr = m.msg(
        &mut buf,
        RCV_MSG,
        0,
        (MAX_MSG + TRAILER_SIZE) as u32,
        port,
        0,
    );
    if kr != 0 {
        return kr;
    }
    let r = Request::parse(&buf);
    let body = r.body.to_vec();
    let mut out = [0u8; MAX_MSG];
    let size = HEADER_SIZE + body.len();
    let words = [
        u32::from(r.reply.ty),
        size as u32,
        r.reply.name,
        0,
        0,
        (r.id + 100) as u32,
    ];
    for (i, w) in words.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out[HEADER_SIZE..size].copy_from_slice(&body);
    m.msg(&mut out, SEND_MSG, size as u32, 0, 0, 0)
}
