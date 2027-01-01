//! Anonymous `mmap`, `munmap` and `mprotect` on top of A06's address-space model, applied to
//! real stage-1 tables through B01's `Machine` (`tirol_mmu::Mmu`).
//!
//! Only private anonymous zero-fill memory is implemented. Every other mapping kind is an
//! explicit [`Fail::Unsupported`]. Pages the loader installs (image, stack, guard) are tagged
//! so that a Darwin call can never silently replace or free them.

use crate::errno::{EACCES, EINVAL, ENOMEM};
use crate::layout::Profile;
use crate::{unsup, Fail, Ret};
use core::cell::RefCell;
use tirol_memory::{
    Action, AddressSpace, Asid, Error, FrameAllocator, FrameSource, HwSink, Layout, Perm,
};
use tirol_mmu::{Arch, Machine, Memory, Mmu};

/// Darwin `PROT_*` and `MAP_*` values (xnu-12377.121.6 `bsd/sys/mman.h`).
pub mod flags {
    pub const PROT_NONE: i32 = 0;
    pub const PROT_READ: i32 = 1;
    pub const PROT_WRITE: i32 = 2;
    pub const PROT_EXEC: i32 = 4;

    pub const MAP_SHARED: i32 = 0x1;
    pub const MAP_PRIVATE: i32 = 0x2;
    pub const MAP_FIXED: i32 = 0x10;
    pub const MAP_RENAME: i32 = 0x20;
    pub const MAP_NORESERVE: i32 = 0x40;
    pub const MAP_RESERVED0080: i32 = 0x80;
    pub const MAP_NOEXTEND: i32 = 0x100;
    pub const MAP_HASSEMAPHORE: i32 = 0x200;
    pub const MAP_NOCACHE: i32 = 0x400;
    pub const MAP_JIT: i32 = 0x800;
    pub const MAP_ANON: i32 = 0x1000;
    pub const MAP_RESILIENT_CODESIGN: i32 = 0x2000;
    pub const MAP_RESILIENT_MEDIA: i32 = 0x4000;
    pub const MAP_32BIT: i32 = 0x8000;
    pub const MAP_TRANSLATED_ALLOW_EXECUTE: i32 = 0x20000;
    pub const MAP_UNIX03: i32 = 0x40000;
    pub const MAP_TPRO: i32 = 0x80000;

    /// Every flag the reference accepts; anything else is `EINVAL` there and here.
    pub const KNOWN: i32 = MAP_SHARED
        | MAP_PRIVATE
        | MAP_FIXED
        | MAP_RENAME
        | MAP_NORESERVE
        | MAP_RESERVED0080
        | MAP_NOEXTEND
        | MAP_HASSEMAPHORE
        | MAP_NOCACHE
        | MAP_JIT
        | MAP_ANON
        | MAP_RESILIENT_CODESIGN
        | MAP_RESILIENT_MEDIA
        | MAP_32BIT
        | MAP_TRANSLATED_ALLOW_EXECUTE
        | MAP_UNIX03
        | MAP_TPRO;
    /// Flags implemented as accepted hints with no effect on private anonymous zero-fill.
    pub const HINTS: i32 = MAP_NORESERVE | MAP_NOCACHE | MAP_UNIX03;
    /// For `MAP_ANON`, the `fd` argument carries VM flags; the top byte is the alias tag.
    pub const ANON_ALIAS_MASK: u32 = 0xFF00_0000;
}
use flags::*;

/// Who installed a page, and so which calls may change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Created by `mmap(MAP_ANON|MAP_PRIVATE)`.
    Anon,
    /// Installed by the loader from an image segment.
    Image,
    /// Installed by the loader for the initial thread stack.
    Stack,
    /// Never-backed guard page.
    Guard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tag {
    va: u64,
    kind: Kind,
    max: Perm,
}

/// Counters for measured VM operations. Every call updates exactly one outcome counter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub mmap: u32,
    pub munmap: u32,
    pub mprotect: u32,
    pub ok: u32,
    pub errno: u32,
    pub unsupported: u32,
    pub pages_mapped: u64,
    pub pages_unmapped: u64,
    pub pages_protected: u64,
}

