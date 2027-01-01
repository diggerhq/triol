//! Owned user address spaces with checked copy and all-or-nothing updates.
use crate::{Action, Asid, Error, FrameSource, Granule, HwSink, Perm, PhysMem, Result};

/// Half-open user VA window `[lo, hi)`. `lo` must be at least one page so the null page never maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub lo: u64,
    pub hi: u64,
}

/// The kind of access a fault or a copy performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Exec,
}

/// What a user access to one address meets, for fault classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Mapped { pa: u64 },
    Denied,
    Guard,
    Unmapped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Empty,
    Page {
        va: u64,
        pa: u64,
        perm: Perm,
        max: Perm,
    },
    Guard {
        va: u64,
    },
}

impl Slot {
    fn va(self) -> Option<u64> {
        match self {
            Slot::Empty => None,
            Slot::Page { va, .. } | Slot::Guard { va } => Some(va),
        }
    }
}

/// A user address space holding at most `P` page or guard entries. It exclusively owns
/// the frames it maps; each frame backs exactly one page. Call [`AddressSpace::destroy`]
/// to return them: dropping it instead leaves them owned (visible in `live_frames`).
pub struct AddressSpace<const P: usize> {
    asid: Asid,
    granule: Granule,
    layout: Layout,
    slots: [Slot; P],
}

impl<const P: usize> AddressSpace<P> {
    pub fn new(frames: &mut impl FrameSource, asid: Asid, layout: Layout) -> Result<Self> {
        let g = frames.granule();
        if layout.lo < g.size() || layout.lo >= layout.hi {
            return Err(Error::Range);
        }
        g.span(layout.lo, layout.hi - layout.lo)?;
        frames.claim_asid(asid)?;
        Ok(AddressSpace {
            asid,
            granule: g,
            layout,
            slots: [Slot::Empty; P],
        })
    }

