//! Test-only doubles. `Guest` stands in for B05: two (or more) tasks, each with its own
//! A06 address space holding one RW message page and one read-only page. It is not a
//! guest run; it exercises the trap layer against the real A06 copy checks.
#![allow(dead_code)]
use tirol_mach::abi::*;
use tirol_mach::msg::*;
use tirol_mach::*;
use tirol_memory::*;

pub const BASE: u64 = 0x4000_0000;
pub const PAGE: u64 = 16 * 1024;
pub const FRAMES: usize = 32;
pub const BUF: u64 = 0x10_0000;
pub const RO: u64 = 0x20_0000;
pub const UNMAPPED: u64 = 0x50_0000;

struct NoHw;
impl HwSink for NoHw {
    fn push(&mut self, _: Action) {}
}

pub fn x16(trap: u32) -> u64 {
    (-(i64::from(trap))) as u64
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
    pub now: u64,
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
            now: 0,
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
            s.map_zeroed(
                &mut g.frames,
                &mut g.mem,
                &mut NoHw,
                RO,
                PAGE,
                Perm::R,
                Perm::R,
            )
            .unwrap();
            let id = g.ipc.create_task().unwrap();
            g.procs.push(Proc { id, space: s });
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
        self.ipc
            .trap(pr.id, &pr.space, &mut self.mem, x16(trap), &a, self.now)
    }

    /// Call and expect an immediate x0.
    pub fn ret(&mut self, p: usize, trap: u32, args: &[u64]) -> u32 {
        match self.call(p, trap, args) {
            Trap::Return(v) => v as u32,
            other => panic!("trap {trap} gave {other:?}"),
        }
    }

    pub fn resume(&mut self, p: usize) -> Trap {
        let pr = &self.procs[p];
        self.ipc.resume(pr.id, &pr.space, &mut self.mem, self.now)
    }

    pub fn put(&mut self, p: usize, va: u64, bytes: &[u8]) {
        self.procs[p]
            .space
            .copy_out(&mut self.mem, va, bytes)
            .unwrap();
    }

    pub fn get(&self, p: usize, va: u64, len: usize) -> Vec<u8> {
        let mut v = vec![0; len];
        self.procs[p].space.copy_in(&self.mem, va, &mut v).unwrap();
        v
    }

    /// Write a message into `p`'s buffer and send it with `opt` (plus SEND_MSG).
    #[allow(clippy::too_many_arguments)]
    pub fn send(
        &mut self,
        p: usize,
        remote: (u32, u8),
        local: (u32, u8),
        id: i32,
        desc: Option<&[Desc]>,
        data: &[u8],
        opt: u32,
        timeout: u32,
    ) -> Trap {
        let mut b = [0u8; MAX_SEND];
        let n = encode_send(&mut b, remote, local, id, desc, data);
        self.put(p, BUF, &b[..n]);
        self.call(
            p,
            TRAP_MACH_MSG,
            &[
                BUF,
                u64::from(SEND_MSG | opt),
                n as u64,
                0,
                0,
                u64::from(timeout),
                0,
            ],
        )
    }

    pub fn recv(&mut self, p: usize, name: u32, size: u32, opt: u32, timeout: u32) -> Trap {
        self.call(
            p,
            TRAP_MACH_MSG,
            &[
                BUF,
                u64::from(RCV_MSG | opt),
                0,
                u64::from(size),
                u64::from(name),
                u64::from(timeout),
                0,
            ],
        )
    }

    pub fn audit(&self) {
        self.ipc.audit().unwrap();
    }
}

/// Decoded receive buffer.
#[derive(Debug, PartialEq, Eq)]
pub struct Got {
    pub bits: u32,
    pub size: u32,
    pub remote: u32,
    pub local: u32,
    pub id: i32,
    pub desc: Vec<(u32, u8)>,
    pub data: Vec<u8>,
    pub trailer: (u32, u32),
}

pub fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

pub fn decode(b: &[u8]) -> Got {
    let size = u32_at(b, 4) as usize;
    let bits = u32_at(b, 0);
    let mut off = HEADER_SIZE;
    let mut desc = vec![];
    if bits & BITS_COMPLEX != 0 {
        let n = u32_at(b, off) as usize;
        off += 4;
        for _ in 0..n {
            let w = u32_at(b, off + 8);
            assert_eq!(w >> 24, 0, "descriptor type");
            assert_eq!(w & 0xffff, 0, "descriptor padding");
            assert_eq!(u32_at(b, off + 4), 0, "descriptor pad1");
            desc.push((u32_at(b, off), (w >> 16) as u8));
            off += DESC_SIZE;
        }
    }
    Got {
        bits,
        size: size as u32,
        remote: u32_at(b, 8),
        local: u32_at(b, 12),
        id: u32_at(b, 20) as i32,
        desc,
        data: b[off..size].to_vec(),
        trailer: (u32_at(b, size), u32_at(b, size + 4)),
    }
}

/// Send directly through the model (no memory), for state-machine tests.
pub fn send(
    ipc: &mut Ipc,
    t: TaskId,
    remote: (u32, u8),
    local: (u32, u8),
    desc: Option<&[Desc]>,
    data: &[u8],
) -> std::result::Result<(), MsgErr> {
    let mut b = [0u8; MAX_SEND];
    let n = encode_send(&mut b, remote, local, 7, desc, data);
    let m = parse_send(&b[..n])?;
    ipc.send(t, &m)
}

pub fn recv(ipc: &mut Ipc, t: TaskId, name: u32) -> std::result::Result<Got, MsgErr> {
    let mut out = vec![];
    ipc.receive(t, name, MAX_RECV as u32, &mut |b: &[u8]| {
        out = b.to_vec();
        true
    })?;
    Ok(decode(&out))
}