/// Frame sources that can say how many frames remain, for all-or-nothing replacement.
pub trait Available: FrameSource {
    fn available(&self) -> usize;
}

impl<const N: usize> Available for FrameAllocator<N> {
    fn available(&self) -> usize {
        self.free_frames()
    }
}

/// What a VM call needs besides the space: B01's machine (tables, TLB, kernel aliases), data
/// frames, and the frames its page tables come from.
pub struct Env<'a, M, A, F, T> {
    pub mmu: &'a RefCell<Machine<M, A>>,
    pub frames: &'a mut F,
    pub tables: &'a mut T,
}

/// Drops actions. Used only to tear down a space whose tables were never created.
struct Nothing;

impl HwSink for Nothing {
    fn push(&mut self, _: Action) {}
}

/// A user address space with Darwin VM calls. Holds at most `P` pages (mapped or guard).
pub struct Vm<const P: usize> {
    space: AddressSpace<P>,
    profile: Profile,
    tags: [Option<Tag>; P],
    stats: Stats,
}

fn map_err(e: Error) -> Fail {
    match e {
        Error::OutOfMemory => Fail::Errno(ENOMEM),
        Error::Protection => Fail::Errno(EACCES),
        Error::Range => Fail::Errno(ENOMEM),
        Error::Unsupported => unsup("vm_model"),
    }
}

/// Darwin implies read for write or execute; W+X is refused, not faked.
fn user_perm(prot: i32) -> Ret<Perm> {
    let mut bits = (prot & 7) as u8;
    if bits & 6 != 0 {
        bits |= 1;
    }
    // A06 refuses W+X; that refusal is the Tirol answer.
    Perm::from_bits(bits).map_err(|_| unsup("vm_prot_wx"))
}

