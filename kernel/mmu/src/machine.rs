//! Hardware side of A06: applies `Action`s to real tables, owns TLB and cache
//! maintenance, and keeps the kernel's linear alias of every user-executable
//! frame read-only.
//!
//! A06 hands `HwSink` and `PhysMem` to the same call as two `&mut` values, so
//! both adapters share one `Machine` through a `RefCell` (one vCPU, no
//! interrupts; a borrow never spans another adapter call).
use crate::desc::{self, Prot, KOFF, PAGE};
use crate::table::{self, Created, Memory, Walk};
use core::cell::RefCell;
use tirol_memory::{Action, AddressSpace, Asid, Error, FrameSource, HwSink, Perm, PhysMem, Result};

/// TLB, cache and translation-base operations. The guest issues real
/// instructions; host tests record the calls.
pub trait Arch {
    /// Stage-1 EL1&0 entries (and cached walks) for `va` in `asid`.
    fn tlbi_va(&mut self, asid: Asid, va: u64);
    /// A global kernel VA, all ASIDs.
    fn tlbi_kva(&mut self, va: u64);
    fn tlbi_asid(&mut self, asid: Asid);
    /// Complete prior maintenance and table writes, then synchronize context.
    fn barrier(&mut self);
    /// Clean data to the point of unification and invalidate instruction caches
    /// for `[kva, kva+len)`, then synchronize context.
    fn sync_icache(&mut self, kva: u64, len: u64);
    fn set_ttbr0(&mut self, value: u64);
}

pub const MAX_SPACES: usize = 4;
pub const MAX_EXEC: usize = 32;
/// Tables one map call may create.
pub const MAX_CREATED: usize = 8;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub tlbi_va: u32,
    pub tlbi_kva: u32,
    pub tlbi_asid: u32,
    pub syncs: u32,
    pub alias_flips: u32,
}

pub struct Machine<M, A> {
    pub mem: M,
    pub arch: A,
    pub kroot: u64,
    /// TTBR0 root with no entries, used while no user space is active.
    pub empty_root: u64,
    spaces: [(Asid, u64); MAX_SPACES],
    exec: [u64; MAX_EXEC],
    active: Asid,
    /// First failure seen while applying an action; checked after every call.
    pub error: Option<Error>,
    pub counts: Counts,
}

fn user_prot(p: Perm) -> Prot {
    if !p.read() {
        // No EL0 access at all: a privileged read-only, never-executable leaf.
        return Prot::K_R;
    }
    Prot {
        user: true,
        write: p.write(),
        exec: p.exec(),
        device: false,
    }
}

impl<M: Memory, A: Arch> Machine<M, A> {
    pub fn new(mem: M, arch: A, kroot: u64, empty_root: u64) -> Self {
        Machine {
            mem,
            arch,
            kroot,
            empty_root,
            spaces: [(0, 0); MAX_SPACES],
            exec: [0; MAX_EXEC],
            active: 0,
            error: None,
            counts: Counts::default(),
        }
    }

    pub fn root(&self, asid: Asid) -> Result<u64> {
        self.spaces
            .iter()
            .find(|s| s.0 == asid && asid != 0)
            .map(|s| s.1)
            .ok_or(Error::Range)
    }

    /// Roots of every live user space (for the alias check).
    pub fn roots(&self, out: &mut [u64; MAX_SPACES]) -> usize {
        let mut n = 0;
        for s in self.spaces.iter().filter(|s| s.0 != 0) {
            out[n] = s.1;
            n += 1;
        }
        n
    }

    pub fn exec_frames(&self) -> usize {
        self.exec.iter().filter(|&&p| p != 0).count()
    }

    pub fn active(&self) -> Asid {
        self.active
    }

    /// Allocate the level-1 table of a new user space from `tables`.
    pub fn create(&mut self, tables: &mut impl FrameSource, asid: Asid) -> Result<u64> {
        if asid == 0 || self.root(asid).is_ok() {
            return Err(Error::Protection);
        }
        let i = self
            .spaces
            .iter()
            .position(|s| s.0 == 0)
            .ok_or(Error::OutOfMemory)?;
        let root = table::new_table(&mut self.mem, tables, asid)?;
        self.spaces[i] = (asid, root);
        Ok(root)
    }

