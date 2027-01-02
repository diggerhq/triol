//! The Mach VM model: maps (one per task), VM objects, resident pages and named memory
//! entries, applied to B01's real stage-1 tables.
//!
//! Pages are filled lazily: a call records entries, and the first touch faults a zeroed
//! frame in through [`Vm::fault`]. A frame held by more than one object page (after a
//! copy-on-write copy) is mapped without write permission in every map; a write fault copies
//! it first. Sharing through a memory entry shares the object itself, so every map sees the
//! same frame and the same bytes.
//!
//! Frames for object pages come from the caller's data `FrameSource` under one owner ASID
//! claimed by [`Vm::new`]; page-table frames come from `tables` under each map's ASID.

use crate::abi::*;
use core::cell::RefCell;
use tirol_mach::{
    ipc::{MemoryEntryPort, TaskLifetime},
    Ipc, TaskId,
};
use tirol_memory::{Action, AddressSpace, Asid, Error, FrameSource, Granule, Layout, Perm};
use tirol_mmu::desc::{self, Prot};
use tirol_mmu::table::{self, Walk};
use tirol_mmu::{Arch, Machine, Memory, Mmu, Phys};

use tirol_memory::PhysMem;

pub const PAGE: u64 = desc::PAGE;
pub const MAX_MAPS: usize = 4;
/// Map entries, one pool shared by every map of a `Vm`: a single map may hold all of them.
/// dyld leaves three entries per image, so 256 fits about 80 images. Past it a call that needs
/// a new entry fails with KERN_RESOURCE_SHORTAGE and changes nothing. One pool (not one table per
/// map) keeps `Vm` small enough to build on a 128 KiB debug kernel stack.
pub const MAX_ENTRIES: usize = 256;
pub const MAX_OBJECTS: usize = 48;
pub const MAX_PAGES: usize = 128;
pub const MAX_NAMED: usize = 16;

/// Why a call did not succeed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// The `kern_return_t` the reference gives for this input.
    Kern(u32),
    /// Not implemented. The kernel must emit `T0 UNSUPPORTED <launch> <what>`; `what`
    /// matches `[0-9a-z_]{1,32}`. The guest sees KERN_NOT_SUPPORTED.
    Unsupported(&'static str),
    /// B01 refused an action: an invariant broke. Never a Darwin answer.
    Hw(Error),
}

impl Fail {
    /// The `kern_return_t` a guest sees.
    pub fn kr(self) -> u32 {
        match self {
            Fail::Kern(k) => k,
            Fail::Unsupported(_) => KERN_NOT_SUPPORTED,
            Fail::Hw(_) => KERN_FAILURE,
        }
    }
}

pub type Ret<T> = core::result::Result<T, Fail>;

const fn kern<T>(k: u32) -> Ret<T> {
    Err(Fail::Kern(k))
}

/// A task's map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapId(pub u8);

/// A named memory entry (what `mach_make_memory_entry_64` returns as a port).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryId(pub u8);

/// Kind of user access that faulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Exec,
}

/// What a user fault becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// A page was installed or upgraded; resume the thread.
    Resolved,
    /// Deliver a Mach exception: `code` is the `vm_fault` result, `subcode` the address.
    Exception {
        exception: u32,
        code: u32,
        subcode: u64,
    },
}

/// One `mach_vm_region` answer (basic 64 and extended flavours share it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Region {
    pub start: u64,
    pub size: u64,
    pub protection: u32,
    pub max_protection: u32,
    pub inheritance: u32,
    pub shared: bool,
    /// Offset of `start` in the backing object, in bytes.
    pub offset: u64,
    pub user_tag: u8,
    pub pages_resident: u32,
    /// Number of maps and memory entries holding the object.
    pub ref_count: u32,
    pub share_mode: u8,
}

impl Region {
    /// `vm_region_basic_info_data_64_t` bytes (pack 4).
    pub fn basic_info_64(&self) -> [u8; 4 * VM_REGION_BASIC_INFO_COUNT_64 as usize] {
        let mut b = [0u8; 36];
        b[0..4].copy_from_slice(&self.protection.to_le_bytes());
        b[4..8].copy_from_slice(&self.max_protection.to_le_bytes());
        b[8..12].copy_from_slice(&self.inheritance.to_le_bytes());
        b[12..16].copy_from_slice(&u32::from(self.shared).to_le_bytes());
        // reserved (16..20), behavior (28..32) and user_wired_count (32..34) stay 0.
        b[20..28].copy_from_slice(&self.offset.to_le_bytes());
        b
    }
    /// `vm_region_extended_info_data_t` bytes. Pages are never swapped or tracked as dirty
    /// here, so those counters are 0.
    pub fn extended_info(&self) -> [u8; 4 * VM_REGION_EXTENDED_INFO_COUNT as usize] {
        let mut b = [0u8; 36];
        b[0..4].copy_from_slice(&self.protection.to_le_bytes());
        b[4..8].copy_from_slice(&u32::from(self.user_tag).to_le_bytes());
        b[8..12].copy_from_slice(&self.pages_resident.to_le_bytes());
        b[24..28].copy_from_slice(&self.ref_count.to_le_bytes());
        b[31] = self.share_mode;
        b
    }
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    /// Index of the map holding it.
    map: u8,
    start: u64,
    end: u64,
    obj: u8,
    /// First object page of `start`.
    off: u64,
    prot: u32,
    max: u32,
    inherit: u32,
    tag: u8,
}

impl Entry {
    fn pages(&self) -> u64 {
        (self.end - self.start) / PAGE
    }
    fn covers(&self, obj: u8, idx: u64) -> bool {
        self.obj == obj && idx >= self.off && idx < self.off + self.pages()
    }
    fn va(&self, idx: u64) -> u64 {
        self.start + (idx - self.off) * PAGE
    }
    fn idx(&self, va: u64) -> u64 {
        self.off + (va - self.start) / PAGE
    }
}

#[derive(Debug, Clone, Copy)]
struct MapState {
    asid: Asid,
    lo: u64,
    hi: u64,
}

#[derive(Debug, Clone, Copy)]
struct Object {
    pages: u64,
    allocator: Option<TaskLifetime>,
    ledger_tag: Option<i32>,
    /// Entries and named entries holding it.
    refs: u32,
    purgeable: bool,
    state: u32,
}

#[derive(Debug, Clone, Copy)]
struct Resident {
    obj: u8,
    idx: u64,
    pa: u64,
}

#[derive(Debug)]
struct Named {
    port: Option<MemoryEntryPort>,
    obj: u8,
    off: u64,
    pages: u64,
    prot: u32,
}

/// Where a new entry's object comes from.
#[derive(Debug, Clone, Copy)]
enum Source {
    Fresh { purgeable: bool },
    Share { obj: u8, off: u64 },
    Copy { obj: u8, off: u64 },
}

