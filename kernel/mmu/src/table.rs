//! Software walker and editor for the three-level 16 KiB tables.
//!
//! Table frames come from any A06 `FrameSource`; the caller names the owner.
//! Nothing here issues TLB maintenance: callers order invalidation before a
//! table frame is reused (see `Machine`).
use crate::desc::{self, ENTRIES};
use tirol_memory::{Asid, Error, FrameSource, Result};

/// Access to table frames and other RAM by physical address.
pub trait Memory {
    fn load(&self, pa: u64) -> u64;
    fn store(&mut self, pa: u64, value: u64);
    fn read(&self, pa: u64, buf: &mut [u8]) -> Result<()>;
    fn write(&mut self, pa: u64, data: &[u8]) -> Result<()>;
    fn zero(&mut self, pa: u64, len: u64) -> Result<()>;
}

fn slot(table: u64, i: usize) -> u64 {
    table + (i as u64) * 8
}

/// Result of a software walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walk {
    /// Level-3 page: its descriptor and the output address of `va`.
    Page { desc: u64, pa: u64 },
    /// Translation fault at this level (1..=3): invalid entry.
    Missing(u8),
    /// A block or reserved encoding this crate never writes.
    Bad(u8),
}

pub fn walk(m: &impl Memory, root: u64, va: u64) -> Walk {
    let mut table = root;
    for level in 1..=3usize {
        let d = m.load(slot(table, desc::index(va, level)));
        if !desc::is_valid(d) {
            return Walk::Missing(level as u8);
        }
        if !desc::is_table_or_page(d) {
            return Walk::Bad(level as u8);
        }
        if level == 3 {
            return Walk::Page {
                desc: d,
                pa: desc::oa(d) | (va & (desc::PAGE - 1)),
            };
        }
        table = desc::oa(d);
    }
    unreachable!()
}

/// Tables created by one `ensure` call, for rollback.
#[derive(Debug, Default, Clone, Copy)]
pub struct Created {
    pub tables: [u64; 2],
    pub n: usize,
}

pub fn zero_table(m: &mut impl Memory, pa: u64) {
    for i in 0..ENTRIES {
        m.store(slot(pa, i), 0);
    }
}

/// Allocate, zero and return a new table frame owned by `owner`.
pub fn new_table(m: &mut impl Memory, f: &mut impl FrameSource, owner: Asid) -> Result<u64> {
    let pa = f.alloc(owner)?;
    zero_table(m, pa);
    Ok(pa)
}

/// Make sure the level-1 and level-2 entries for `va` point at tables and return
/// the level-3 table. New tables are appended to `created`.
///
/// Every missing table is allocated and zeroed first; the chain is linked
/// bottom-up and the topmost new entry is stored last. On failure nothing was
/// ever linked, so no walker or walk cache can have seen the freed frames and
/// no TLB maintenance is needed to return them.
pub fn ensure(
    m: &mut impl Memory,
    f: &mut impl FrameSource,
    owner: Asid,
    root: u64,
    va: u64,
    created: &mut Created,
) -> Result<u64> {
    // Find the deepest existing table on the path.
    let mut table = root;
    let mut level = 1usize;
    while level <= 2 {
        let d = m.load(slot(table, desc::index(va, level)));
        if !desc::is_valid(d) {
            break;
        }
        if !desc::is_table_or_page(d) {
            return Err(Error::Unsupported);
        }
        table = desc::oa(d);
        level += 1;
    }
    if level > 2 {
        return Ok(table);
    }
    // Allocate levels `level..=2` unlinked.
    let mut fresh = [0u64; 2];
    let need = 3 - level;
    for i in 0..need {
        match new_table(m, f, owner) {
            Ok(pa) => fresh[i] = pa,
            Err(e) => {
                for &t in fresh[..i].iter().rev() {
                    let r = f.free(owner, t);
                    debug_assert!(r.is_ok());
                }
                return Err(e);
            }
        }
    }
    // Link the unreachable part first, then publish it with one store.
    for i in (1..need).rev() {
        m.store(
            slot(fresh[i - 1], desc::index(va, level + i)),
            desc::table(fresh[i])?,
        );
    }
    m.store(slot(table, desc::index(va, level)), desc::table(fresh[0])?);
    for &t in &fresh[..need] {
        created.tables[created.n] = t;
        created.n += 1;
    }
    Ok(fresh[need - 1])
}

/// Address of the level-3 slot for `va`, if its tables exist.
pub fn leaf_slot(m: &impl Memory, root: u64, va: u64) -> Option<u64> {
    let mut table = root;
    for level in 1..=2usize {
        let d = m.load(slot(table, desc::index(va, level)));
        if !desc::is_table_or_page(d) {
            return None;
        }
        table = desc::oa(d);
    }
    Some(slot(table, desc::index(va, 3)))
}