    pub fn activate(&mut self, asid: Asid) -> Result<()> {
        let root = self.root(asid)?;
        self.arch.set_ttbr0(root | (u64::from(asid) << 48));
        self.active = asid;
        Ok(())
    }

    pub fn deactivate(&mut self) {
        self.arch.set_ttbr0(self.empty_root);
        self.active = 0;
    }

    fn set_alias(&mut self, pa: u64, prot: Prot) -> Result<()> {
        let kva = pa.checked_add(KOFF).ok_or(Error::Range)?;
        table::replace(&mut self.mem, self.kroot, kva, desc::page(pa, prot, true)?)?;
        self.arch.tlbi_kva(kva);
        self.arch.barrier();
        self.counts.tlbi_kva += 1;
        self.counts.alias_flips += 1;
        Ok(())
    }

    fn is_exec(&self, pa: u64) -> bool {
        pa != 0 && self.exec.contains(&pa)
    }

    /// Make the kernel alias of a frame about to become user-executable read-only.
    fn alias_ro(&mut self, pa: u64) -> Result<()> {
        if cfg!(feature = "keep-alias") || self.is_exec(pa) {
            return Ok(());
        }
        let i = self
            .exec
            .iter()
            .position(|&p| p == 0)
            .ok_or(Error::OutOfMemory)?;
        self.set_alias(pa, Prot::K_R)?;
        self.exec[i] = pa;
        Ok(())
    }

    /// Kernel access check through the linear map, as the MMU would apply it.
    fn kernel_can(&self, pa: u64, len: u64, write: bool) -> Result<()> {
        if len == 0 {
            return Ok(());
        }
        let end = pa.checked_add(len).ok_or(Error::Range)?;
        let mut page = pa & !(PAGE - 1);
        while page < end {
            match table::walk(&self.mem, self.kroot, page.wrapping_add(KOFF)) {
                Walk::Page { desc: d, .. } if !write || desc::access(d).el1_w => {}
                Walk::Page { .. } => return Err(Error::Protection),
                _ => return Err(Error::Range),
            }
            page += PAGE;
        }
        Ok(())
    }

    /// Kernel write through the linear map. A user-executable frame's alias is
    /// made writable for the copy only and read-only again before returning.
    /// No EL0 code runs in between (single vCPU, called from EL1).
    fn kwrite(&mut self, pa: u64, data: Option<&[u8]>, len: u64) -> Result<()> {
        let end = pa.checked_add(len).ok_or(Error::Range)?;
        let mut flipped = [0u64; 4];
        let mut nf = 0;
        let mut page = pa & !(PAGE - 1);
        while page < end {
            if self.is_exec(page) {
                if nf == flipped.len() {
                    return Err(Error::Range);
                }
                flipped[nf] = page;
                nf += 1;
            }
            page += PAGE;
        }
        for &p in &flipped[..nf] {
            self.set_alias(p, Prot::K_RW)?;
        }
        let r = self.kernel_can(pa, len, true).and_then(|_| match data {
            Some(d) => self.mem.write(pa, d),
            None => self.mem.zero(pa, len),
        });
        for &p in &flipped[..nf] {
            self.set_alias(p, Prot::K_R)?;
        }
        r
    }

