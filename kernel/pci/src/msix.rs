//! MSI-X for drivers (PCIe Base 6.0 section 7.7.2). A driver takes its
//! [`Function`] from the [`Topology`], computes where its table lives with
//! [`table`], writes one [`entry`] per vector it uses (message address and
//! data from the interrupt controller, see the guest's ITS setup), then calls
//! [`enable`]. Table writes are MMIO and belong to the caller.

use crate::config::{Config, CMD_INTX_DISABLE, CMD_MASTER, COMMAND};
use crate::enumerate::{Function, Topology};

/// CPU addresses of the vector table and pending-bit array, and the count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    pub table: u64,
    pub pba: u64,
    pub vectors: u16,
}

pub fn table(topo: &Topology, f: &Function) -> Option<Table> {
    let m = f.msix?;
    let t = f.bar(m.table_bar)?;
    let p = f.bar(m.pba_bar)?;
    Some(Table {
        table: topo.cpu(t) + m.table_off as u64,
        pba: topo.cpu(p) + m.pba_off as u64,
        vectors: m.vectors,
    })
}

/// The four dwords of table entry `n`: address low, address high, data,
/// vector control (bit 0 = masked).
pub fn entry(addr: u64, data: u32, masked: bool) -> [u32; 4] {
    [addr as u32, (addr >> 32) as u32, data, masked as u32]
}

/// Byte offset of entry `n` from `Table::table`.
pub const fn entry_offset(n: u16) -> u64 {
    16 * n as u64
}

const ENABLE: u16 = 1 << 15;
const FUNCTION_MASK: u16 = 1 << 14;

/// Turn MSI-X on (function mask off), INTx off, bus mastering on.
pub fn enable<C: Config>(cfg: &mut C, f: &Function) -> bool {
    let Some(m) = f.msix else { return false };
    let c = cfg.read16(f.bdf, COMMAND);
    cfg.write16(f.bdf, COMMAND, c | CMD_MASTER | CMD_INTX_DISABLE);
    let ctl = cfg.read16(f.bdf, m.cap as u16 + 2);
    cfg.write16(f.bdf, m.cap as u16 + 2, (ctl | ENABLE) & !FUNCTION_MASK);
    true
}

pub fn disable<C: Config>(cfg: &mut C, f: &Function) {
    if let Some(m) = f.msix {
        let ctl = cfg.read16(f.bdf, m.cap as u16 + 2);
        cfg.write16(f.bdf, m.cap as u16 + 2, ctl & !ENABLE);
    }
}
