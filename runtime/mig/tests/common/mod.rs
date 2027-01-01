//! Test-only stand-in for B05 tasks and the guest (the same shape F04's tests use): each
//! task has its own A06 address space with one RW message page; `Mach` is implemented by
//! copying the buffer into guest memory and calling F04's real trap layer
//! (`Ipc::trap`). It is not a guest run.
#![allow(dead_code)]
use tirol_mach::abi::{TRAP_MACH_MSG, TRAP_PORT_DEALLOCATE, TRAP_PORT_MOD_REFS, TRAP_REPLY_PORT};
use tirol_mach::*;
use tirol_memory::*;
use tirol_mig::bootstrap::Server;
use tirol_mig::port::{serve_all, Mach};

pub const BASE: u64 = 0x4000_0000;
pub const PAGE: u64 = 16 * 1024;
pub const FRAMES: usize = 32;
pub const BUF: u64 = 0x10_0000;

struct NoHw;
impl HwSink for NoHw {
    fn push(&mut self, _: Action) {}
}

pub struct Proc {
    pub id: TaskId,
    pub space: AddressSpace<8>,
}

pub struct Guest {
    pub ipc: Ipc,
    pub mem: SliceMemory<'static>,
    frames: FrameAllocator<FRAMES>,
    pub procs: Vec<Proc>,
    /// Each task's `mach_task_self_` (read once, as libsystem caches it).
    pub me: Vec<u32>,
}

impl Guest {
    pub fn new(n: usize) -> Guest {
        let ram: &'static mut [u8] =
            Box::leak(vec![0xAAu8; FRAMES * PAGE as usize].into_boxed_slice());
        let mut g = Guest {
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

    pub fn put(&mut self, p: usize, bytes: &[u8]) {
        self.procs[p]
            .space
            .copy_out(&mut self.mem, BUF, bytes)
            .unwrap();
    }

    pub fn get(&self, p: usize, out: &mut [u8]) {
        self.procs[p].space.copy_in(&self.mem, BUF, out).unwrap();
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

/// `Mach` for task `p`. A call that blocks (an RPC waiting for its reply) runs
/// `on_block` (the server) and resumes.
pub struct Port<'a> {
    pub g: &'a mut Guest,
    pub p: usize,
    pub on_block: Option<(&'a mut Server, usize)>,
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
        self.g
            .put(self.p, &buf[..(send.max(rcv) as usize).min(buf.len())]);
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
            let (srv, sp) = self
                .on_block
                .as_mut()
                .expect("blocked with no server to run");
            let mut sport = Port::new(self.g, *sp);
            serve_all(&mut sport, srv);
            t = self.g.resume(self.p);
        }
        let kr = ret(t);
        if option & tirol_mig::wire::RCV_MSG != 0 && kr == 0 {
            let n = buf.len();
            self.g.get(self.p, &mut buf[..n]);
        }
        kr
    }
    fn reply_port(&mut self) -> u32 {
        ret(self.g.call(self.p, TRAP_REPLY_PORT, &[]))
    }
    fn deallocate(&mut self, name: u32) -> u32 {
        let me = self.self_name();
        ret(self.g.call(
            self.p,
            TRAP_PORT_DEALLOCATE,
            &[u64::from(me), u64::from(name)],
        ))
    }
    fn mod_refs(&mut self, name: u32, right: u32, delta: i32) -> u32 {
        let me = self.self_name();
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

impl Port<'_> {
    /// The task's own task port name (the kernelrpc target).
    fn self_name(&mut self) -> u32 {
        self.g.me[self.p]
    }
}
