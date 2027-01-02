// SPDX-License-Identifier: Apache-2.0
//! Private K02 frame pool. C05's TTBR0 uses a different MAIR encoding, so
//! project the verified physical pages with the harness's RW/NX descriptors.
use core::cell::RefCell;
use tirol_mach::{Ipc, TaskId};
use tirol_machvm::{abi::*, Access, Env, Fail, Fault, MapId, Ret, Vm};
use tirol_memory::{Asid, FrameAllocator, Granule, Result};
use tirol_mmu::{
    desc::{self, Prot, KOFF, PAGE},
    table, Arch, Machine, Memory, Walk,
};

pub const VA: u64 = 0x180000000;
const N: usize = 9 * PAGE as usize;
#[repr(align(16384))]
struct Pool([u8; N]);
static mut POOL: Pool = Pool([0; N]);
fn base() -> u64 {
    (&raw mut POOL) as u64
}

struct Ram;
impl Ram {
    fn bytes(&mut self, pa: u64, len: usize) -> &mut [u8] {
        let i = pa.checked_sub(base()).expect("outside pool") as usize;
        // SAFETY: One State, one CPU, EL0 stopped. Each access borrows only
        // this pool, never the live C05 page tables or any RPC buffer.
        let pool = &raw mut POOL;
        unsafe { &mut (&mut (*pool).0)[i..][..len] }
    }
}
impl Memory for Ram {
    fn load(&self, pa: u64) -> u64 {
        let mut buf = [0; 8];
        self.read(pa, &mut buf).unwrap();
        u64::from_le_bytes(buf)
    }
    fn store(&mut self, pa: u64, v: u64) {
        self.bytes(pa, 8).copy_from_slice(&v.to_le_bytes());
    }
    fn read(&self, pa: u64, out: &mut [u8]) -> Result<()> {
        let i = pa.checked_sub(base()).expect("outside pool") as usize;
        // SAFETY: same exclusive EL1 execution as bytes(), immutable borrow only.
        let pool = &raw const POOL;
        out.copy_from_slice(unsafe { &(&(*pool).0)[i..][..out.len()] });
        Ok(())
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()> {
        self.bytes(pa, data.len()).copy_from_slice(data);
        Ok(())
    }
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        self.bytes(pa, len as usize).fill(0);
        Ok(())
    }
}

struct Cpu;
impl Arch for Cpu {
    fn tlbi_asid(&mut self, _: Asid) {
        // SAFETY: EL1 on the sole CPU, invalidate all local translations.
        unsafe {
            core::arch::asm!(
                "dsb ishst",
                "tlbi vmalle1",
                "dsb ish",
                "isb",
                options(nostack)
            )
        }
    }
    fn tlbi_va(&mut self, a: Asid, _: u64) {
        self.tlbi_asid(a)
    }
    fn tlbi_kva(&mut self, _: u64) {
        self.tlbi_asid(0)
    }
    fn barrier(&mut self) {
        // SAFETY: only memory and instruction barriers.
        unsafe { core::arch::asm!("dsb ish", "isb", options(nostack)) }
    }
    fn sync_icache(&mut self, _: u64, _: u64) {
        unreachable!("no executable maps")
    }
    fn set_ttbr0(&mut self, _: u64) {
        unreachable!("C05 owns TTBR0")
    }
}

struct Backing {
    mmu: RefCell<Machine<Ram, Cpu>>,
    frames: FrameAllocator<2>,
    tables: FrameAllocator<3>,
}
impl Backing {
    fn env(&mut self) -> Env<'_, Ram, Cpu, FrameAllocator<2>, FrameAllocator<3>> {
        Env {
            mmu: &self.mmu,
            frames: &mut self.frames,
            tables: &mut self.tables,
        }
    }
}

pub struct State {
    pub(super) vm: Vm,
    backing: Backing,
    map: MapId,
    pub(super) mapped: u64,
}

fn window(size: u64, install: bool) -> Ret<()> {
    unsafe extern "C" {
        fn c05_entry_window(va: u64, pa: u64, len: u64, install: u32) -> u32;
    }
    // SAFETY: Only K02 data frames in the reserved pool. C checks the whole
    // window for collisions on install and checks each frame before removal.
    let kr = unsafe { c05_entry_window(VA, base(), size, install.into()) };
    if kr == 0 {
        Ok(())
    } else {
        Err(Fail::Kern(kr))
    }
}

