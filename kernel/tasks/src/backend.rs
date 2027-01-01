//! Where a launch's address-space operations go.
//!
//! [`A06`] applies them to an A06 `AddressSpace` with caller-supplied hardware and
//! memory adapters (host doubles, recorded traces). [`B01`] routes them through B01's
//! `kernel/mmu` machine, which also builds and frees the stage-1 translation tables.
use core::cell::RefCell;
use tirol_memory::{
    AddressSpace, Asid, FrameSource, Granule, HwSink, Layout, Perm, PhysMem, Result,
};
use tirol_mmu::{Arch, Hw, Machine, Memory, Mmu};

/// The address-space operations a launch and an exit need. Every method is
/// all-or-nothing in the A06 sense: on error nothing new stays installed.
pub trait Backend {
    fn granule(&self) -> Granule;
    /// A new, empty space for `asid` (claims the ASID; B01 also allocates its root table).
    fn create<const P: usize>(&mut self, asid: Asid, window: Layout) -> Result<AddressSpace<P>>;
    #[allow(clippy::too_many_arguments)]
    fn map_zeroed<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
        perm: Perm,
        max: Perm,
    ) -> Result<()>;
    fn kernel_write<const P: usize>(
        &mut self,
        space: &AddressSpace<P>,
        va: u64,
        data: &[u8],
    ) -> Result<()>;
    fn protect<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
        perm: Perm,
    ) -> Result<()>;
    /// Remove every page and guard in `[va, va + len)` (no holes), invalidate their
    /// translations and return each backing frame to the frame source (B05-1).
    fn unmap<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
    ) -> Result<()>;
    /// Unmap everything, invalidate the ASID, release every frame (and table) and the ASID.
    fn destroy<const P: usize>(&mut self, space: AddressSpace<P>) -> Result<()>;
}

/// Plain A06: frames, kernel memory access and a hardware sink.
pub struct A06<'a, F, M, H> {
    pub frames: &'a mut F,
    pub mem: &'a mut M,
    pub hw: &'a mut H,
}

impl<F: FrameSource, M: PhysMem, H: HwSink> Backend for A06<'_, F, M, H> {
    fn granule(&self) -> Granule {
        self.frames.granule()
    }
    fn create<const P: usize>(&mut self, asid: Asid, window: Layout) -> Result<AddressSpace<P>> {
        AddressSpace::new(self.frames, asid, window)
    }
    fn map_zeroed<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
        perm: Perm,
        max: Perm,
    ) -> Result<()> {
        space.map_zeroed(self.frames, self.mem, self.hw, va, len, perm, max)
    }
    fn kernel_write<const P: usize>(
        &mut self,
        space: &AddressSpace<P>,
        va: u64,
        data: &[u8],
    ) -> Result<()> {
        space.kernel_write(self.mem, self.hw, va, data)
    }
    fn protect<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
        perm: Perm,
    ) -> Result<()> {
        space.protect(self.hw, va, len, perm)
    }
    fn unmap<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
    ) -> Result<()> {
        space.unmap(self.frames, self.hw, va, len)
    }
    fn destroy<const P: usize>(&mut self, space: AddressSpace<P>) -> Result<()> {
        space.destroy(self.frames, self.hw)
    }
}

/// B01's machine: user frames from `frames`, translation tables from `tables`.
pub struct B01<'a, Mm, Ar, F, T> {
    pub machine: &'a RefCell<Machine<Mm, Ar>>,
    pub frames: &'a mut F,
    pub tables: &'a mut T,
}

impl<Mm: Memory, Ar: Arch, F: FrameSource, T: FrameSource> Backend for B01<'_, Mm, Ar, F, T> {
    fn granule(&self) -> Granule {
        self.frames.granule()
    }
    fn create<const P: usize>(&mut self, asid: Asid, window: Layout) -> Result<AddressSpace<P>> {
        let space = AddressSpace::new(self.frames, asid, window)?;
        let created = self.machine.borrow_mut().create(self.tables, asid);
        if let Err(e) = created {
            // Nothing is mapped yet: A06 only invalidates the ASID and releases it.
            let r = space.destroy(self.frames, &mut Hw(self.machine));
            let sticky = self.machine.borrow_mut().error.take();
            r?;
            return Err(sticky.unwrap_or(e));
        }
        Ok(space)
    }
    fn map_zeroed<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
        perm: Perm,
        max: Perm,
    ) -> Result<()> {
        Mmu::map_zeroed(
            self.machine,
            space,
            self.frames,
            self.tables,
            va,
            len,
            perm,
            max,
        )
    }
    fn kernel_write<const P: usize>(
        &mut self,
        space: &AddressSpace<P>,
        va: u64,
        data: &[u8],
    ) -> Result<()> {
        Mmu::kernel_write(self.machine, space, va, data)
    }
    fn protect<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
        perm: Perm,
    ) -> Result<()> {
        Mmu::protect(self.machine, space, va, len, perm)
    }
    fn unmap<const P: usize>(
        &mut self,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
    ) -> Result<()> {
        Mmu::unmap(self.machine, space, self.frames, va, len)
    }
    fn destroy<const P: usize>(&mut self, space: AddressSpace<P>) -> Result<()> {
        Mmu::destroy(self.machine, space, self.frames, self.tables)
    }
}
