//! One live task in the single-CPU guest. Retain the actual preflight process,
//! borrowing the immutable bytes from its store through the task's lifetime.
use tirol_codesign::{
    csops::{CsopsError, ESRCH},
    csops_audittoken,
    flags::CS_OPS_STATUS,
    CsProcess,
};

pub struct Pending<'s>(pub(super) alloc::boxed::Box<CsProcess<'s>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub pid: i32,
    pub generation: i32,
}

#[derive(Default)]
pub struct TaskSlot<'s> {
    generation: i32,
    active: Option<alloc::boxed::Box<CsProcess<'s>>>,
}

impl<'s> TaskSlot<'s> {
    pub fn publish(&mut self, pid: i32, Pending(mut verified): Pending<'s>) -> Option<Identity> {
        if pid <= 0 || self.active.is_some() {
            return None;
        }
        let generation = self.generation.checked_add(1)?;
        verified.pid = pid;
        verified.pidversion = generation;
        self.generation = generation;
        self.active = Some(verified);
        Some(Identity { pid, generation })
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
        self.active = None;
        true
    }
}