    pub fn asid(&self) -> Asid {
        self.asid
    }
    pub fn granule(&self) -> Granule {
        self.granule
    }
    pub fn mapped_pages(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| matches!(s, Slot::Page { .. }))
            .count()
    }
    pub fn guard_pages(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| matches!(s, Slot::Guard { .. }))
            .count()
    }

    fn find(&self, va: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.va() == Some(va))
    }
    fn free_slots(&self) -> usize {
        self.slots.iter().filter(|s| **s == Slot::Empty).count()
    }
    fn pages(&self, va: u64, end: u64) -> impl Iterator<Item = u64> {
        let step = self.granule.size() as usize;
        (va..end).step_by(step)
    }
    /// Check a page-aligned span inside the window and return its end.
    fn window(&self, va: u64, len: u64) -> Result<u64> {
        let end = self.granule.span(va, len)?;
        if va < self.layout.lo || end > self.layout.hi {
            return Err(Error::Range);
        }
        Ok(end)
    }
    fn vacant(&self, va: u64, end: u64) -> Result<()> {
        let hit = self
            .slots
            .iter()
            .any(|s| s.va().is_some_and(|v| v >= va && v < end));
        if hit {
            return Err(Error::Range);
        }
        Ok(())
    }
    fn same_granule(&self, frames: &impl FrameSource) -> Result<()> {
        if frames.granule() != self.granule {
            return Err(Error::Unsupported);
        }
        Ok(())
    }

    /// Map `[va, va+len)` to fresh zeroed frames with `perm`, never exceeding `max`.
    /// On any failure every frame taken is returned and nothing reaches `hw`.
    #[allow(clippy::too_many_arguments)]
    pub fn map_zeroed(
        &mut self,
        frames: &mut impl FrameSource,
        mem: &mut impl PhysMem,
        hw: &mut impl HwSink,
        va: u64,
        len: u64,
        perm: Perm,
        max: Perm,
    ) -> Result<()> {
        self.same_granule(frames)?;
        Perm::from_bits(perm.bits())?;
        Perm::from_bits(max.bits())?;
        if !perm.within(max) {
            return Err(Error::Protection);
        }
        let end = self.window(va, len)?;
        self.vacant(va, end)?;
        let count = (len >> self.granule.shift()) as usize;
        if count > self.free_slots() {
            return Err(Error::OutOfMemory);
        }
        let size = self.granule.size();
        let mut done = 0usize;
        let mut failure = None;
        for page in self.pages(va, end) {
            let pa = match frames.alloc(self.asid) {
                Ok(pa) => pa,
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            };
            if let Err(e) = mem.zero(pa, size) {
                let _ = frames.free(self.asid, pa);
                failure = Some(e);
                break;
            }
            let i = self.find_empty();
            self.slots[i] = Slot::Page {
                va: page,
                pa,
                perm,
                max,
            };
            done += 1;
        }
        if let Some(e) = failure {
            for page in self.pages(va, end).take(done) {
                if let Some(i) = self.find(page) {
                    if let Slot::Page { pa, .. } = self.slots[i] {
                        let r = frames.free(self.asid, pa);
                        debug_assert!(r.is_ok());
                    }
                    self.slots[i] = Slot::Empty;
                }
            }
            return Err(e);
        }
        for page in self.pages(va, end) {
            if let Some(Slot::Page { pa, .. }) = self.find(page).map(|i| self.slots[i]) {
                hw.push(Action::Map {
                    asid: self.asid,
                    va: page,
                    pa,
                    perm,
                });
            }
        }
        hw.push(Action::Barrier);
        Ok(())
    }

    fn find_empty(&self) -> usize {
        // Callers check free_slots first.
        self.slots
            .iter()
            .position(|s| *s == Slot::Empty)
            .unwrap_or(0)
    }

    /// Record `[va, va+len)` as guard pages: never backed, never mappable until unmapped.
    pub fn map_guard(&mut self, va: u64, len: u64) -> Result<()> {
        let end = self.window(va, len)?;
        self.vacant(va, end)?;
        if (len >> self.granule.shift()) as usize > self.free_slots() {
            return Err(Error::OutOfMemory);
        }
        for page in self.pages(va, end) {
            let i = self.find_empty();
            self.slots[i] = Slot::Guard { va: page };
        }
        Ok(())
    }

    /// Change the permission of every page in the span. All pages must be mapped and allow
    /// `perm` under their maximum; otherwise nothing changes.
    pub fn protect(&mut self, hw: &mut impl HwSink, va: u64, len: u64, perm: Perm) -> Result<()> {
        Perm::from_bits(perm.bits())?;
        let end = self.window(va, len)?;
        for page in self.pages(va, end) {
            match self.find(page).map(|i| self.slots[i]) {
                Some(Slot::Page { max, .. }) if perm.within(max) => {}
                Some(Slot::Page { .. }) => return Err(Error::Protection),
                _ => return Err(Error::Range),
            }
        }
        let size = self.granule.size();
        let mut changed = false;
        // Instructions must be visible before any page becomes executable.
        for page in self.pages(va, end) {
            if let Some(Slot::Page { perm: old, .. }) = self.find(page).map(|i| self.slots[i]) {
                if perm.exec() && !old.exec() {
                    hw.push(Action::SyncInstructions {
                        asid: self.asid,
                        va: page,
                        len: size,
                    });
                }
            }
        }
        for page in self.pages(va, end) {
            let i = self.find(page).ok_or(Error::Range)?;
            if let Slot::Page {
                perm: ref mut old, ..
            } = self.slots[i]
            {
                if *old != perm {
                    *old = perm;
                    changed = true;
                    hw.push(Action::Protect {
                        asid: self.asid,
                        va: page,
                        perm,
                    });
                }
            }
        }
        if changed {
            for page in self.pages(va, end) {
                hw.push(Action::InvalidateVa {
                    asid: self.asid,
                    va: page,
                });
            }
            hw.push(Action::Barrier);
        }
        Ok(())
    }

    /// Remove every page and guard in the span; no holes allowed. Translations are invalidated
    /// and a barrier completes before any frame is returned.
    pub fn unmap(
        &mut self,
        frames: &mut impl FrameSource,
        hw: &mut impl HwSink,
        va: u64,
        len: u64,
    ) -> Result<()> {
        self.same_granule(frames)?;
        let end = self.window(va, len)?;
        for page in self.pages(va, end) {
            self.find(page).ok_or(Error::Range)?;
        }
        let mut any = false;
        for page in self.pages(va, end) {
            if let Some(Slot::Page { .. }) = self.find(page).map(|i| self.slots[i]) {
                hw.push(Action::Unmap {
                    asid: self.asid,
                    va: page,
                });
                any = true;
            }
        }
        if any {
            for page in self.pages(va, end) {
                if let Some(Slot::Page { .. }) = self.find(page).map(|i| self.slots[i]) {
                    hw.push(Action::InvalidateVa {
                        asid: self.asid,
                        va: page,
                    });
                }
            }
            hw.push(Action::Barrier);
        }
        let mut result = Ok(());
        for page in self.pages(va, end) {
            if let Some(i) = self.find(page) {
                if let Slot::Page { pa, .. } = self.slots[i] {
                    result = result.and(self.release(frames, hw, pa));
                }
                self.slots[i] = Slot::Empty;
            }
        }
        result
    }

    fn release(&self, frames: &mut impl FrameSource, hw: &mut impl HwSink, pa: u64) -> Result<()> {
        frames.free(self.asid, pa)?;
        hw.push(Action::FrameReleased { pa });
        Ok(())
    }

    /// Tear down the space: invalidate the ASID, then return every frame and the ASID.
    pub fn destroy(mut self, frames: &mut impl FrameSource, hw: &mut impl HwSink) -> Result<()> {
        self.same_granule(frames)?;
        for s in self.slots {
            if let Slot::Page { va, .. } = s {
                hw.push(Action::Unmap {
                    asid: self.asid,
                    va,
                });
            }
        }
        hw.push(Action::InvalidateAsid { asid: self.asid });
        hw.push(Action::Barrier);
        let mut result = Ok(());
        for i in 0..P {
            if let Slot::Page { pa, .. } = self.slots[i] {
                result = result.and(self.release(frames, hw, pa));
            }
            self.slots[i] = Slot::Empty;
        }
        result.and(frames.release_asid(self.asid))
    }

    /// Physical address and permission of the page holding `va`, if it is mapped.
    pub fn translate(&self, va: u64) -> Option<(u64, Perm)> {
        let page = self.granule.align_down(va);
        match self.find(page).map(|i| self.slots[i]) {
            Some(Slot::Page { pa, perm, .. }) => Some((pa + (va - page), perm)),
            _ => None,
        }
    }

    /// Classify a user access to `va`.
    pub fn probe(&self, va: u64, access: Access) -> Probe {
        let page = self.granule.align_down(va);
        match self.find(page).map(|i| self.slots[i]) {
            Some(Slot::Page { pa, perm, .. }) => {
                let ok = match access {
                    Access::Read => perm.read(),
                    Access::Write => perm.write(),
                    Access::Exec => perm.exec(),
                };
                if ok {
                    Probe::Mapped {
                        pa: pa + (va - page),
                    }
                } else {
                    Probe::Denied
                }
            }
            Some(Slot::Guard { .. }) => Probe::Guard,
            _ => Probe::Unmapped,
        }
    }

    /// Check that every byte of `[va, va+len)` allows `access`, before any byte is copied.
    fn check(&self, va: u64, len: u64, access: Access) -> Result<()> {
        if len == 0 {
            return if va <= self.layout.hi {
                Ok(())
            } else {
                Err(Error::Range)
            };
        }
        let end = va.checked_add(len).ok_or(Error::Range)?;
        if va < self.layout.lo || end > self.layout.hi {
            return Err(Error::Range);
        }
        let mut page = self.granule.align_down(va);
        while page < end {
            match self.probe(page, access) {
                Probe::Mapped { .. } => {}
                Probe::Denied => return Err(Error::Protection),
                Probe::Guard | Probe::Unmapped => return Err(Error::Range),
            }
            page += self.granule.size();
        }
        Ok(())
    }

    /// Visit the physical pieces of a checked span.
    fn pieces(
        &self,
        va: u64,
        len: usize,
        mut f: impl FnMut(u64, core::ops::Range<usize>) -> Result<()>,
    ) -> Result<()> {
        let mut done = 0usize;
        while done < len {
            let at = va + done as u64;
            let room = (self.granule.size() - (at & (self.granule.size() - 1))) as usize;
            let n = room.min(len - done);
            let pa = self.translate(at).ok_or(Error::Range)?.0;
            f(pa, done..done + n)?;
            done += n;
        }
        Ok(())
    }

    /// Copy user bytes at `va` into `buf`. Needs read permission on every page.
    pub fn copy_in(&self, mem: &impl PhysMem, va: u64, buf: &mut [u8]) -> Result<()> {
        self.check(va, buf.len() as u64, Access::Read)?;
        self.pieces(va, buf.len(), |pa, r| mem.read(pa, &mut buf[r]))
    }

    /// Copy `data` to user memory at `va`. Needs write permission on every page;
    /// nothing is written unless the whole span passes.
    pub fn copy_out(&self, mem: &mut impl PhysMem, va: u64, data: &[u8]) -> Result<()> {
        self.check(va, data.len() as u64, Access::Write)?;
        self.pieces(va, data.len(), |pa, r| mem.write(pa, &data[r]))
    }

    /// Kernel-privileged initialization, e.g. loading a segment into private backing.
    /// Every byte must be mapped (user permission is not consulted). Executable pages
    /// touched get [`Action::SyncInstructions`] followed by a barrier.
    pub fn kernel_write(
        &self,
        mem: &mut impl PhysMem,
        hw: &mut impl HwSink,
        va: u64,
        data: &[u8],
    ) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let end = va.checked_add(data.len() as u64).ok_or(Error::Range)?;
        if va < self.layout.lo || end > self.layout.hi {
            return Err(Error::Range);
        }
        let size = self.granule.size();
        let first = self.granule.align_down(va);
        let mut page = first;
        while page < end {
            self.translate(page).ok_or(Error::Range)?;
            page += size;
        }
        self.pieces(va, data.len(), |pa, r| mem.write(pa, &data[r]))?;
        let mut synced = false;
        let mut page = first;
        while page < end {
            if self.translate(page).is_some_and(|(_, p)| p.exec()) {
                hw.push(Action::SyncInstructions {
                    asid: self.asid,
                    va: page,
                    len: size,
                });
                synced = true;
            }
            page += size;
        }
        if synced {
            hw.push(Action::Barrier);
        }
        Ok(())
    }
}