/// Install a page at `va`. The slot must exist and be invalid (no silent remap).
pub fn install(m: &mut impl Memory, root: u64, va: u64, d: u64) -> Result<()> {
    let at = leaf_slot(m, root, va).ok_or(Error::Range)?;
    if desc::is_valid(m.load(at)) {
        return Err(Error::Protection);
    }
    m.store(at, d);
    Ok(())
}

/// Replace a valid page's descriptor keeping its output address (permission
/// change only, which needs no break-before-make). Returns the old descriptor.
pub fn replace(m: &mut impl Memory, root: u64, va: u64, d: u64) -> Result<u64> {
    let at = leaf_slot(m, root, va).ok_or(Error::Range)?;
    let old = m.load(at);
    if !desc::is_table_or_page(old) {
        return Err(Error::Range);
    }
    if desc::oa(old) != desc::oa(d) || old & desc::NG != d & desc::NG {
        return Err(Error::Unsupported);
    }
    m.store(at, d);
    Ok(old)
}

/// Invalidate a valid page. Returns the old descriptor.
pub fn clear(m: &mut impl Memory, root: u64, va: u64) -> Result<u64> {
    let at = leaf_slot(m, root, va).ok_or(Error::Range)?;
    let old = m.load(at);
    if !desc::is_valid(old) {
        return Err(Error::Range);
    }
    m.store(at, 0);
    Ok(old)
}

fn empty(m: &impl Memory, table: u64) -> bool {
    (0..ENTRIES).all(|i| m.load(slot(table, i)) == 0)
}

/// Unlink and free the level-3 and level-2 tables on the path of `va` if they
/// hold no entries. The caller must invalidate walks for `va` before the
/// returned frames are reused. Returns how many tables were freed.
pub fn prune(
    m: &mut impl Memory,
    f: &mut impl FrameSource,
    owner: Asid,
    root: u64,
    va: u64,
) -> Result<usize> {
    let l1 = slot(root, desc::index(va, 1));
    let d1 = m.load(l1);
    if !desc::is_table_or_page(d1) {
        return Ok(0);
    }
    let l2t = desc::oa(d1);
    let l2 = slot(l2t, desc::index(va, 2));
    let d2 = m.load(l2);
    let mut freed = 0;
    if desc::is_table_or_page(d2) && empty(m, desc::oa(d2)) {
        m.store(l2, 0);
        f.free(owner, desc::oa(d2))?;
        freed += 1;
    }
    if empty(m, l2t) {
        m.store(l1, 0);
        f.free(owner, l2t)?;
        freed += 1;
    }
    Ok(freed)
}

/// Visit every level-3 page under `root` as (va, descriptor). `high` selects
/// TTBR1 addresses (bits 63:47 set).
pub fn for_each_page(m: &impl Memory, root: u64, high: bool, mut f: impl FnMut(u64, u64)) {
    let base = if high { desc::KOFF } else { 0 };
    for i1 in 0..ENTRIES {
        let d1 = m.load(slot(root, i1));
        if !desc::is_table_or_page(d1) {
            continue;
        }
        for i2 in 0..ENTRIES {
            let d2 = m.load(slot(desc::oa(d1), i2));
            if !desc::is_table_or_page(d2) {
                continue;
            }
            for i3 in 0..ENTRIES {
                let d3 = m.load(slot(desc::oa(d2), i3));
                if desc::is_valid(d3) {
                    let va = base
                        | ((i1 as u64) << desc::LEVEL_SHIFT[0])
                        | ((i2 as u64) << desc::LEVEL_SHIFT[1])
                        | ((i3 as u64) << desc::LEVEL_SHIFT[2]);
                    f(va, d3);
                }
            }
        }
    }
}

/// Free every level-2 and level-3 table under `root` and clear `root`. Fails
/// with `Protection` if a valid page remains. The root itself is not freed.
pub fn free_tree(
    m: &mut impl Memory,
    f: &mut impl FrameSource,
    owner: Asid,
    root: u64,
) -> Result<usize> {
    let mut live = false;
    for_each_page(m, root, false, |_, _| live = true);
    if live {
        return Err(Error::Protection);
    }
    let mut freed = 0;
    for i1 in 0..ENTRIES {
        let d1 = m.load(slot(root, i1));
        if !desc::is_valid(d1) {
            continue;
        }
        if desc::is_table_or_page(d1) {
            let l2t = desc::oa(d1);
            for i2 in 0..ENTRIES {
                let d2 = m.load(slot(l2t, i2));
                if desc::is_table_or_page(d2) {
                    f.free(owner, desc::oa(d2))?;
                    freed += 1;
                }
            }
            f.free(owner, l2t)?;
            freed += 1;
        }
        m.store(slot(root, i1), 0);
    }
    Ok(freed)
}
