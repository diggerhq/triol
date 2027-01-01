//! Read-only Darwin code-signing calls for the current verified task.
use super::{AddressSpace, TaskSlot, SLOTS};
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
