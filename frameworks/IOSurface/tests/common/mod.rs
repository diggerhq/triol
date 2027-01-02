//! Host-only test configuration, copied from K02 (kernel/machvm/tests/common), plus the IOSurface service. The machine is B01's real `tirol_mmu::Machine`; only RAM and
//! the TLB/cache instructions are host doubles, as in B01's own host tests.
#![allow(dead_code)]
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tirol_machvm::{Access, Env, Fault, MapId, Vm};
use tirol_memory::*;
use tirol_mmu::desc::{self, Prot, KOFF};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{Arch, Machine, Memory};

pub const PAGE: u64 = 16 * 1024;
/// Data frames.
pub const BASE: u64 = 0x4800_0000;
pub const FRAMES: usize = 96;
/// User page-table frames.
pub const TBASE: u64 = 0x4900_0000;
pub const TABLES: usize = 16;
/// Kernel tables (a bump pool, as in a pre-MMU boot).
const KBASE: u64 = 0x4A00_0000;
pub const SLOTS: usize = 64;

/// Sparse RAM; unwritten bytes read as 0xAA so zero fill is observable.
#[derive(Default)]
pub struct Ram(HashMap<u64, Vec<u8>>);
impl Ram {
    fn page(&mut self, pa: u64) -> &mut Vec<u8> {
        self.0
            .entry(pa & !(PAGE - 1))
            .or_insert_with(|| vec![0xAA; PAGE as usize])
    }
    fn get(&self, pa: u64) -> u8 {
        self.0
            .get(&(pa & !(PAGE - 1)))
            .map_or(0xAA, |p| p[(pa & (PAGE - 1)) as usize])
    }
}
impl Memory for Ram {
    fn load(&self, pa: u64) -> u64 {
        let mut b = [0u8; 8];
        self.read(pa, &mut b).unwrap();
        u64::from_le_bytes(b)
    }
    fn store(&mut self, pa: u64, v: u64) {
        self.write(pa, &v.to_le_bytes()).unwrap();
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()> {
        for (i, x) in buf.iter_mut().enumerate() {
            *x = self.get(pa + i as u64);
        }
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()> {
        for (i, x) in data.iter().enumerate() {
            let a = pa + i as u64;
            self.page(a)[(a & (PAGE - 1)) as usize] = *x;
        }
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        self.write(pa, &vec![0; len as usize])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ev {
    TlbiVa(Asid, u64),
    TlbiKva(u64),
    TlbiAsid(Asid),
    Barrier,
    Sync(u64),
    Ttbr0(u64),
}

/// Records the maintenance instructions the machine would issue.
#[derive(Clone, Default)]
pub struct Log(pub Rc<RefCell<Vec<Ev>>>);
impl Log {
    pub fn take(&self) -> Vec<Ev> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}
impl Arch for Log {
    fn tlbi_va(&mut self, a: Asid, va: u64) {
        self.0.borrow_mut().push(Ev::TlbiVa(a, va));
    }
    fn tlbi_kva(&mut self, va: u64) {
        self.0.borrow_mut().push(Ev::TlbiKva(va));
    }
    fn tlbi_asid(&mut self, a: Asid) {
        self.0.borrow_mut().push(Ev::TlbiAsid(a));
    }
    fn barrier(&mut self) {
        self.0.borrow_mut().push(Ev::Barrier);
    }
    fn sync_icache(&mut self, kva: u64, _: u64) {
        self.0.borrow_mut().push(Ev::Sync(kva));
    }
    fn set_ttbr0(&mut self, v: u64) {
        self.0.borrow_mut().push(Ev::Ttbr0(v));
    }
}

struct Bump(u64);
impl FrameSource for Bump {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> Result<u64> {
        self.0 += PAGE;
        Ok(self.0 - PAGE)
    }
    fn free(&mut self, _: Asid, _: u64) -> Result<()> {
        Err(Error::Unsupported)
    }
    fn claim_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
    fn release_asid(&mut self, _: Asid) -> Result<()> {
        Ok(())
    }
}

pub type Mmu = RefCell<Machine<Ram, Log>>;

/// Object-frame owner ASID.
pub const OWNER: Asid = 200;
/// `MACOS_ARM64_16K` user window (F02 layout).
pub const LO: u64 = 0x1_0000_0000;
pub const HI: u64 = 0x7FFF_FE00_0000;

pub struct World {
    pub m: Mmu,
    pub log: Log,
    pub fr: FrameAllocator<FRAMES>,
    pub tb: FrameAllocator<TABLES>,
    pub vm: Vm,
}

/// A machine whose kernel linear map covers the data frames read/write.
pub fn machine() -> (Mmu, Log) {
    let mut ram = Ram::default();
    let mut pool = Bump(KBASE);
    let kroot = table::new_table(&mut ram, &mut pool, 1).unwrap();
    let empty = table::new_table(&mut ram, &mut pool, 1).unwrap();
    let mut pa = BASE;
    while pa < BASE + FRAMES as u64 * PAGE {
        let mut c = table::Created::default();
        table::ensure(&mut ram, &mut pool, 1, kroot, pa + KOFF, &mut c).unwrap();
        table::install(
            &mut ram,
            kroot,
            pa + KOFF,
            desc::page(pa, Prot::K_RW, true).unwrap(),
        )
        .unwrap();
        pa += PAGE;
    }
    let log = Log::default();
    (
        RefCell::new(Machine::new(ram, log.clone(), kroot, empty)),
        log,
    )
}

pub fn world() -> World {
    let (m, log) = machine();
    let mut fr = FrameAllocator::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &[]).unwrap();
    let tb = FrameAllocator::new(Granule::K16, TBASE, TABLES as u64 * PAGE, &[]).unwrap();
    let vm = Vm::new(&mut fr, OWNER).unwrap();
    World { m, log, fr, tb, vm }
}

/// `Env` borrowing a world's fields.
#[macro_export]
macro_rules! env {
    ($w:expr) => {
        tirol_machvm::Env {
            mmu: &$w.m,
            frames: &mut $w.fr,
            tables: &mut $w.tb,
        }
    };
}

/// Call a `Vm` method with the world's env: `call!(w, allocate, map, 0, len, flags)`.
#[macro_export]
macro_rules! call {
    ($w:expr, $f:ident $(, $a:expr)*) => {{
        let w = &mut $w;
        let env = tirol_machvm::Env { mmu: &w.m, frames: &mut w.fr, tables: &mut w.tb };
        w.vm.$f(env $(, $a)*)
    }};
}

impl World {
    pub fn map(&mut self, asid: Asid) -> MapId {
        let env = Env {
            mmu: &self.m,
            frames: &mut self.fr,
            tables: &mut self.tb,
        };
        self.vm.map_create(env, asid, LO, HI).unwrap()
    }

    /// Hardware walk of `va` in `asid`'s tables.
    pub fn walk(&self, asid: Asid, va: u64) -> Walk {
        let m = self.m.borrow();
        table::walk(&m.mem, m.root(asid).unwrap(), va)
    }

    /// (pa, prot) of the leaf for `va`, if any.
    pub fn leaf(&self, asid: Asid, va: u64) -> Option<(u64, Prot)> {
        match self.walk(asid, va) {
            Walk::Page { desc: d, pa } => Some((pa, desc::prot_of(d).unwrap())),
            _ => None,
        }
    }

    /// An EL0 access as the MMU performs it: use the leaf if it allows the access,
    /// otherwise take the fault to the VM and retry once it resolves.
    fn el0(&mut self, map: MapId, va: u64, access: Access) -> std::result::Result<u64, Fault> {
        let asid = self.vm.asid(map).unwrap();
        for _ in 0..3 {
            if let Some((pa, p)) = self.leaf(asid, va) {
                let ok = p.user && (access != Access::Write || p.write);
                if ok {
                    return Ok(pa);
                }
            }
            let env = Env {
                mmu: &self.m,
                frames: &mut self.fr,
                tables: &mut self.tb,
            };
            match self.vm.fault(env, map, va, access).unwrap() {
                Fault::Resolved => {}
                f => return Err(f),
            }
        }
        panic!("fault at {va:#x} resolved but the access still faults");
    }

    /// EL0 store of `data` at `va` (within one page).
    pub fn user_write(
        &mut self,
        map: MapId,
        va: u64,
        data: &[u8],
    ) -> std::result::Result<(), Fault> {
        let pa = self.el0(map, va, Access::Write)?;
        self.m.borrow_mut().mem.write(pa, data).unwrap();
        Ok(())
    }

    /// EL0 load of `n` bytes at `va` (within one page).
    pub fn user_read(
        &mut self,
        map: MapId,
        va: u64,
        n: usize,
    ) -> std::result::Result<Vec<u8>, Fault> {
        let pa = self.el0(map, va, Access::Read)?;
        let mut b = vec![0; n];
        self.m.borrow().mem.read(pa, &mut b).unwrap();
        Ok(b)
    }

    /// Frames of either pool still owned by anyone.
    pub fn live(&self) -> (usize, usize) {
        (self.fr.live_frames(), self.tb.live_frames())
    }
}

// ---- IOSurface service on top of the K02 world ----

use tirol_iosurface::abi::*;
use tirol_iosurface::{Caller, Fail, Root, Spec};
use tirol_mach::Ipc;

/// K02 world + F04 IPC + the IOSurface service.
pub struct Sys {
    pub w: World,
    pub ipc: Ipc,
    pub root: Root,
}

/// Call a `Root` method that takes `(vm, env, …)`: `sv!(s, create, caller, &spec)`.
#[macro_export]
macro_rules! sv {
    ($s:expr, $f:ident $(, $a:expr)*) => {{
        let s = &mut $s;
        let env = tirol_machvm::Env { mmu: &s.w.m, frames: &mut s.w.fr, tables: &mut s.w.tb };
        s.root.$f(&mut s.w.vm, env $(, $a)*)
    }};
}

/// Same, for methods that also take the IPC space after env.
#[macro_export]
macro_rules! svi {
    ($s:expr, $f:ident $(, $a:expr)*) => {{
        let s = &mut $s;
        let env = tirol_machvm::Env { mmu: &s.w.m, frames: &mut s.w.fr, tables: &mut s.w.tb };
        s.root.$f(&mut s.w.vm, env, &mut s.ipc $(, $a)*)
    }};
}

pub fn sys() -> Sys {
    let w = world();
    let mut ipc = Ipc::new();
    let root = Root::new(&mut ipc).unwrap();
    Sys { w, ipc, root }
}

impl Sys {
    /// A task: an IPC space and a K02 map with ASID `asid`.
    pub fn task(&mut self, asid: Asid) -> Caller {
        let task = self.ipc.create_task().unwrap();
        let map = self.w.map(asid);
        Caller { task, map }
    }

    /// `client::call` with this system.
    pub fn call(&mut self, c: Caller, sel: u32, a: [u64; 6]) -> std::result::Result<[u64; 4], u32> {
        let mut out = [0; 4];
        let env = Env {
            mmu: &self.w.m,
            frames: &mut self.w.fr,
            tables: &mut self.w.tb,
        };
        tirol_iosurface::client::call(
            &mut self.root,
            &mut self.w.vm,
            env,
            &mut self.ipc,
            c,
            sel,
            &a,
            &mut out,
        )
        .map(|()| out)
        .map_err(Fail::ret)
    }

    /// EL0 store spanning pages.
    pub fn store(&mut self, c: Caller, va: u64, data: &[u8]) {
        let mut off = 0;
        while off < data.len() {
            let a = va + off as u64;
            let n = ((PAGE - (a & (PAGE - 1))) as usize).min(data.len() - off);
            self.w.user_write(c.map, a, &data[off..off + n]).unwrap();
            off += n;
        }
    }

    /// EL0 load spanning pages.
    pub fn load(&mut self, c: Caller, va: u64, n: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(n);
        while v.len() < n {
            let a = va + v.len() as u64;
            let k = ((PAGE - (a & (PAGE - 1))) as usize).min(n - v.len());
            v.extend(self.w.user_read(c.map, a, k).unwrap());
        }
        v
    }
}

pub fn spec(width: u32, height: u32, pixel_format: u32, flags: u32) -> Spec {
    Spec {
        width,
        height,
        pixel_format,
        bytes_per_row: 0,
        flags,
        alloc_size: 0,
    }
}

/// Deterministic test pattern.
pub fn pattern(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (x >> 16) as u8
        })
        .collect()
}

pub const RO: u32 = K_IOSURFACE_LOCK_READ_ONLY;

/// Move a copy of `c`'s send right `name` into `to` through a real F04 message (port
/// descriptor, COPY_SEND). Returns the name `to` received it under.
pub fn transfer(ipc: &mut Ipc, from: Caller, name: u32, to: Caller) -> u32 {
    use tirol_mach::abi::{COPY_SEND, HEADER_SIZE};
    use tirol_mach::msg::{encode_send, parse_send, Desc};
    let inbox = ipc.alloc_receive(to.task).unwrap();
    let dest = ipc.insert_send(to.task, inbox, from.task).unwrap();
    let mut buf = [0u8; 128];
    let d = [Desc {
        name,
        disp: COPY_SEND,
    }];
    let n = encode_send(&mut buf, (dest, COPY_SEND), (0, 0), 0x51_06, Some(&d), &[]);
    ipc.send(from.task, &parse_send(&buf[..n]).unwrap())
        .unwrap();
    let mut got = Vec::new();
    ipc.receive(to.task, inbox, 256, &mut |b| {
        got.extend_from_slice(b);
        true
    })
    .unwrap();
    ipc.deallocate(from.task, dest);
    ipc.mod_refs(to.task, inbox, tirol_mach::abi::RIGHT_RECEIVE, -1);
    let o = HEADER_SIZE + 4;
    u32::from_le_bytes(got[o..o + 4].try_into().unwrap())
}
