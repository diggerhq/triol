//! Map the two commpage frames into a user root through B01's table editor.
//!
//! Both are user read-only, never executable, and the kernel keeps its RW linear alias
//! (no alias is executable, so B01's W^X checker accepts it).

use crate::layout::{NEST_SIZE, NEST_START, RO_BASE, RW_BASE};
use tirol_memory::{Asid, FrameSource, Result};
use tirol_mmu::desc::{self, Prot};
use tirol_mmu::table::{self, Created, Memory, Walk};

/// Physical frames holding the pages (16 KiB aligned, zero beyond the format area).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frames {
    pub rw: u64,
    pub ro: u64,
}

/// Install both pages in `root` for `asid`. On failure nothing stays linked (B01 `ensure`
/// publishes a new chain with one store, and both pages share one level-3 table).
pub fn map(
    m: &mut impl Memory,
    tables: &mut impl FrameSource,
    asid: Asid,
    root: u64,
    f: Frames,
) -> Result<Created> {
    let mut c = Created::default();
    table::ensure(m, tables, asid, root, RW_BASE, &mut c)?;
    let rw = desc::page(f.rw, Prot::U_R, false)?;
    let ro = desc::page(f.ro, Prot::U_R, false)?;
    table::install(m, root, RW_BASE, rw)?;
    if let Err(e) = table::install(m, root, RO_BASE, ro) {
        let _ = table::clear(m, root, RW_BASE);
        return Err(e);
    }
    Ok(c)
}

/// True if a user mapping request overlaps the nesting region the commpage owns.
pub fn in_nest(va: u64, len: u64) -> bool {
    let end = va.saturating_add(len);
    va < NEST_START + NEST_SIZE && end > NEST_START
}

/// What a walk of `va` in `root` finds: the PA and protection name, for the probe.
pub fn lookup(m: &impl Memory, root: u64, va: u64) -> Option<(u64, &'static str)> {
    match table::walk(m, root, va) {
        Walk::Page { desc: d, pa } => Some((pa, desc::prot_of(d).map_or("invalid", |p| p.name()))),
        _ => None,
    }
}
