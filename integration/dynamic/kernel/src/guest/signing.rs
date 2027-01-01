//! Read-only Darwin code-signing calls for the current verified task.
use super::alloc;
use super::{AddressSpace, TaskSlot, SLOTS};
use super::{Console, Write};
use tirol_bsd::{
    errno::{EFAULT, EINVAL, ENOSYS},
    Outcome, TrapFrame, Unsupported,
};
use tirol_start::launch::CsopsError;

pub(super) fn handle(
    slot: &mut TaskSlot<'_>,
    caller: i32,
    f: &mut TrapFrame,
    space: &AddressSpace<SLOTS>,
    mem: &mut impl tirol_memory::PhysMem,
) -> Outcome {
    let mut token = [0u32; 8];
    let audit = if f.x(16) == 170 {
        if f.x(4) == 0 {
            f.set_err(EINVAL);
            return Outcome::Resume;
        }
        let mut raw = [0; 32];
        if space.copy_in(mem, f.x(4), &mut raw).is_err() {
            f.set_err(EFAULT);
            return Outcome::Resume;
        }
        for (word, b) in token.iter_mut().zip(raw.chunks_exact(4)) {
            *word = u32::from_le_bytes(b.try_into().unwrap());
        }
        Some(&token)
    } else {
        None
    };
    let mut data = [0; 4096];
    let len = data.len().min(f.x(3) as usize);
    let (written, err) = match slot.query(
        caller,
        f.x(0) as i32,
        f.x(1) as u32,
        &mut data[..len],
        audit,
    ) {
        Ok(n) => (n, None),
        Err(CsopsError::Errno(34)) if len >= 8 => {
            // A short blob query still returns the required size. Do not
            // misreport a kernel scratch limit as a short caller buffer.
            if u32::from_be_bytes(data[4..8].try_into().unwrap()) as u64 <= f.x(3) {
                f.set_err(7); // E2BIG
                return Outcome::Resume;
            }
            (8, Some(34))
        }
        Err(CsopsError::Errno(e)) => (0, Some(e as u64)),
        Err(CsopsError::Unsupported(_)) => {
            f.set_err(ENOSYS);
            return Outcome::Unsupported(Unsupported::Bsd(f.x(16)));
        }
    };
    if written != 0 && space.copy_out(mem, f.x(2), &data[..written]).is_err() {
        f.set_err(EFAULT);
    } else if let Some(e) = err {
        f.set_err(e);
    } else {
        f.set_ok(0);
    }
    Outcome::Resume
}

use super::{desc, table, Action, Mach, Phys, RefCell, KOFF, PAGE};
use tirol_memory::Perm;
use tirol_start::launch::PageVerdict;

// The software mapping records intended RX. Hold the actual EL0 leaf at R
// until the first instruction permission fault. The linear alias stays RO.
fn check_leaf(m: &Mach, space: &AddressSpace<SLOTS>, va: u64, rx: bool) {
    let table::Walk::Page { desc: d, .. } = table::walk(&m.mem, m.root(space.asid()).unwrap(), va)
    else {
        panic!("missing text")
    };
    // The verifier reads through the software map. Require that the CPU's
    // leaf maps precisely that physical frame before and after validation.
    assert_eq!(space.translate(va), Some((desc::oa(d), Perm::RX)));
    let a = desc::access(d);
    assert!(a.el0_r && !a.writable() && a.el0_x == rx);
    let table::Walk::Page { desc: k, .. } = table::walk(&m.mem, m.kroot, desc::oa(d) + KOFF) else {
        panic!("missing alias")
    };
    assert_eq!(desc::oa(k), desc::oa(d));
    assert!(!desc::access(k).writable());
}

fn permission(m: &mut Mach, space: &AddressSpace<SLOTS>, va: u64, perm: Perm) {
    let asid = space.asid();
    if perm.exec() {
        m.apply(Action::SyncInstructions {
            asid,
            va,
            len: PAGE,
        })
        .unwrap();
    }
    m.apply(Action::Protect { asid, va, perm }).unwrap();
    m.apply(Action::InvalidateVa { asid, va }).unwrap();
    m.apply(Action::Barrier).unwrap();
    check_leaf(m, space, va, perm.exec());
}

pub(super) fn gate(slot: &TaskSlot<'_>, space: &AddressSpace<SLOTS>, cell: &RefCell<Mach>, n: u32) {
    for (base, len) in slot.text_ranges() {
        assert!(base % PAGE == 0 && len % PAGE == 0);
        for va in (base..base + len).step_by(PAGE as usize) {
            permission(&mut cell.borrow_mut(), space, va, Perm::R);
            diag!("LIFE NX {n} {va:#x}");
            #[cfg(any(feature = "signature-bad-a", feature = "signature-bad-b"))]
            if (n == 1 && cfg!(feature = "signature-bad-a"))
                || (n == 3 && cfg!(feature = "signature-bad-b"))
            {
                // Test-only corruption after NX and TLBI, before any EL0 access.
                use tirol_memory::PhysMem;
                let mut mem = Phys(cell);
                let mut byte = [0];
                let last = va + PAGE - 1;
                space.copy_in(&mem, last, &mut byte).unwrap();
                let pa = space.translate(last).unwrap().0;
                mem.write(pa, &[byte[0] ^ 1]).unwrap();
                check_leaf(&cell.borrow(), space, va, false);
            }
        }
    }
}

pub(super) fn instruction(
    slot: &mut TaskSlot<'_>,
    space: &AddressSpace<SLOTS>,
    cell: &RefCell<Mach>,
    pc: u64,
    n: u32,
) -> Option<super::Outcome> {
    let va = pc & !(PAGE - 1);
    if !slot
        .text_ranges()
        .any(|(base, len)| va >= base && va - base < len)
    {
        return None;
    }
    check_leaf(&cell.borrow(), space, va, false);
    let mut bytes = alloc::vec![0; PAGE as usize];
    space.copy_in(&Phys(cell), va, &mut bytes).ok()?;
    let verdict = slot.check_text(va, bytes.as_slice().try_into().ok()?)?;
    diag!("LIFE CHECK {n} {va:#x}");
    match verdict {
        PageVerdict::Valid => {
            permission(&mut cell.borrow_mut(), space, va, Perm::RX);
            diag!("LIFE RX {n} {va:#x}");
            Some(super::Outcome::Resume)
        }
        PageVerdict::Kill(_) => {
            check_leaf(&cell.borrow(), space, va, false);
            Some(super::Outcome::Exit(0))
        }
        PageVerdict::Tolerated => None,
    }
}