/// What a VM call needs besides the model: B01's machine, data frames, and table frames.
pub struct Env<'a, M, A, F, T> {
    pub mmu: &'a RefCell<Machine<M, A>>,
    pub frames: &'a mut F,
    pub tables: &'a mut T,
}

/// Placeholder `FrameSource` for building the empty `AddressSpace` handed to `Mmu::destroy`:
/// the map's ASID is already claimed in the real data source.
struct Claimed;
impl FrameSource for Claimed {
    fn granule(&self) -> Granule {
        Granule::K16
    }
    fn alloc(&mut self, _: Asid) -> tirol_memory::Result<u64> {
        Err(Error::Unsupported)
    }
    fn free(&mut self, _: Asid, _: u64) -> tirol_memory::Result<()> {
        Err(Error::Unsupported)
    }
    fn claim_asid(&mut self, _: Asid) -> tirol_memory::Result<()> {
        Ok(())
    }
    fn release_asid(&mut self, _: Asid) -> tirol_memory::Result<()> {
        Ok(())
    }
}

fn round(x: u64) -> Ret<u64> {
    x.checked_add(PAGE - 1)
        .map(|v| v & !(PAGE - 1))
        .ok_or(Fail::Kern(KERN_INVALID_ARGUMENT))
}

fn trunc(x: u64) -> u64 {
    x & !(PAGE - 1)
}

/// `[trunc(addr), round(addr + size))`, or KERN_INVALID_ARGUMENT on overflow.
fn span(addr: u64, size: u64) -> Ret<(u64, u64)> {
    let end = addr
        .checked_add(size)
        .ok_or(Fail::Kern(KERN_INVALID_ARGUMENT))?;
    Ok((trunc(addr), round(end)?))
}

/// Hardware permission for an entry protection. Write or execute imply read on arm64;
/// a frame shared copy-on-write is never writable. `None` leaves the page unmapped.
fn hw_perm(prot: u32, cow: bool) -> Option<Perm> {
    let mut b = (prot & VM_PROT_ALL) as u8;
    if b == 0 {
        return None;
    }
    if b & 6 != 0 {
        b |= 1;
    }
    if cow {
        b &= !2;
    }
    Perm::from_bits(b).ok()
}

fn prot_eq(d: u64, p: Perm) -> bool {
    desc::prot_of(d)
        == Some(Prot {
            user: true,
            write: p.write(),
            exec: p.exec(),
            device: false,
        })
}

/// Reject W+X current protections: refused, not faked.
fn check_wx(prot: u32) -> Ret<()> {
    if prot & (VM_PROT_WRITE | VM_PROT_EXECUTE) == VM_PROT_WRITE | VM_PROT_EXECUTE {
        return Err(Fail::Unsupported("vm_prot_wx"));
    }
    Ok(())
}

/// Flag policy shared by allocate and map. `allowed` is the reference's accepted set.
pub fn check_flags(flags: u32, allowed: u32) -> Ret<()> {
    if flags & !allowed != 0 {
        return kern(KERN_INVALID_ARGUMENT);
    }
    let unsupported = [
        (VM_FLAGS_4GB_CHUNK, "vm_flags_4gb_chunk"),
        (VM_FLAGS_RANDOM_ADDR, "vm_flags_random_addr"),
        (VM_FLAGS_PERMANENT, "vm_flags_permanent"),
        (VM_FLAGS_SUPERPAGE_MASK, "vm_flags_superpage"),
        (VM_FLAGS_HW, "vm_flags_hw"),
        (
            VM_FLAGS_RETURN_DATA_ADDR | VM_FLAGS_RETURN_4K_DATA_ADDR,
            "vm_flags_return_data_addr",
        ),
    ];
    for (bits, what) in unsupported {
        if flags & bits != 0 {
            return Err(Fail::Unsupported(what));
        }
    }
    Ok(())
}

/// Actual resident object bytes for a task and tag. Aliases do not add charges.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Ledger {
    pub objects: usize,
    pub nonvolatile_bytes: u64,
    pub volatile_bytes: u64,
}

/// The Mach VM state of every task.
pub struct Vm {
    owner: Asid,
    maps: [Option<MapState>; MAX_MAPS],
    ents: [Option<Entry>; MAX_ENTRIES],
    objs: [Option<Object>; MAX_OBJECTS],
    pages: [Option<Resident>; MAX_PAGES],
    named: [Option<Named>; MAX_NAMED],
}

impl<M: Memory, A: Arch, F: FrameSource, T: FrameSource> Env<'_, M, A, F, T> {
    fn apply(&self, a: Action) -> Ret<()> {
        self.mmu.borrow_mut().apply(a).map_err(Fail::Hw)
    }
    fn leaf(&self, asid: Asid, va: u64) -> Option<u64> {
        let m = self.mmu.borrow();
        match table::walk(&m.mem, m.root(asid).ok()?, va) {
            Walk::Page { desc: d, .. } => Some(d),
            _ => None,
        }
    }
    fn phys(&self) -> Phys<'_, M, A> {
        Phys(self.mmu)
    }
}

impl Vm {
    /// Claims `owner` in `frames` for object pages.
    pub fn new(frames: &mut impl FrameSource, owner: Asid) -> Ret<Vm> {
        if frames.granule().size() != PAGE {
            return Err(Fail::Unsupported("vm_granule"));
        }
        frames.claim_asid(owner).map_err(Fail::Hw)?;
        Ok(Vm {
            owner,
            maps: [None; MAX_MAPS],
            ents: [None; MAX_ENTRIES],
            objs: [None; MAX_OBJECTS],
            pages: [None; MAX_PAGES],
            named: [const { None }; MAX_NAMED],
        })
    }

