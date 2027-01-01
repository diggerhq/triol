//! Host-only test configuration. The machine is B01's real `tirol_mmu::Machine`; only RAM and
//! the TLB/cache instructions are host doubles, as in B01's own host tests.
#![allow(dead_code)]
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tirol_memory::*;
use tirol_mmu::desc::{self, Prot, KOFF};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{Arch, Machine, Memory, Phys};
use tirol_vmapi::layout::MACOS_ARM64_16K;
use tirol_vmapi::vm::{Available, Vm};

pub const PAGE: u64 = 16 * 1024;
/// Data frames.
pub const BASE: u64 = 0x4800_0000;
pub const FRAMES: usize = 32;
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
pub type Mem<'a> = Phys<'a, Ram, Log>;

pub struct World<F = FrameAllocator<FRAMES>, T = FrameAllocator<TABLES>> {
    pub m: Mmu,
    pub log: Log,
    pub fr: F,
    pub tb: T,
}

/// A machine whose kernel linear map covers the data frames read/write, as B01's final
/// map covers free RAM.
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

pub fn frames() -> FrameAllocator<FRAMES> {
    FrameAllocator::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &[]).unwrap()
}

pub fn tables() -> FrameAllocator<TABLES> {
    FrameAllocator::new(Granule::K16, TBASE, TABLES as u64 * PAGE, &[]).unwrap()
}

pub fn world() -> World {
    world_with(frames(), tables())
}

pub fn world_with<F, T>(fr: F, tb: T) -> World<F, T> {
    let (m, log) = machine();
    World { m, log, fr, tb }
}

/// `Env` borrowing a world's fields.
#[macro_export]
macro_rules! env {
    ($w:expr) => {
        tirol_vmapi::vm::Env {
            mmu: &$w.m,
            frames: &mut $w.fr,
            tables: &mut $w.tb,
        }
    };
}

pub fn vm<F: FrameSource, T: FrameSource>(w: &mut World<F, T>, asid: Asid) -> Vm<SLOTS> {
    Vm::new(env!(w), asid, MACOS_ARM64_16K).unwrap()
}

/// Kernel access to user frames through the machine's linear map.
pub fn mem(w: &World<impl Sized, impl Sized>) -> Mem<'_> {
    Phys(&w.m)
}

/// Hardware walk of `va` in `asid`'s tables.
pub fn uwalk(m: &Mmu, asid: Asid, va: u64) -> Walk {
    let m = m.borrow();
    table::walk(&m.mem, m.root(asid).unwrap(), va)
}

/// Raw descriptor of the hardware leaf for `va` (0 if none).
pub fn uwalk_desc(m: &Mmu, asid: Asid, va: u64) -> u64 {
    match uwalk(m, asid, va) {
        Walk::Page { desc: d, .. } => d,
        _ => 0,
    }
}

/// Protection of the hardware leaf for `va`, if any.
pub fn uprot(m: &Mmu, asid: Asid, va: u64) -> Option<Prot> {
    match uwalk(m, asid, va) {
        Walk::Page { desc: d, .. } => desc::prot_of(d),
        _ => None,
    }
}

/// Protection of the kernel alias of `pa`.
pub fn kprot(m: &Mmu, pa: u64) -> Option<Prot> {
    let m = m.borrow();
    match table::walk(&m.mem, m.kroot, pa + KOFF) {
        Walk::Page { desc: d, .. } => desc::prot_of(d),
        _ => None,
    }
}

/// Fails the `fail_at`-th allocation (0-based) with OutOfMemory.
pub struct FailingFrames<F> {
    pub inner: F,
    pub calls: usize,
    pub fail_at: usize,
}
impl<F: FrameSource> FrameSource for FailingFrames<F> {
    fn granule(&self) -> Granule {
        self.inner.granule()
    }
    fn alloc(&mut self, owner: Asid) -> Result<u64> {
        let n = self.calls;
        self.calls += 1;
        if n == self.fail_at {
            return Err(Error::OutOfMemory);
        }
        self.inner.alloc(owner)
    }
    fn free(&mut self, owner: Asid, pa: u64) -> Result<()> {
        self.inner.free(owner, pa)
    }
    fn claim_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.claim_asid(a)
    }
    fn release_asid(&mut self, a: Asid) -> Result<()> {
        self.inner.release_asid(a)
    }
}
impl<F: Available> Available for FailingFrames<F> {
    fn available(&self) -> usize {
        self.inner.available()
    }
}