    /// Apply one A06 action.
    pub fn apply(&mut self, a: Action) -> Result<()> {
        match a {
            Action::Map { asid, va, pa, perm } => {
                let root = self.root(asid)?;
                if perm.exec() {
                    self.alias_ro(pa)?;
                }
                table::install(
                    &mut self.mem,
                    root,
                    va,
                    desc::page(pa, user_prot(perm), false)?,
                )
            }
            Action::Protect { asid, va, perm } => {
                let root = self.root(asid)?;
                let pa = match table::walk(&self.mem, root, va) {
                    Walk::Page { desc: d, .. } => desc::oa(d),
                    _ => return Err(Error::Range),
                };
                if perm.exec() {
                    self.alias_ro(pa)?;
                }
                table::replace(
                    &mut self.mem,
                    root,
                    va,
                    desc::page(pa, user_prot(perm), false)?,
                )
                .map(|_| ())
            }
            Action::Unmap { asid, va } => {
                let root = self.root(asid)?;
                table::clear(&mut self.mem, root, va).map(|_| ())
            }
            Action::InvalidateVa { asid, va } => {
                if !cfg!(feature = "skip-tlbi") {
                    self.arch.tlbi_va(asid, va);
                    self.counts.tlbi_va += 1;
                }
                Ok(())
            }
            Action::InvalidateAsid { asid } => {
                self.arch.tlbi_asid(asid);
                self.counts.tlbi_asid += 1;
                Ok(())
            }
            Action::SyncInstructions { asid, va, len } => {
                let root = self.root(asid)?;
                let end = va.checked_add(len).ok_or(Error::Range)?;
                let mut page = va & !(PAGE - 1);
                while page < end {
                    match table::walk(&self.mem, root, page) {
                        Walk::Page { desc: d, .. } => {
                            self.arch.sync_icache(desc::oa(d) + KOFF, PAGE);
                            self.counts.syncs += 1;
                        }
                        _ => return Err(Error::Range),
                    }
                    page += PAGE;
                }
                Ok(())
            }
            Action::Barrier => {
                self.arch.barrier();
                Ok(())
            }
            Action::FrameReleased { pa } => {
                if let Some(i) = self.exec.iter().position(|&p| p == pa && p != 0) {
                    self.set_alias(pa, Prot::K_RW)?;
                    self.exec[i] = 0;
                }
                Ok(())
            }
        }
    }

    /// Unlink the tables in `c` (deepest first), invalidate cached walks, then
    /// free them.
    fn undo(&mut self, tables: &mut impl FrameSource, asid: Asid, root: u64, c: &[(u64, u64)]) {
        for &(va, t) in c.iter().rev() {
            unlink_one(&mut self.mem, root, va, t);
            self.arch.tlbi_va(asid, va);
        }
        self.arch.barrier();
        for &(_, t) in c.iter().rev() {
            let r = tables.free(asid, t);
            debug_assert!(r.is_ok());
        }
    }

    fn take_error(&mut self) -> Result<()> {
        match self.error.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

fn unlink_one(m: &mut impl Memory, root: u64, va: u64, t: u64) {
    let mut table = root;
    for level in 1..=2usize {
        let at = table + desc::index(va, level) as u64 * 8;
        let d = m.load(at);
        if !desc::is_table_or_page(d) {
            return;
        }
        if desc::oa(d) == t {
            m.store(at, 0);
            return;
        }
        table = desc::oa(d);
    }
}

/// `HwSink` adapter. An action that cannot be applied leaves a sticky error.
pub struct Hw<'a, M, A>(pub &'a RefCell<Machine<M, A>>);
/// `PhysMem` adapter: kernel access through the linear map, permission-checked.
pub struct Phys<'a, M, A>(pub &'a RefCell<Machine<M, A>>);

impl<M: Memory, A: Arch> HwSink for Hw<'_, M, A> {
    fn push(&mut self, a: Action) {
        let mut m = self.0.borrow_mut();
        if let Err(e) = m.apply(a) {
            m.error.get_or_insert(e);
        }
    }
}

impl<M: Memory, A: Arch> PhysMem for Phys<'_, M, A> {
    fn zero(&mut self, pa: u64, len: u64) -> Result<()> {
        self.0.borrow_mut().kwrite(pa, None, len)
    }
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()> {
        let m = self.0.borrow();
        m.kernel_can(pa, buf.len() as u64, false)?;
        m.mem.read(pa, buf)
    }
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()> {
        self.0
            .borrow_mut()
            .kwrite(pa, Some(data), data.len() as u64)
    }
}

/// Operations that pair an A06 `AddressSpace` with this machine's tables.
pub struct Mmu;