    /// A new empty map for `asid` covering `[lo, hi)`, with its own level-1 table.
    pub fn map_create<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        asid: Asid,
        lo: u64,
        hi: u64,
    ) -> Ret<MapId> {
        if lo < PAGE || lo >= hi || (lo | hi) & (PAGE - 1) != 0 || hi > 1 << desc::VA_BITS {
            return kern(KERN_INVALID_ARGUMENT);
        }
        let i = self
            .maps
            .iter()
            .position(|m| m.is_none())
            .ok_or(Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
        env.frames.claim_asid(asid).map_err(Fail::Hw)?;
        if let Err(e) = env.mmu.borrow_mut().create(env.tables, asid) {
            let _ = env.frames.release_asid(asid);
            return Err(Fail::Hw(e));
        }
        self.maps[i] = Some(MapState { asid, lo, hi });
        Ok(MapId(i as u8))
    }

    /// Remove every entry, then free the map's tables and release its ASID.
    pub fn map_destroy<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        mut env: Env<'_, M, A, F, T>,
        map: MapId,
    ) -> Ret<()> {
        let m = self.map(map)?;
        let (asid, lo, hi) = (m.asid, m.lo, m.hi);
        self.remove_range(&mut env, map.0 as usize, lo, hi)?;
        let space =
            AddressSpace::<1>::new(&mut Claimed, asid, Layout { lo, hi }).map_err(Fail::Hw)?;
        Mmu::destroy(env.mmu, space, env.frames, env.tables).map_err(Fail::Hw)?;
        self.maps[map.0 as usize] = None;
        Ok(())
    }

    pub fn asid(&self, map: MapId) -> Ret<Asid> {
        Ok(self.map(map)?.asid)
    }

    /// Object frames currently held (for leak checks).
    pub fn resident_frames(&self) -> usize {
        let mut n = 0;
        for (i, p) in self.pages.iter().enumerate() {
            if let Some(p) = p {
                if !self.pages[..i].iter().flatten().any(|q| q.pa == p.pa) {
                    n += 1;
                }
            }
        }
        n
    }
    pub fn live_objects(&self) -> usize {
        self.objs.iter().flatten().count()
    }
    pub fn live_entries(&self) -> usize {
        self.named.iter().flatten().count()
    }

    fn map(&self, map: MapId) -> Ret<&MapState> {
        self.maps
            .get(map.0 as usize)
            .and_then(|m| m.as_ref())
            .ok_or(Fail::Kern(KERN_INVALID_ARGUMENT))
    }

    fn mapst(&mut self, m: usize) -> &mut MapState {
        self.maps[m].as_mut().expect("live map")
    }

    /// Entries of map `m`.
    fn ents(&self, m: usize) -> impl Iterator<Item = &Entry> {
        self.ents
            .iter()
            .flatten()
            .filter(move |e| e.map as usize == m)
    }

    fn entry_at(&self, m: usize, va: u64) -> Option<(usize, Entry)> {
        self.ents.iter().enumerate().find_map(|(i, e)| {
            e.filter(|e| e.map as usize == m && e.start <= va && va < e.end)
                .map(|e| (i, e))
        })
    }

    fn overlaps(&self, m: usize, start: u64, end: u64) -> Option<Entry> {
        self.ents(m)
            .find(|e| e.start < end && start < e.end)
            .copied()
    }

    /// Free slots in the shared entry pool.
    fn free_entries(&self) -> usize {
        self.ents.iter().filter(|e| e.is_none()).count()
    }

    fn free_slot(&self) -> usize {
        self.ents
            .iter()
            .position(|x| x.is_none())
            .expect("capacity checked")
    }

    fn shares(&self, pa: u64) -> usize {
        self.pages.iter().flatten().filter(|p| p.pa == pa).count()
    }

    fn page_of(&self, obj: u8, idx: u64) -> Option<usize> {
        self.pages
            .iter()
            .position(|p| matches!(p, Some(p) if p.obj == obj && p.idx == idx))
    }

    fn covered(&self, obj: u8, idx: u64) -> bool {
        self.ents.iter().flatten().any(|e| e.covers(obj, idx))
            || self
                .named
                .iter()
                .flatten()
                .any(|n| n.obj == obj && idx >= n.off && idx < n.off + n.pages)
    }

    /// Maps and memory entries holding `obj`.
    fn sharers(&self, obj: u8) -> u32 {
        let maps = (0..MAX_MAPS)
            .filter(|&m| self.ents(m).any(|e| e.obj == obj))
            .count();
        let named = self.named.iter().flatten().filter(|n| n.obj == obj).count();
        (maps + named) as u32
    }

    fn new_obj(&mut self, purgeable: bool, pages: u64) -> Ret<u8> {
        let i = self
            .objs
            .iter()
            .position(|o| o.is_none())
            .ok_or(Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
        self.objs[i] = Some(Object {
            pages,
            allocator: None,
            ledger_tag: None,
            refs: 0,
            purgeable,
            state: VM_PURGABLE_NONVOLATILE,
        });
        Ok(i as u8)
    }

    fn obj(&mut self, obj: u8) -> &mut Object {
        self.objs[obj as usize].as_mut().expect("live object")
    }

    /// A new object holding a copy-on-write snapshot of `pages` pages of `src` from `off`.
    /// The source's writable mappings of every snapshotted frame lose write permission.
    fn cow_copy<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        src: u8,
        off: u64,
        pages: u64,
    ) -> Ret<u8> {
        let inside = |p: &Resident| p.obj == src && p.idx >= off && p.idx < off + pages;
        let need = self.pages.iter().flatten().filter(|p| inside(p)).count();
        let free = self.pages.iter().filter(|p| p.is_none()).count();
        if need > free {
            return kern(KERN_RESOURCE_SHORTAGE);
        }
        let purgeable = false;
        let dst = self.new_obj(purgeable, pages)?;
        for i in 0..MAX_PAGES {
            let Some(p) = self.pages[i] else { continue };
            if !inside(&p) {
                continue;
            }
            let j = self
                .pages
                .iter()
                .position(|q| q.is_none())
                .expect("counted");
            self.pages[j] = Some(Resident {
                obj: dst,
                idx: p.idx - off,
                pa: p.pa,
            });
            self.resync(env, src, p.idx)?;
        }
        Ok(dst)
    }

    /// Bring every existing leaf of `(obj, idx)` in line with the model.
    fn resync<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &self,
        env: &mut Env<'_, M, A, F, T>,
        obj: u8,
        idx: u64,
    ) -> Ret<()> {
        for e in self.ents.iter().flatten().filter(|e| e.covers(obj, idx)) {
            if let Some(ms) = &self.maps[e.map as usize] {
                self.sync_va(env, ms.asid, e, e.va(idx))?;
            }
        }
        Ok(())
    }

    /// Update one existing leaf: drop it if it no longer matches, tighten or relax it if
    /// only the permission changed. Missing leaves stay missing (filled on fault).
    fn sync_va<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &self,
        env: &mut Env<'_, M, A, F, T>,
        asid: Asid,
        e: &Entry,
        va: u64,
    ) -> Ret<()> {
        let Some(d) = env.leaf(asid, va) else {
            return Ok(());
        };
        let want = self
            .page_of(e.obj, e.idx(va))
            .and_then(|i| self.pages[i])
            .and_then(|p| hw_perm(e.prot, self.shares(p.pa) > 1).map(|perm| (p.pa, perm)));
        match want {
            Some((pa, perm)) if pa == desc::oa(d) => {
                if !prot_eq(d, perm) {
                    env.apply(Action::Protect { asid, va, perm })?;
                    env.apply(Action::InvalidateVa { asid, va })?;
                    env.apply(Action::Barrier)?;
                    if perm.exec() {
                        env.apply(Action::SyncInstructions {
                            asid,
                            va,
                            len: PAGE,
                        })?;
                    }
                }
            }
            _ => {
                env.apply(Action::Unmap { asid, va })?;
                env.apply(Action::InvalidateVa { asid, va })?;
                env.apply(Action::Barrier)?;
            }
        }
        Ok(())
    }

    /// Remove every leaf of `(obj, idx)` in every map.
    fn unmap_all<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &self,
        env: &mut Env<'_, M, A, F, T>,
        obj: u8,
        idx: u64,
    ) -> Ret<()> {
        for e in self.ents.iter().flatten().filter(|e| e.covers(obj, idx)) {
            if let Some(ms) = &self.maps[e.map as usize] {
                let va = e.va(idx);
                if env.leaf(ms.asid, va).is_some() {
                    env.apply(Action::Unmap { asid: ms.asid, va })?;
                    env.apply(Action::InvalidateVa { asid: ms.asid, va })?;
                }
            }
        }
        env.apply(Action::Barrier)
    }

    /// Drop a resident page that no map can reach any more. The frame goes back when no
    /// other object page holds it.
    fn drop_page<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        i: usize,
    ) -> Ret<()> {
        let p = self.pages[i].take().expect("live page");
        if self.shares(p.pa) == 0 {
            env.apply(Action::FrameReleased { pa: p.pa })?;
            env.frames.free(self.owner, p.pa).map_err(Fail::Hw)?;
        }
        Ok(())
    }

    /// Free pages of `obj` nothing covers, and the object itself once unreferenced.
    fn gc<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        obj: u8,
    ) -> Ret<()> {
        let dead = self.objs[obj as usize].is_none_or(|o| o.refs == 0);
        for i in 0..MAX_PAGES {
            if let Some(p) = self.pages[i] {
                if p.obj == obj && (dead || !self.covered(obj, p.idx)) {
                    self.drop_page(env, i)?;
                }
            }
        }
        if dead {
            self.objs[obj as usize] = None;
        }
        Ok(())
    }

    fn unref<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        obj: u8,
    ) -> Ret<()> {
        self.obj(obj).refs -= 1;
        self.gc(env, obj)
    }

    /// Split the entry strictly containing `at`. The caller checked capacity.
    fn clip(&mut self, m: usize, at: u64) {
        let Some((i, e)) = self.entry_at(m, at) else {
            return;
        };
        if e.start == at {
            return;
        }
        let right = Entry {
            start: at,
            off: e.off + (at - e.start) / PAGE,
            ..e
        };
        let j = self.free_slot();
        self.ents[i] = Some(Entry { end: at, ..e });
        self.ents[j] = Some(right);
        self.obj(e.obj).refs += 1;
    }

    /// Entry slots a clip at `start` and `end` would need.
    fn clips_needed(&self, m: usize, start: u64, end: u64) -> usize {
        [start, end]
            .iter()
            .filter(|&&a| matches!(self.entry_at(m, a), Some((_, e)) if e.start != a))
            .count()
    }

    fn clip_range(&mut self, m: usize, start: u64, end: u64) -> Ret<()> {
        if self.clips_needed(m, start, end) > self.free_entries() {
            return kern(KERN_RESOURCE_SHORTAGE);
        }
        self.clip(m, start);
        self.clip(m, end);
        Ok(())
    }

    /// Remove `[start, end)` from map `m`: leaves first, then entries, then frames.
    fn remove_range<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        m: usize,
        start: u64,
        end: u64,
    ) -> Ret<()> {
        self.clip_range(m, start, end)?;
        let asid = self.mapst(m).asid;
        for i in 0..MAX_ENTRIES {
            let Some(e) = self.ents[i].filter(|e| e.map as usize == m) else {
                continue;
            };
            if e.start < start || e.end > end {
                continue;
            }
            for p in self
                .pages
                .iter()
                .flatten()
                .filter(|p| e.covers(p.obj, p.idx))
            {
                let va = e.va(p.idx);
                if env.leaf(asid, va).is_some() {
                    env.apply(Action::Unmap { asid, va })?;
                    env.apply(Action::InvalidateVa { asid, va })?;
                }
            }
            env.apply(Action::Barrier)?;
            self.ents[i] = None;
            self.unref(env, e.obj)?;
        }
        Ok(())
    }

    /// Lowest free `size` bytes at or above `hint` (then from the bottom), aligned to `align`.
    fn find_space(&self, m: usize, hint: u64, size: u64, align: u64) -> Option<u64> {
        let ms = self.maps[m].as_ref()?;
        let up = |x: u64| x.checked_add(align - 1).map(|v| v & !(align - 1));
        for from in [hint.max(ms.lo), ms.lo] {
            let mut c = up(from)?;
            loop {
                let end = c.checked_add(size)?;
                if end > ms.hi {
                    break;
                }
                match self.overlaps(m, c, end) {
                    None => return Some(c),
                    Some(e) => c = up(e.end)?,
                }
            }
        }
        None
    }

    /// Common path of `mach_vm_allocate` and `mach_vm_map`. All-or-nothing.
    #[allow(clippy::too_many_arguments)]
    fn enter<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        map: MapId,
        addr: u64,
        size: u64,
        mask: u64,
        flags: u32,
        src: Source,
        cur: u32,
        max: u32,
        inherit: u32,
    ) -> Ret<u64> {
        let (lo, hi) = {
            let ms = self.map(map)?;
            (ms.lo, ms.hi)
        };
        let m = map.0 as usize;
        if cur & !VM_PROT_ALL != 0 || max & !VM_PROT_ALL != 0 || cur & !max != 0 {
            return kern(KERN_INVALID_ARGUMENT);
        }
        if inherit > VM_INHERIT_NONE {
            return kern(KERN_INVALID_ARGUMENT);
        }
        check_wx(cur)?;
        let len = round(size)?;
        let start = if flags & VM_FLAGS_ANYWHERE != 0 {
            let align = mask
                .checked_add(1)
                .unwrap_or(0)
                .next_power_of_two()
                .max(PAGE);
            self.find_space(m, trunc(addr), len, align)
                .ok_or(Fail::Kern(KERN_NO_SPACE))?
        } else {
            let start = trunc(addr);
            let end = start
                .checked_add(len)
                .ok_or(Fail::Kern(KERN_INVALID_ADDRESS))?;
            if start < lo || end > hi {
                return kern(KERN_INVALID_ADDRESS);
            }
            start
        };
        let end = start + len;
        let overwrite = self.overlaps(m, start, end).is_some();
        if overwrite && flags & VM_FLAGS_OVERWRITE == 0 {
            return kern(KERN_NO_SPACE);
        }
        // Capacity first: an overwrite can clip twice before removing, then adds one.
        let need = 1 + if overwrite {
            self.clips_needed(m, start, end)
        } else {
            0
        };
        if self.free_entries() < need {
            return kern(KERN_RESOURCE_SHORTAGE);
        }
        if matches!(src, Source::Fresh { .. } | Source::Copy { .. })
            && self.objs.iter().all(|o| o.is_some())
        {
            return kern(KERN_RESOURCE_SHORTAGE);
        }
        let obj = match src {
            Source::Fresh { purgeable } => (self.new_obj(purgeable, len / PAGE)?, 0),
            Source::Share { obj, off } => (obj, off),
            Source::Copy { obj, off } => (self.cow_copy(env, obj, off, len / PAGE)?, 0),
        };
        // Hold the object across the overwrite, which may drop the last other reference.
        self.obj(obj.0).refs += 1;
        if overwrite {
            if let Err(e) = self.remove_range(env, m, start, end) {
                self.unref(env, obj.0)?;
                return Err(e);
            }
        }
        let j = self.free_slot();
        self.ents[j] = Some(Entry {
            map: m as u8,
            start,
            end,
            obj: obj.0,
            off: obj.1,
            prot: cur,
            max,
            inherit,
            tag: (flags >> 24) as u8,
        });
        Ok(start)
    }

    /// `mach_vm_allocate`: zero-fill memory, VM_PROT_DEFAULT / VM_PROT_ALL.
    pub fn allocate<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        addr: u64,
        size: u64,
        flags: u32,
    ) -> Ret<u64> {
        let mut env = env;
        self.map(map)?;
        check_flags(flags, VM_FLAGS_USER_ALLOCATE)?;
        if size == 0 {
            return Ok(0);
        }
        let purgeable = flags & VM_FLAGS_PURGABLE != 0;
        self.enter(
            &mut env,
            map,
            addr,
            size,
            0,
            flags,
            Source::Fresh { purgeable },
            VM_PROT_DEFAULT,
            VM_PROT_ALL,
            VM_INHERIT_DEFAULT,
        )
    }

    /// The verified allocation trap supplies the lifetime of the task owning this map.
    pub fn allocate_for_task<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        addr: u64,
        size: u64,
        flags: u32,
        task: TaskLifetime,
    ) -> Ret<u64> {
        let va = self.allocate(env, map, addr, size, flags)?;
        if size != 0 && flags & VM_FLAGS_PURGABLE != 0 {
            let (_, entry) = self.entry_at(map.0 as usize, va).expect("new mapping");
            self.obj(entry.obj).allocator = Some(task);
        }
        Ok(va)
    }

    /// `mach_vm_map`. `object` is a memory entry or `None` for anonymous memory; `offset`
    /// is in bytes into the entry.
    #[allow(clippy::too_many_arguments)]
    pub fn map_entry<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        addr: u64,
        size: u64,
        mask: u64,
        flags: u32,
        object: Option<EntryId>,
        offset: u64,
        copy: bool,
        cur: u32,
        max: u32,
        inherit: u32,
    ) -> Ret<u64> {
        let mut env = env;
        self.map(map)?;
        check_flags(flags, VM_FLAGS_USER_MAP)?;
        if size == 0 {
            return kern(KERN_INVALID_ARGUMENT);
        }
        let Some(h) = object else {
            let purgeable = flags & VM_FLAGS_PURGABLE != 0;
            return self.enter(
                &mut env,
                map,
                addr,
                size,
                mask,
                flags,
                Source::Fresh { purgeable },
                cur,
                max,
                inherit,
            );
        };
        let n = self.named_get(h)?;
        if flags & VM_FLAGS_PURGABLE != 0 {
            return kern(KERN_INVALID_ARGUMENT);
        }
        if (n.prot & max) != max || (n.prot & cur) != cur {
            return kern(KERN_INVALID_RIGHT);
        }
        if offset & (PAGE - 1) != 0 {
            return Err(Fail::Unsupported("vm_map_unaligned_offset"));
        }
        let first = offset / PAGE;
        let pages = round(size)? / PAGE;
        if first.checked_add(pages).is_none_or(|e| e > n.pages) {
            return kern(KERN_INVALID_ARGUMENT);
        }
        let (obj, off) = (n.obj, n.off + first);
        let src = if copy {
            Source::Copy { obj, off }
        } else {
            Source::Share { obj, off }
        };
        self.enter(
            &mut env, map, addr, size, mask, flags, src, cur, max, inherit,
        )
    }

    /// `mach_vm_deallocate`. Holes are fine; a zero size does nothing.
    pub fn deallocate<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        addr: u64,
        size: u64,
    ) -> Ret<()> {
        let mut env = env;
        let (lo, hi) = {
            let ms = self.map(map)?;
            (ms.lo, ms.hi)
        };
        if size == 0 {
            return Ok(());
        }
        let (start, end) = span(addr, size)?;
        let (start, end) = (start.max(lo), end.min(hi));
        if start >= end {
            return Ok(());
        }
        self.remove_range(&mut env, map.0 as usize, start, end)
    }

    /// `mach_vm_protect`. The range must be fully mapped.
    pub fn protect<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        addr: u64,
        size: u64,
        set_max: bool,
        new: u32,
    ) -> Ret<()> {
        let mut env = env;
        let hi = self.map(map)?.hi;
        let m = map.0 as usize;
        if new & VM_PROT_COPY != 0 {
            return Err(Fail::Unsupported("vm_prot_copy"));
        }
        if new & !VM_PROT_ALL != 0 {
            return Err(Fail::Unsupported("vm_prot_extra_bits"));
        }
        if size == 0 {
            return Ok(());
        }
        let (start, end) = span(addr, size)?;
        if start >= hi {
            return kern(KERN_INVALID_ADDRESS);
        }
        // Preflight: contiguous, and within every entry's maximum.
        let mut at = start;
        while at < end {
            let Some((_, e)) = self.entry_at(m, at) else {
                return kern(KERN_INVALID_ADDRESS);
            };
            if new & e.max != new {
                return kern(KERN_PROTECTION_FAILURE);
            }
            check_wx(if set_max { new & e.prot } else { new })?;
            at = e.end;
        }
        self.clip_range(m, start, end)?;
        let asid = self.mapst(m).asid;
        for i in 0..MAX_ENTRIES {
            let Some(mut e) = self.ents[i].filter(|e| e.map as usize == m) else {
                continue;
            };
            if e.start < start || e.end > end {
                continue;
            }
            if set_max {
                e.max = new;
                e.prot &= new;
            } else {
                e.prot = new;
            }
            self.ents[i] = Some(e);
            for idx in e.off..e.off + e.pages() {
                if self.page_of(e.obj, idx).is_some() {
                    self.sync_va(&mut env, asid, &e, e.va(idx))?;
                }
            }
        }
        Ok(())
    }

    /// Resident frame of `(obj, idx)`, zero-filled on first use. For a write, a frame shared
    /// copy-on-write is copied first and every old leaf of this page removed.
    fn resident<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        obj: u8,
        idx: u64,
        write: bool,
    ) -> Ret<u64> {
        let o = *self.obj(obj);
        if o.purgeable && o.state == VM_PURGABLE_EMPTY {
            // The reference's answer for touching purged memory is not pinned yet.
            return Err(Fail::Unsupported("vm_purged_touch"));
        }
        if let Some(i) = self.page_of(obj, idx) {
            let old = self.pages[i].expect("live").pa;
            if !write || self.shares(old) == 1 {
                return Ok(old);
            }
            let pa = env
                .frames
                .alloc(self.owner)
                .map_err(|_| Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
            let mut buf = [0u8; 256];
            let mut phys = Phys(env.mmu);
            let mut off = 0;
            while off < PAGE {
                let r = phys
                    .read(old + off, &mut buf)
                    .and_then(|_| phys.write(pa + off, &buf));
                if let Err(e) = r {
                    let _ = env.frames.free(self.owner, pa);
                    return Err(Fail::Hw(e));
                }
                off += buf.len() as u64;
            }
            self.unmap_all(env, obj, idx)?;
            self.pages[i] = Some(Resident { obj, idx, pa });
            return Ok(pa);
        }
        let i = self
            .pages
            .iter()
            .position(|p| p.is_none())
            .ok_or(Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
        let pa = env
            .frames
            .alloc(self.owner)
            .map_err(|_| Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
        if let Err(e) = Phys(env.mmu).zero(pa, PAGE) {
            let _ = env.frames.free(self.owner, pa);
            return Err(Fail::Hw(e));
        }
        self.pages[i] = Some(Resident { obj, idx, pa });
        Ok(pa)
    }

    /// Resolve a user fault at `va` in `map`, or say which exception it raises.
    pub fn fault<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        va: u64,
        access: Access,
    ) -> Ret<Fault> {
        let mut env = env;
        let asid = self.map(map)?.asid;
        let bad = |code| {
            Ok(Fault::Exception {
                exception: EXC_BAD_ACCESS,
                code,
                subcode: va,
            })
        };
        let Some((_, e)) = self.entry_at(map.0 as usize, va) else {
            return bad(KERN_INVALID_ADDRESS);
        };
        let ok = match access {
            Access::Read => e.prot & VM_PROT_ALL != 0,
            Access::Write => e.prot & VM_PROT_WRITE != 0,
            Access::Exec => e.prot & VM_PROT_EXECUTE != 0,
        };
        if !ok {
            return bad(KERN_PROTECTION_FAILURE);
        }
        let page = trunc(va);
        let pa = self.resident(&mut env, e.obj, e.idx(page), access == Access::Write)?;
        let perm = hw_perm(e.prot, self.shares(pa) > 1).expect("prot checked");
        match env.leaf(asid, page) {
            Some(d) if desc::oa(d) == pa => {
                if !prot_eq(d, perm) {
                    env.apply(Action::Protect {
                        asid,
                        va: page,
                        perm,
                    })?;
                }
                env.apply(Action::InvalidateVa { asid, va: page })?;
                env.apply(Action::Barrier)?;
            }
            Some(_) => {
                env.apply(Action::Unmap { asid, va: page })?;
                env.apply(Action::InvalidateVa { asid, va: page })?;
                env.apply(Action::Barrier)?;
                self.install(&mut env, asid, page, pa, perm)?;
            }
            None => self.install(&mut env, asid, page, pa, perm)?,
        }
        Ok(Fault::Resolved)
    }

    fn install<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &self,
        env: &mut Env<'_, M, A, F, T>,
        asid: Asid,
        va: u64,
        pa: u64,
        perm: Perm,
    ) -> Ret<()> {
        {
            let mut m = env.mmu.borrow_mut();
            let root = m.root(asid).map_err(Fail::Hw)?;
            let mut c = table::Created::default();
            table::ensure(&mut m.mem, env.tables, asid, root, va, &mut c)
                .map_err(|_| Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
        }
        env.apply(Action::Map { asid, va, pa, perm })?;
        env.apply(Action::Barrier)?;
        if perm.exec() {
            env.apply(Action::SyncInstructions {
                asid,
                va,
                len: PAGE,
            })?;
        }
        Ok(())
    }

    /// Kernel read of user memory with the map's permissions (copyin, `mach_vm_read*`).
    pub fn copy_in<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        va: u64,
        buf: &mut [u8],
    ) -> Ret<()> {
        let mut env = env;
        self.map(map)?;
        self.copy(
            &mut env,
            map,
            va,
            buf.len(),
            |mem, pa, at| mem.read(pa, &mut buf[at.0..at.1]),
            false,
        )
    }

    /// Kernel write of user memory with the map's permissions (copyout, `mach_vm_write`).
    pub fn copy_out<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        va: u64,
        data: &[u8],
    ) -> Ret<()> {
        let mut env = env;
        self.map(map)?;
        self.copy(
            &mut env,
            map,
            va,
            data.len(),
            |mem, pa, at| mem.write(pa, &data[at.0..at.1]),
            true,
        )
    }

    fn copy<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        map: MapId,
        va: u64,
        len: usize,
        mut f: impl FnMut(&mut Phys<'_, M, A>, u64, (usize, usize)) -> tirol_memory::Result<()>,
        write: bool,
    ) -> Ret<()> {
        let m = map.0 as usize;
        self.check_range(m, va, len as u64, write)?;
        let mut done = 0usize;
        while done < len {
            let a = va + done as u64;
            let (_, e) = self.entry_at(m, a).expect("checked");
            let pa = self.resident(env, e.obj, e.idx(trunc(a)), write)?;
            let n = ((PAGE - (a & (PAGE - 1))) as usize).min(len - done);
            f(&mut env.phys(), pa + (a & (PAGE - 1)), (done, done + n)).map_err(Fail::Hw)?;
            done += n;
        }
        Ok(())
    }

    /// Every byte of `[va, va+len)` is mapped with read (or write) permission.
    fn check_range(&self, m: usize, va: u64, len: u64, write: bool) -> Ret<()> {
        let end = va
            .checked_add(len)
            .ok_or(Fail::Kern(KERN_INVALID_ADDRESS))?;
        let need = if write { VM_PROT_WRITE } else { VM_PROT_READ };
        let mut at = trunc(va);
        while at < end {
            let Some((_, e)) = self.entry_at(m, at) else {
                return kern(KERN_INVALID_ADDRESS);
            };
            if e.prot & need == 0 {
                return kern(KERN_PROTECTION_FAILURE);
            }
            at = e.end;
        }
        Ok(())
    }

    /// `mach_vm_read`: a copy-on-write snapshot of `[addr, addr+size)` in `src`, placed
    /// anywhere in `dst`. Whole pages only, and the range must lie in one entry.
    pub fn read<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        src: MapId,
        addr: u64,
        size: u64,
        dst: MapId,
    ) -> Ret<u64> {
        let mut env = env;
        self.map(src)?;
        self.map(dst)?;
        let (obj, off) = self.snapshot_source(src, addr, size, VM_PROT_READ)?;
        self.enter(
            &mut env,
            dst,
            0,
            size,
            0,
            VM_FLAGS_ANYWHERE,
            Source::Copy { obj, off },
            VM_PROT_DEFAULT,
            VM_PROT_ALL,
            VM_INHERIT_DEFAULT,
        )
    }

    fn snapshot_source(&self, map: MapId, addr: u64, size: u64, need: u32) -> Ret<(u8, u64)> {
        let (start, end) = span(addr, size)?;
        if start != addr || size == 0 {
            return Err(Fail::Unsupported("vm_read_unaligned"));
        }
        let Some((_, e)) = self.entry_at(map.0 as usize, start) else {
            return kern(KERN_INVALID_ADDRESS);
        };
        if end > e.end {
            return Err(Fail::Unsupported("vm_range_spans_entries"));
        }
        if e.prot & need != need {
            return kern(KERN_PROTECTION_FAILURE);
        }
        Ok((e.obj, e.idx(start)))
    }

    /// `mach_vm_read_overwrite`, `mach_vm_write` and `mach_vm_copy`: byte copy from one map
    /// range to another with both maps' permissions checked.
    #[allow(clippy::too_many_arguments)]
    pub fn copy_between<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        src: MapId,
        src_addr: u64,
        size: u64,
        dst: MapId,
        dst_addr: u64,
    ) -> Ret<()> {
        let mut env = env;
        self.map(src)?;
        self.map(dst)?;
        // Permission preflight on both sides before any byte moves.
        self.check_range(src.0 as usize, src_addr, size, false)?;
        self.check_range(dst.0 as usize, dst_addr, size, true)?;
        let mut buf = [0u8; 256];
        let mut done = 0u64;
        while done < size {
            let n = (size - done).min(buf.len() as u64) as usize;
            let b = &mut buf[..n];
            self.copy(
                &mut env,
                src,
                src_addr + done,
                n,
                |mem, pa, at| mem.read(pa, &mut b[at.0..at.1]),
                false,
            )?;
            let b = &buf[..n];
            self.copy(
                &mut env,
                dst,
                dst_addr + done,
                n,
                |mem, pa, at| mem.write(pa, &b[at.0..at.1]),
                true,
            )?;
            done += n as u64;
        }
        Ok(())
    }

    /// `mach_vm_region` (basic 64 / extended): the first entry ending above `addr`.
    pub fn region(&self, map: MapId, addr: u64) -> Ret<Region> {
        self.map(map)?;
        let e = self
            .ents(map.0 as usize)
            .filter(|e| e.end > addr)
            .min_by_key(|e| e.start)
            .ok_or(Fail::Kern(KERN_INVALID_ADDRESS))?;
        let mut resident = 0u32;
        let mut cow = false;
        for p in self
            .pages
            .iter()
            .flatten()
            .filter(|p| e.covers(p.obj, p.idx))
        {
            resident += 1;
            cow |= self.shares(p.pa) > 1;
        }
        let sharers = self.sharers(e.obj);
        let share_mode = if sharers > 1 {
            SM_SHARED
        } else if cow {
            SM_COW
        } else if resident == 0 {
            SM_EMPTY
        } else {
            SM_PRIVATE
        };
        Ok(Region {
            start: e.start,
            size: e.end - e.start,
            protection: e.prot,
            max_protection: e.max,
            inheritance: e.inherit,
            shared: share_mode == SM_SHARED,
            offset: e.off * PAGE,
            user_tag: e.tag,
            pages_resident: resident,
            ref_count: sharers,
            share_mode,
        })
    }

    /// `mach_vm_purgable_control`. Returns the state word to copy out.
    pub fn purgable_control<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        addr: u64,
        control: u32,
        state: u32,
    ) -> Ret<u32> {
        let mut env = env;
        self.map(map)?;
        match control {
            VM_PURGABLE_PURGE_ALL => {
                for o in 0..MAX_OBJECTS {
                    if matches!(self.objs[o], Some(x) if x.purgeable && x.state == VM_PURGABLE_VOLATILE)
                    {
                        self.purge(&mut env, o as u8)?;
                    }
                }
                return Ok(state);
            }
            VM_PURGABLE_SET_STATE | VM_PURGABLE_GET_STATE => {}
            _ => return kern(KERN_INVALID_ARGUMENT),
        }
        let Some((_, e)) = self.entry_at(map.0 as usize, addr) else {
            return kern(KERN_INVALID_ADDRESS);
        };
        let o = *self.obj(e.obj);
        if !o.purgeable {
            return kern(KERN_INVALID_ARGUMENT);
        }
        if control == VM_PURGABLE_GET_STATE {
            return Ok(o.state);
        }
        let new = state & VM_PURGABLE_STATE_MASK;
        if new == VM_PURGABLE_DENY {
            return kern(KERN_INVALID_ARGUMENT);
        }
        if new == VM_PURGABLE_EMPTY {
            self.purge(&mut env, e.obj)?;
        } else {
            self.obj(e.obj).state = new;
        }
        Ok(o.state)
    }

    fn purge<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: &mut Env<'_, M, A, F, T>,
        obj: u8,
    ) -> Ret<()> {
        for i in 0..MAX_PAGES {
            if let Some(p) = self.pages[i] {
                if p.obj == obj {
                    self.unmap_all(env, obj, p.idx)?;
                    self.drop_page(env, i)?;
                }
            }
        }
        self.obj(obj).state = VM_PURGABLE_EMPTY;
        Ok(())
    }

    /// `mach_make_memory_entry_64`. Returns the entry and its (rounded) size.
    pub fn make_memory_entry<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        map: MapId,
        size: u64,
        offset: u64,
        permission: u32,
    ) -> Ret<(EntryId, u64)> {
        let mut env = env;
        self.map(map)?;
        let prot = permission & MAP_MEM_PROT_MASK;
        if prot & !VM_PROT_ALL != 0 {
            return Err(Fail::Unsupported("vm_entry_prot_bits"));
        }
        check_wx(prot)?;
        let flags = permission & MAP_MEM_FLAGS_MASK;
        for (bits, what) in [
            (MAP_MEM_NAMED_REUSE, "vm_entry_named_reuse"),
            (
                MAP_MEM_USE_DATA_ADDR | MAP_MEM_4K_DATA_ADDR,
                "vm_entry_data_addr",
            ),
        ] {
            if flags & bits != 0 {
                return Err(Fail::Unsupported(what));
            }
        }
        if flags & !(MAP_MEM_NAMED_CREATE | MAP_MEM_PURGABLE | MAP_MEM_VM_COPY | MAP_MEM_VM_SHARE)
            != 0
        {
            return Err(Fail::Unsupported("vm_entry_flags"));
        }
        let slot = self
            .named
            .iter()
            .position(|n| n.is_none())
            .ok_or(Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
        let (obj, off, pages) = if flags & MAP_MEM_NAMED_CREATE != 0 {
            let pages = round(size)? / PAGE;
            if pages == 0 {
                return kern(KERN_INVALID_ARGUMENT);
            }
            (
                self.new_obj(flags & MAP_MEM_PURGABLE != 0, pages)?,
                0,
                pages,
            )
        } else {
            if flags & MAP_MEM_PURGABLE != 0 {
                return kern(KERN_INVALID_ARGUMENT);
            }
            let (start, end) = span(offset, size)?;
            if start == end {
                return kern(KERN_INVALID_ARGUMENT);
            }
            let Some((_, e)) = self.entry_at(map.0 as usize, start) else {
                return kern(KERN_INVALID_ADDRESS);
            };
            if end > e.end {
                return Err(Fail::Unsupported("vm_range_spans_entries"));
            }
            if prot & e.prot != prot {
                return kern(KERN_PROTECTION_FAILURE);
            }
            let pages = (end - start) / PAGE;
            if flags & MAP_MEM_VM_COPY != 0 {
                (
                    self.cow_copy(&mut env, e.obj, e.idx(start), pages)?,
                    0,
                    pages,
                )
            } else {
                (e.obj, e.idx(start), pages)
            }
        };
        self.obj(obj).refs += 1;
        self.named[slot] = Some(Named {
            port: None,
            obj,
            off,
            pages,
            prot,
        });
        Ok((EntryId(slot as u8), pages * PAGE))
    }

    fn named_get(&self, h: EntryId) -> Ret<&Named> {
        self.named
            .get(h.0 as usize)
            .and_then(Option::as_ref)
            .ok_or(Fail::Kern(KERN_INVALID_ARGUMENT))
    }

    /// Transfer one kernel-owned entry to a send right. On failure the caller
    /// still owns the entry and may retry or release it.
    pub fn publish_entry(&mut self, ipc: &mut Ipc, task: TaskId, h: EntryId) -> Ret<u32> {
        let entry = self
            .named
            .get_mut(h.0 as usize)
            .and_then(Option::as_mut)
            .ok_or(Fail::Kern(KERN_INVALID_ARGUMENT))?;
        if entry.port.is_some() {
            return kern(KERN_INVALID_RIGHT);
        }
        let (port, name) = ipc
            .new_memory_entry_port(task)
            .ok_or(Fail::Kern(KERN_RESOURCE_SHORTAGE))?;
        entry.port = Some(port);
        Ok(name)
    }

    /// Resolve a task-local send right for immediate kernel use. Never accept
    /// a raw EntryId from userspace or cache it across IPC changes.
    pub fn entry_for_port(&self, ipc: &Ipc, task: TaskId, name: u32) -> Ret<EntryId> {
        self.named
            .iter()
            .position(|slot| {
                slot.as_ref()
                    .and_then(|e| e.port.as_ref())
                    .is_some_and(|port| ipc.names_memory_entry(task, name, port))
            })
            .map(|i| EntryId(i as u8))
            .ok_or(Fail::Kern(KERN_INVALID_RIGHT))
    }

    /// Attribute a whole purgeable object to its allocating task. A received
    /// entry right alone never authorizes changing another task's ledger.
    pub fn claim_entry(
        &mut self,
        ipc: &Ipc,
        caller: TaskId,
        name: u32,
        owner: u32,
        tag: i32,
        flags: u32,
    ) -> Ret<()> {
        let target = ipc
            .task_of_name(caller, owner)
            .or_else(|| ipc.identity_target(caller, owner))
            .ok_or(Fail::Kern(KERN_INVALID_RIGHT))?;
        if target != caller || tag == VM_LEDGER_TAG_NETWORK {
            return kern(KERN_NO_ACCESS);
        }
        if flags != 0
            || !matches!(
                tag,
                VM_LEDGER_TAG_DEFAULT
                    | VM_LEDGER_TAG_MEDIA
                    | VM_LEDGER_TAG_GRAPHICS
                    | VM_LEDGER_TAG_NEURAL
            )
        {
            return kern(KERN_INVALID_ARGUMENT);
        }
        let who = ipc
            .task_lifetime(caller)
            .ok_or(Fail::Kern(KERN_INVALID_RIGHT))?;
        let h = self.entry_for_port(ipc, caller, name)?;
        let n = self.named_get(h)?;
        let (id, off, pages) = (n.obj, n.off, n.pages);
        let obj = self.obj(id);
        if !obj.purgeable || off != 0 || pages != obj.pages {
            return kern(KERN_INVALID_ARGUMENT);
        }
        if obj.allocator != Some(who) {
            return kern(KERN_NO_ACCESS);
        }
        obj.ledger_tag = Some(tag);
        Ok(())
    }

    /// Derive balances from the bounded live object and page tables. Page
    /// faults, purge, COW and final release use those same authoritative tables.
    pub fn ledger(&self, ipc: &Ipc, task: TaskId, tag: i32) -> Ret<Ledger> {
        let who = ipc
            .task_lifetime(task)
            .ok_or(Fail::Kern(KERN_INVALID_ARGUMENT))?;
        let mut ledger = Ledger::default();
        let charged = |obj: &Object| obj.allocator == Some(who) && obj.ledger_tag == Some(tag);
        ledger.objects = self.objs.iter().flatten().filter(|o| charged(o)).count();
        for page in self.pages.iter().flatten() {
            if let Some(obj) = self.objs[page.obj as usize].filter(charged) {
                if obj.state == VM_PURGABLE_VOLATILE {
                    ledger.volatile_bytes += PAGE;
                } else {
                    ledger.nonvolatile_bytes += PAGE;
                }
            }
        }
        Ok(ledger)
    }

    /// Complete one IPC operation before returning its result, even for a
    /// failed receive that consumed a message or a task that just exited.
    pub fn ipc_update<M: Memory, A: Arch, F: FrameSource, T: FrameSource, R>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        ipc: &mut Ipc,
        update: impl FnOnce(&mut Ipc) -> R,
    ) -> Ret<R> {
        let result = update(ipc);
        self.reap_entry_ports(env, ipc)?;
        Ok(result)
    }

    /// Run after an IPC operation can drop rights, including task destruction
    /// and failed receives. Inspect committed counts only, never copyin/out
    /// intermediate states. Outstanding mappings own independent references.
    pub fn reap_entry_ports<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        mut env: Env<'_, M, A, F, T>,
        ipc: &mut Ipc,
    ) -> Ret<usize> {
        let mut count = 0;
        for slot in 0..MAX_NAMED {
            let Some(entry) = self.named[slot].as_mut() else {
                continue;
            };
            let Some(port) = entry.port.take() else {
                continue;
            };
            if let Err(port) = ipc.retire_memory_entry(port) {
                entry.port = Some(port);
                continue;
            }
            let obj = entry.obj;
            self.named[slot] = None;
            self.unref(&mut env, obj)?;
            count += 1;
        }
        Ok(count)
    }

    /// Drop an unpublished entry. Published entries follow IPC send rights.
    pub fn entry_release<M: Memory, A: Arch, F: FrameSource, T: FrameSource>(
        &mut self,
        env: Env<'_, M, A, F, T>,
        h: EntryId,
    ) -> Ret<()> {
        let mut env = env;
        let n = self.named_get(h)?;
        if n.port.is_some() {
            return kern(KERN_INVALID_RIGHT);
        }
        let obj = n.obj;
        self.named[h.0 as usize] = None;
        self.unref(&mut env, obj)
    }
}
