//! Interrupt routing that needs no MMIO: which root-bus slot and pin a
//! function's INTx arrives on (PCI-to-PCI Bridge Architecture 1.2 section
//! 9.1, the "swizzle"), and how many ITS EventID bits an MSI-X table needs.
//! The guest does the GIC programming; see README "Interrupts".

use crate::enumerate::{Function, Topology};

/// The root-bus (slot, pin 0 = INTA) that carries `f`'s INTx after each
/// bridge on the way up has rotated the pin by the child's device number.
/// None if the function has no pin or its parent bridge is not in `topo`.
pub fn intx_root(topo: &Topology, f: &Function) -> Option<(u8, u8)> {
    if f.pin == 0 || f.pin > 4 {
        return None;
    }
    let (mut pin, mut at) = (f.pin - 1, f.bdf);
    for _ in 0..=u8::MAX {
        if at.bus == topo.host.bus.0 {
            return Some((at.dev, pin));
        }
        let up = topo
            .iter()
            .find(|p| p.bridge.is_some_and(|b| b.secondary == at.bus))?;
        pin = (pin + at.dev) % 4;
        at = up.bdf;
    }
    None
}

/// EventID bits for `vectors` MSI-X vectors (at least 1).
pub fn event_bits(vectors: u16) -> u32 {
    (u16::BITS - vectors.max(2).saturating_sub(1).leading_zeros()).max(1)
}