impl<const P: usize> Vm<P> {
    /// A fresh space for `asid` whose window is `[pagezero_end, user_max)` of `profile`, with
    /// its own level-1 table in the machine.
    pub fn new<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        env: Env<'_, M, A, F, T>,
        asid: Asid,
        profile: Profile,
    ) -> Ret<Self> {
        if env.frames.granule().shift() != profile.page_shift
            || env.tables.granule().shift() != profile.page_shift
        {
            return Err(unsup("vm_granule"));
        }
        let layout = Layout {
            lo: profile.pagezero_end,
            hi: profile.user_max,
        };
        let space = AddressSpace::new(env.frames, asid, layout).map_err(map_err)?;
        if let Err(e) = env.mmu.borrow_mut().create(env.tables, asid) {
            // Nothing was mapped, so no table refers to the space: only the ASID comes back.
            let _ = space.destroy(env.frames, &mut Nothing);
            return Err(map_err(e));
        }
        Ok(Vm {
            space,
            profile,
            tags: [None; P],
            stats: Stats::default(),
        })
    }

    pub fn space(&self) -> &AddressSpace<P> {
        &self.space
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    pub fn page_size(&self) -> u64 {
        self.profile.page_size()
    }
    /// Kind of the page holding `va`, if any.
    pub fn kind(&self, va: u64) -> Option<Kind> {
        self.tag(self.page(va)).map(|t| t.kind)
    }
    /// Tear down, returning every frame, every table and the ASID.
    pub fn destroy<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        self,
        env: Env<'_, M, A, F, T>,
    ) -> Ret<()> {
        Mmu::destroy(env.mmu, self.space, env.frames, env.tables).map_err(map_err)
    }

    fn page(&self, va: u64) -> u64 {
        va & !(self.page_size() - 1)
    }
    fn tag(&self, va: u64) -> Option<Tag> {
        self.tags.iter().flatten().find(|t| t.va == va).copied()
    }
    fn set_tags(&mut self, va: u64, end: u64, kind: Kind, max: Perm) {
        let mut page = va;
        while page < end {
            if let Some(slot) = self.tags.iter_mut().find(|t| t.is_none()) {
                *slot = Some(Tag {
                    va: page,
                    kind,
                    max,
                });
            }
            page += self.page_size();
        }
    }
    fn clear_tag(&mut self, va: u64) {
        for t in self.tags.iter_mut() {
            if t.is_some_and(|t| t.va == va) {
                *t = None;
            }
        }
    }
    fn used(&self) -> usize {
        self.tags.iter().flatten().count()
    }
    fn pages_in(&self, va: u64, end: u64) -> impl Iterator<Item = u64> {
        (va..end).step_by(self.page_size() as usize)
    }
    fn tagged_in(&self, va: u64, end: u64) -> impl Iterator<Item = Tag> + '_ {
        self.tags
            .iter()
            .flatten()
            .filter(move |t| t.va >= va && t.va < end)
            .copied()
    }
    fn finish<T>(&mut self, r: Ret<T>) -> Ret<T> {
        match r {
            Ok(_) => self.stats.ok += 1,
            Err(Fail::Errno(_)) => self.stats.errno += 1,
            Err(Fail::Unsupported { .. }) => self.stats.unsupported += 1,
        }
        r
    }

    /// Loader entry: map `[va, va+len)` zero-filled as `kind` with `perm` under `max`.
    #[allow(clippy::too_many_arguments)]
    pub fn install<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        va: u64,
        len: u64,
        perm: Perm,
        max: Perm,
        kind: Kind,
    ) -> Ret<()> {
        if kind == Kind::Anon || kind == Kind::Guard {
            return Err(Fail::Errno(EINVAL));
        }
        Mmu::map_zeroed(
            env.mmu,
            &mut self.space,
            env.frames,
            env.tables,
            va,
            len,
            perm,
            max,
        )
        .map_err(map_err)?;
        self.set_tags(va, va + len, kind, max);
        self.stats.pages_mapped += len / self.page_size();
        Ok(())
    }

    /// Loader entry: reserve `[va, va+len)` as guard pages.
    pub fn install_guard(&mut self, va: u64, len: u64) -> Ret<()> {
        self.space.map_guard(va, len).map_err(map_err)?;
        self.set_tags(va, va + len, Kind::Guard, Perm::NONE);
        Ok(())
    }

    /// Darwin `mmap` restricted to private anonymous memory. Returns the mapped address.
    #[allow(clippy::too_many_arguments)]
    pub fn mmap<M: Memory, A: Arch, F: Available, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        addr: u64,
        len: u64,
        prot: i32,
        flags: i32,
        fd: i32,
        _offset: i64,
    ) -> Ret<u64> {
        self.stats.mmap += 1;
        let r = self.mmap_inner(env, addr, len, prot, flags, fd);
        self.finish(r)
    }

    fn mmap_inner<M: Memory, A: Arch, F: Available, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        addr: u64,
        len: u64,
        prot: i32,
        flags: i32,
        fd: i32,
    ) -> Ret<u64> {
        // Argument checks the reference makes before any mapping work.
        if flags & !KNOWN != 0 || flags & MAP_TRANSLATED_ALLOW_EXECUTE != 0 {
            return Err(Fail::Errno(EINVAL));
        }
        if flags & MAP_UNIX03 != 0 && flags & (MAP_PRIVATE | MAP_SHARED) == 0 {
            return Err(Fail::Errno(EINVAL));
        }
        if prot & !7 != 0 {
            return Err(unsup("vm_prot_bits"));
        }
        if len == 0 {
            // The reference returns early without a mapping; what address it reports is not
            // pinned by source reading alone. Refuse explicitly until a Mac observation exists.
            return Err(Fail::Unsupported {
                what: "vm_map_zero_len",
                errno: EINVAL,
            });
        }
        // Mapping kinds Tirol does not implement.
        if flags & MAP_ANON == 0 {
            return Err(unsup("vm_map_file"));
        }
        if flags & MAP_SHARED != 0 {
            return Err(unsup("vm_map_shared"));
        }
        if flags & MAP_JIT != 0 {
            return Err(unsup("vm_map_jit"));
        }
        if flags & MAP_32BIT != 0 {
            return Err(unsup("vm_map_32bit"));
        }
        if flags & MAP_TPRO != 0 {
            return Err(unsup("vm_map_tpro"));
        }
        if flags & (MAP_RESILIENT_CODESIGN | MAP_RESILIENT_MEDIA) != 0 {
            return Err(unsup("vm_map_resilient"));
        }
        if flags & !(HINTS | MAP_PRIVATE | MAP_ANON | MAP_FIXED) != 0 {
            return Err(unsup("vm_map_flags"));
        }
        if fd != -1 && (fd as u32) & !ANON_ALIAS_MASK != 0 {
            return Err(unsup("vm_anon_flags"));
        }
        let perm = user_perm(prot)?;
        // Darwin gives anonymous memory VM_PROT_ALL as maximum. A06 refuses a W+X maximum,
        // so Tirol keeps the side the caller asked for; a later W<->X flip is reported.
        let max = if perm.exec() { Perm::RX } else { Perm::RW };
        let size = self.page_size();
        let alen = len
            .checked_add(size - 1)
            .map(|l| l & !(size - 1))
            .ok_or(Fail::Errno(EINVAL))?;
        let pages = (alen / size) as usize;

        let va = if flags & MAP_FIXED != 0 {
            if addr & (size - 1) != 0 {
                return Err(Fail::Errno(EINVAL));
            }
            let end = addr.checked_add(alen).ok_or(Fail::Errno(EINVAL))?;
            if addr < self.profile.pagezero_end
                || end > self.profile.user_max
                || self.profile.hits_commpage(addr, end)
            {
                return Err(Fail::Errno(ENOMEM));
            }
            self.replace_prepare(&*env.frames, addr, end, pages)?;
            addr
        } else {
            let hint = if addr == 0 {
                self.profile.mmap_base
            } else {
                addr.checked_add(size - 1)
                    .map(|a| a & !(size - 1))
                    .unwrap_or(u64::MAX)
            };
            let start = hint.max(self.profile.pagezero_end);
            match self.find_free(start, alen) {
                Some(va) => va,
                None => self
                    .find_free(self.profile.pagezero_end, alen)
                    .ok_or(Fail::Errno(ENOMEM))?,
            }
        };
        if flags & MAP_FIXED == 0 && (P - self.used() < pages || env.frames.available() < pages) {
            return Err(Fail::Errno(ENOMEM));
        }
        let end = va + alen;
        if flags & MAP_FIXED != 0 {
            // MAP_FIXED replaces existing anonymous pages (checked replaceable above).
            let old: [Option<Tag>; P] = self.tags;
            for t in old.iter().flatten().filter(|t| t.va >= va && t.va < end) {
                Mmu::unmap(env.mmu, &mut self.space, env.frames, t.va, size).map_err(map_err)?;
                self.clear_tag(t.va);
                self.stats.pages_unmapped += 1;
            }
        }
        Mmu::map_zeroed(
            env.mmu,
            &mut self.space,
            env.frames,
            env.tables,
            va,
            alen,
            perm,
            max,
        )
        .map_err(map_err)?;
        self.set_tags(va, end, Kind::Anon, max);
        self.stats.pages_mapped += pages as u64;
        Ok(va)
    }

    /// For MAP_FIXED: only anonymous pages may be replaced, and the whole request must fit
    /// after the replaced pages are returned, so a failure leaves the old pages in place.
    fn replace_prepare(&self, frames: &impl Available, va: u64, end: u64, pages: usize) -> Ret<()> {
        let mut existing = 0usize;
        for t in self.tagged_in(va, end) {
            if t.kind != Kind::Anon {
                return Err(unsup("vm_fixed_overlap"));
            }
            existing += 1;
        }
        if P - self.used() + existing < pages || frames.available() + existing < pages {
            return Err(Fail::Errno(ENOMEM));
        }
        Ok(())
    }

    /// First fit at or above `start` that avoids every tagged page and the commpage.
    fn find_free(&self, start: u64, len: u64) -> Option<u64> {
        let mut at = start;
        loop {
            let end = at.checked_add(len)?;
            if end > self.profile.user_max {
                return None;
            }
            if self.profile.hits_commpage(at, end) {
                at = self.profile.commpage.1;
                continue;
            }
            match self.tagged_in(at, end).map(|t| t.va).max() {
                Some(last) => at = last + self.page_size(),
                None => return Some(at),
            }
        }
    }

    /// Darwin `munmap`. Holes are allowed; loader-installed pages are not Darwin's to free.
    pub fn munmap<M: Memory, A: Arch, F: FrameSource, T>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        addr: u64,
        len: u64,
    ) -> Ret<()> {
        self.stats.munmap += 1;
        let r = self.munmap_inner(env, addr, len);
        self.finish(r)
    }

    fn munmap_inner<M: Memory, A: Arch, F: FrameSource, T>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        addr: u64,
        len: u64,
    ) -> Ret<()> {
        let size = self.page_size();
        if addr & (size - 1) != 0 || len == 0 {
            return Err(Fail::Errno(EINVAL));
        }
        let alen = len
            .checked_add(size - 1)
            .map(|l| l & !(size - 1))
            .ok_or(Fail::Errno(EINVAL))?;
        let end = addr.checked_add(alen).ok_or(Fail::Errno(EINVAL))?;
        if end > self.profile.user_max {
            return Err(Fail::Errno(EINVAL));
        }
        if self.tagged_in(addr, end).any(|t| t.kind != Kind::Anon) {
            return Err(unsup("vm_unmap_fixed"));
        }
        let mut result = Ok(());
        let old: [Option<Tag>; P] = self.tags;
        for page in old
            .iter()
            .flatten()
            .filter(|t| t.va >= addr && t.va < end)
            .map(|t| t.va)
        {
            let r = Mmu::unmap(env.mmu, &mut self.space, env.frames, page, size).map_err(map_err);
            if r.is_ok() {
                self.clear_tag(page);
                self.stats.pages_unmapped += 1;
            }
            result = result.and(r);
        }
        result
    }

    /// Darwin `mprotect`.
    pub fn mprotect<M: Memory, A: Arch>(
        &mut self,
        mmu: &RefCell<Machine<M, A>>,
        addr: u64,
        len: u64,
        prot: i32,
    ) -> Ret<()> {
        self.stats.mprotect += 1;
        let r = self.mprotect_inner(mmu, addr, len, prot);
        self.finish(r)
    }

    fn mprotect_inner<M: Memory, A: Arch>(
        &mut self,
        mmu: &RefCell<Machine<M, A>>,
        addr: u64,
        len: u64,
        prot: i32,
    ) -> Ret<()> {
        let size = self.page_size();
        if addr & (size - 1) != 0 {
            return Err(Fail::Errno(EINVAL));
        }
        if len == 0 {
            return Ok(());
        }
        let alen = len
            .checked_add(size - 1)
            .map(|l| l & !(size - 1))
            .ok_or(Fail::Errno(EINVAL))?;
        let end = addr.checked_add(alen).ok_or(Fail::Errno(EINVAL))?;
        let perm = user_perm(prot)?;
        for page in self.pages_in(addr, end) {
            match self.tag(page) {
                None => return Err(Fail::Errno(ENOMEM)),
                Some(t) if t.kind == Kind::Guard => return Err(unsup("vm_protect_guard")),
                Some(t) if perm.within(t.max) => {}
                Some(t) if t.kind == Kind::Anon => return Err(unsup("vm_protect_wx")),
                Some(_) => return Err(Fail::Errno(EACCES)),
            }
        }
        Mmu::protect(mmu, &mut self.space, addr, alen, perm).map_err(map_err)?;
        self.stats.pages_protected += alen / size;
        Ok(())
    }
}