impl Mmu {
    /// A06 `map_zeroed` plus the tables it needs. All-or-nothing: on any
    /// failure every data frame and every table created here is returned.
    #[allow(clippy::too_many_arguments)]
    pub fn map_zeroed<const P: usize, M: Memory, A: Arch>(
        cell: &RefCell<Machine<M, A>>,
        space: &mut AddressSpace<P>,
        frames: &mut impl FrameSource,
        tables: &mut impl FrameSource,
        va: u64,
        len: u64,
        perm: Perm,
        max: Perm,
    ) -> Result<()> {
        let asid = space.asid();
        let root = cell.borrow().root(asid)?;
        let end = va.checked_add(len).ok_or(Error::Range)?;
        if len == 0 || (va | len) & (PAGE - 1) != 0 || end > 1 << desc::VA_BITS {
            return Err(Error::Range);
        }
        let mut created = [(0u64, 0u64); MAX_CREATED];
        let mut n = 0;
        let mut page = va;
        let mut failure = None;
        while page < end {
            let mut c = Created::default();
            let r = {
                let mut m = cell.borrow_mut();
                table::ensure(&mut m.mem, tables, asid, root, page, &mut c)
            };
            if let Err(e) = r {
                failure = Some(e);
                break;
            }
            if n + c.n > MAX_CREATED {
                cell.borrow_mut()
                    .undo(tables, asid, root, &pair(page, &c)[..c.n]);
                failure = Some(Error::Range);
                break;
            }
            for &t in &c.tables[..c.n] {
                created[n] = (page, t);
                n += 1;
            }
            page += PAGE;
        }
        if failure.is_none() {
            let r = space.map_zeroed(frames, &mut Phys(cell), &mut Hw(cell), va, len, perm, max);
            let sticky = cell.borrow_mut().take_error();
            match (r, sticky) {
                (Ok(()), Ok(())) => return Ok(()),
                // A06 emitted nothing, so no leaf exists under the new tables.
                (Err(e), Ok(())) => failure = Some(e),
                // Leaves may be partially installed: not recoverable here.
                (_, Err(e)) => return Err(e),
            }
        }
        cell.borrow_mut().undo(tables, asid, root, &created[..n]);
        Err(failure.unwrap_or(Error::Range))
    }

    pub fn protect<const P: usize, M: Memory, A: Arch>(
        cell: &RefCell<Machine<M, A>>,
        space: &mut AddressSpace<P>,
        va: u64,
        len: u64,
        perm: Perm,
    ) -> Result<()> {
        let r = space.protect(&mut Hw(cell), va, len, perm);
        cell.borrow_mut().take_error()?;
        r
    }

    pub fn unmap<const P: usize, M: Memory, A: Arch>(
        cell: &RefCell<Machine<M, A>>,
        space: &mut AddressSpace<P>,
        frames: &mut impl FrameSource,
        va: u64,
        len: u64,
    ) -> Result<()> {
        let r = space.unmap(frames, &mut Hw(cell), va, len);
        cell.borrow_mut().take_error()?;
        r
    }

    pub fn kernel_write<const P: usize, M: Memory, A: Arch>(
        cell: &RefCell<Machine<M, A>>,
        space: &AddressSpace<P>,
        va: u64,
        data: &[u8],
    ) -> Result<()> {
        let r = space.kernel_write(&mut Phys(cell), &mut Hw(cell), va, data);
        cell.borrow_mut().take_error()?;
        r
    }

    /// Tear down: leave the space if active, let A06 unmap, invalidate the ASID
    /// and release frames, then free every table and the root.
    pub fn destroy<const P: usize, M: Memory, A: Arch>(
        cell: &RefCell<Machine<M, A>>,
        space: AddressSpace<P>,
        frames: &mut impl FrameSource,
        tables: &mut impl FrameSource,
    ) -> Result<()> {
        let asid = space.asid();
        let root = cell.borrow().root(asid)?;
        if cell.borrow().active == asid {
            cell.borrow_mut().deactivate();
        }
        let r = space.destroy(frames, &mut Hw(cell));
        cell.borrow_mut().take_error()?;
        r?;
        let mut m = cell.borrow_mut();
        // InvalidateAsid and its barrier were applied by destroy above.
        table::free_tree(&mut m.mem, tables, asid, root)?;
        tables.free(asid, root)?;
        if let Some(s) = m.spaces.iter_mut().find(|s| s.0 == asid) {
            *s = (0, 0);
        }
        Ok(())
    }
}

fn pair(va: u64, c: &Created) -> [(u64, u64); 2] {
    [(va, c.tables[0]), (va, c.tables[1])]
}
