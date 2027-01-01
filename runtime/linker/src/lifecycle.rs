//! One live task in the single-CPU guest. Retain the actual preflight process,
//! borrowing the immutable bytes from its store through the task's lifetime.
use tirol_codesign::{
    csops::{CsopsError, ESRCH},
    csops_audittoken,
    flags::CS_OPS_STATUS,
    CsProcess,
};

pub struct Pending<'s>(
    pub(super) alloc::boxed::Box<CsProcess<'s>>,
    pub(super) alloc::vec::Vec<(u64, u64, u64)>,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub pid: i32,
    pub generation: i32,
}

#[derive(Default)]
pub struct TaskSlot<'s> {
    text: alloc::vec::Vec<(u64, u64, u64)>,
    active: Option<alloc::boxed::Box<CsProcess<'s>>>,
}

impl<'s> TaskSlot<'s> {
    pub fn publish(
        &mut self,
        pid: i32,
        Pending(mut verified, text): Pending<'s>,
    ) -> Option<Identity> {
        if pid <= 0 || self.active.is_some() {
            return None;
        }
        // One sequence across all slots, including newly created slots after PID reuse.
        use core::sync::atomic::{AtomicI32, Ordering};
        static LAST: AtomicI32 = AtomicI32::new(0);
        let generation = LAST
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?
            + 1;
        verified.pid = pid;
        verified.pidversion = generation;

        self.text = text;
        self.active = Some(verified);
        Some(Identity { pid, generation })
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Executable main ranges from the validated plan, never from the guest.
    pub fn text_ranges(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.text.iter().map(|&(base, len, _)| (base, len))
    }

    pub fn killed(&self) -> Option<tirol_codesign::KillReason> {
        self.active.as_ref()?.killed()
    }

    /// The guest maps 16 KiB pages. Verify every signing slot on that page.
    pub fn check_text(
        &mut self,
        va: u64,
        page: &[u8; 16384],
    ) -> Option<tirol_codesign::PageVerdict> {
        if va % 16384 != 0 {
            return None;
        }
        let offset = self.text.iter().find_map(|&(base, len, off)| {
            let delta = va.checked_sub(base)?;
            if delta.checked_add(16384)? > len {
                return None;
            }
            off.checked_add(delta)
        })?;
        Some(self.active.as_mut()?.on_map(offset, page, true))
    }

    /// Only read-only operations are available on the guest query path.
    pub fn query(
        &mut self,
        caller: i32,
        pid: i32,
        op: u32,
        buf: &mut [u8],
        token: Option<&[u32; 8]>,
    ) -> Result<usize, CsopsError> {
        use tirol_codesign::flags::*;
        let p = self
            .active
            .as_deref_mut()
            .filter(|p| p.pid == caller)
            .ok_or(CsopsError::Errno(ESRCH))?;
        match op {
            CS_OPS_STATUS
            | CS_OPS_CDHASH
            | CS_OPS_ENTITLEMENTS_BLOB
            | CS_OPS_DER_ENTITLEMENTS_BLOB
            | CS_OPS_BLOB
            | CS_OPS_IDENTITY
            | CS_OPS_TEAMID => (),
            0..=CS_OPS_VALIDATION_CATEGORY => return Err(CsopsError::Unsupported(op)),
            _ => return Err(CsopsError::Errno(tirol_codesign::csops::EINVAL)),
        }
        let tasks = core::slice::from_mut(p);
        let answer = match token {
            Some(t) => csops_audittoken(tasks, caller, pid, op, buf, Some(t)),
            None => tirol_codesign::csops(tasks, caller, pid, op, buf),
        }?;
        Ok(answer.written)
    }

    pub fn status(&mut self, key: Identity) -> Option<u32> {
        let mut token = [0; 8];
        token[5] = key.pid as u32;
        token[7] = key.generation as u32;
        let mut flags = [0; 4];
        match csops_audittoken(
            self.active
                .as_deref_mut()
                .map(core::slice::from_mut)
                .unwrap_or_default(),
            key.pid,
            key.pid,
            CS_OPS_STATUS,
            &mut flags,
            Some(&token),
        ) {
            Ok(r) if r.written == 4 && r.kill.is_none() => Some(u32::from_ne_bytes(flags)),
            Err(CsopsError::Errno(ESRCH)) => None,
            _ => panic!("unexpected status result"),
        }
    }

    pub fn remove(&mut self, key: Identity) -> bool {
        if !self
            .active
            .as_ref()
            .is_some_and(|p| p.pid == key.pid && p.pidversion == key.generation)
        {
            return false;
        }
        self.text.clear();
        self.active = None;
        true
    }
}