impl State {
    pub(super) fn new() -> Ret<Self> {
        let mut ram = Ram;
        let mut frames =
            FrameAllocator::new(Granule::K16, base(), 2 * PAGE, &[]).map_err(Fail::Hw)?;
        let tables = FrameAllocator::new(Granule::K16, base() + 2 * PAGE, 3 * PAGE, &[])
            .map_err(Fail::Hw)?;
        // K02 checks access through its own linear-map permission tree.
        let mut aliases = FrameAllocator::<4>::new(Granule::K16, base() + 5 * PAGE, 4 * PAGE, &[])
            .map_err(Fail::Hw)?;
        let root = table::new_table(&mut ram, &mut aliases, 1).map_err(Fail::Hw)?;
        for pa in [base(), base() + PAGE] {
            table::ensure(
                &mut ram,
                &mut aliases,
                1,
                root,
                KOFF + pa,
                &mut table::Created::default(),
            )
            .map_err(Fail::Hw)?;
            let leaf = desc::page(pa, Prot::K_RW, true).map_err(Fail::Hw)?;
            table::install(&mut ram, root, KOFF + pa, leaf).map_err(Fail::Hw)?;
        }
        let mut vm = Vm::new(&mut frames, 2)?;
        let mut backing = Backing {
            mmu: RefCell::new(Machine::new(ram, Cpu, root, 0)),
            frames,
            tables,
        };
        let map = vm.map_create(backing.env(), 1, VA, VA + 2 * PAGE)?;
        Ok(Self {
            vm,
            backing,
            map,
            mapped: 0,
        })
    }

    pub(super) fn allocate(&mut self, ipc: &Ipc, task: TaskId, size: u64) -> Ret<()> {
        if self.vm.live_objects() != 0 {
            return Err(Fail::Kern(KERN_NO_SPACE));
        }
        let who = ipc
            .task_lifetime(task)
            .ok_or(Fail::Kern(KERN_INVALID_RIGHT))?;
        self.vm.allocate_for_task(
            self.backing.env(),
            self.map,
            VA,
            size,
            VM_FLAGS_PURGABLE,
            who,
        )?;
        let result = self.project(size);
        if result.is_err() {
            self.vm.deallocate(self.backing.env(), self.map, VA, size)?;
        } else {
            self.mapped = size;
        }
        result
    }

    fn project(&mut self, size: u64) -> Ret<()> {
        for off in (0..size).step_by(PAGE as usize) {
            if self
                .vm
                .fault(self.backing.env(), self.map, VA + off, Access::Write)?
                != Fault::Resolved
            {
                return Err(Fail::Kern(KERN_FAILURE));
            }
            let mmu = self.backing.mmu.borrow();
            let root = mmu.root(1).map_err(Fail::Hw)?;
            if !matches!(table::walk(&mmu.mem,root,VA+off),Walk::Page{pa,..} if pa==base()+off) {
                return Err(Fail::Kern(KERN_FAILURE));
            }
        }
        window(size, true)
    }

    pub(super) fn unmap(&mut self) -> Ret<()> {
        window(self.mapped, false)?;
        self.vm
            .deallocate(self.backing.env(), self.map, VA, self.mapped)?;
        self.mapped = 0;
        Ok(())
    }

    pub(super) fn publish(
        &mut self,
        ipc: &mut Ipc,
        task: TaskId,
        va: u64,
        size: u64,
        prot: u32,
    ) -> Ret<u32> {
        let (h, _) = self.vm.make_memory_entry(
            self.backing.env(),
            self.map,
            size,
            va,
            prot | MAP_MEM_VM_SHARE,
        )?;
        let result = self.vm.publish_entry(ipc, task, h);
        if result.is_err() {
            self.vm.entry_release(self.backing.env(), h)?;
        }
        result
    }

    pub fn has_entry(&self, ipc: &Ipc, task: TaskId, name: u32) -> bool {
        self.vm.entry_for_port(ipc, task, name).is_ok()
    }

    pub(super) fn update<R>(&mut self, ipc: &mut Ipc, f: impl FnOnce(&mut Ipc) -> R) -> Ret<R> {
        self.vm.ipc_update(self.backing.env(), ipc, f)
    }

    pub(super) fn finish(&mut self, ipc: &mut Ipc, task: TaskId, owner: TaskId) -> Ret<()> {
        if self.mapped != 0 {
            self.unmap()?;
        }
        for id in [task, owner] {
            self.update(ipc, |i| i.destroy_task(id))?;
        }
        self.vm.map_destroy(self.backing.env(), self.map)?;
        if self.vm.live_objects() != 0
            || self.backing.frames.live_frames() != 0
            || self.backing.tables.live_frames() != 0
            || ipc.live_ports() != 0
            || ipc.audit().is_err()
        {
            return Err(Fail::Kern(KERN_FAILURE));
        }
        Ok(())
    }
}
