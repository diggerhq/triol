//! The EL1 (TTBR1) map, derived from A01's BootInfo and the harness sections.
//!
//! KVA = PA + KOFF for every mapped page. Privileged only (UXN everywhere,
//! AP without EL0). Text RX, read-only data R, data/BSS RW, stack RW, DTB and
//! input page R, free RAM RW, console Device-nGnRE RW. The page directly below
//! the stack stays unmapped as a guard. Nothing is executable and writable.
use crate::desc::{self, Prot, KOFF, PAGE};
use crate::table::{self, Created, Memory};
use tirol_boot::{BootInfo, Span};
use tirol_memory::{Error, FrameSource, Result};

/// Physical spans of the harness image from its linker symbols. They must tile
/// `BootInfo.kernel` in this order: text, rodata, rw, guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sections {
    pub text: Span,
    pub rodata: Span,
    pub rw: Span,
    pub guard: Span,
    /// The page(s) holding the code that enables the MMU (identity mapped).
    pub boot: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub name: &'static str,
    pub pa: Span,
    pub prot: Prot,
}

pub const REGIONS: usize = 9;

fn aligned(s: &Span) -> bool {
    (s.start | s.end) & (PAGE - 1) == 0 && s.start < s.end
}

fn round_out(s: Span) -> Option<Span> {
    let end = s.end.checked_add(PAGE - 1)? & !(PAGE - 1);
    Some(Span {
        start: s.start & !(PAGE - 1),
        end,
    })
}

/// Derive the regions. Fails `Range` if the sections do not tile the kernel
/// span, the guard is not exactly one page right below the stack, or any two
/// regions overlap.
pub fn plan(info: &BootInfo, s: &Sections) -> Result<[Region; REGIONS]> {
    let k = info.kernel;
    let tiles = [s.text, s.rodata, s.rw, s.guard];
    if !tiles.iter().all(aligned) || !aligned(&info.stack) {
        return Err(Error::Range);
    }
    if s.text.start != k.start
        || s.text.end != s.rodata.start
        || s.rodata.end != s.rw.start
        || s.rw.end != s.guard.start
        || s.guard.end != k.end
        || s.guard.len() != PAGE
        || s.guard.end != info.stack.start
    {
        return Err(Error::Range);
    }
    if !s.text.contains(&s.boot) || s.boot.is_empty() {
        return Err(Error::Range);
    }
    let console = round_out(info.console).ok_or(Error::Range)?;
    let r = |name, pa, prot| Region { name, pa, prot };
    let regions = [
        r("dtb", info.dtb_reserved, Prot::K_R),
        r("text", s.text, Prot::K_RX),
        r("rodata", s.rodata, Prot::K_R),
        r("rw", s.rw, Prot::K_RW),
        r("stack", info.stack, Prot::K_RW),
        r("input", info.input, Prot::K_R),
        r("free", info.free, Prot::K_RW),
        r("console", console, Prot::K_DEV),
        r("boot-idmap", s.boot, Prot::K_RX),
    ];
    // The last region lives in TTBR0 (identity) and overlaps text by design.
    for (i, a) in regions[..REGIONS - 1].iter().enumerate() {
        if !aligned(&a.pa) || a.pa.end > (1 << 48) {
            return Err(Error::Range);
        }
        if regions[i + 1..REGIONS - 1]
            .iter()
            .any(|b| a.pa.overlaps(&b.pa))
        {
            return Err(Error::Range);
        }
    }
    if info.ram.overlaps(&console) || !info.ram.contains(&info.free) {
        return Err(Error::Range);
    }
    Ok(regions)
}

/// Map one region at `pa + offset` under `root`, allocating tables from `pool`.
pub fn map_region(
    m: &mut impl Memory,
    pool: &mut impl FrameSource,
    root: u64,
    offset: u64,
    r: &Region,
) -> Result<usize> {
    let mut pa = r.pa.start;
    let mut n = 0;
    while pa < r.pa.end {
        let va = pa.wrapping_add(offset);
        let mut c = Created::default();
        table::ensure(m, pool, 1, root, va, &mut c)?;
        table::install(m, root, va, desc::page(pa, r.prot, true)?)?;
        pa += PAGE;
        n += 1;
    }
    Ok(n)
}

/// Build the TTBR1 kernel map and the TTBR0 boot identity map. Returns the
/// number of pages mapped in the kernel map.
pub fn build(
    m: &mut impl Memory,
    pool: &mut impl FrameSource,
    kroot: u64,
    idroot: u64,
    regions: &[Region; REGIONS],
) -> Result<usize> {
    let mut n = 0;
    for r in &regions[..REGIONS - 1] {
        n += map_region(m, pool, kroot, KOFF, r)?;
    }
    map_region(m, pool, idroot, 0, &regions[REGIONS - 1])?;
    Ok(n)
}
