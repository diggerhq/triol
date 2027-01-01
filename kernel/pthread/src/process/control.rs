//! Per-thread policy and cancellation. Slots are reclaimed on thread exit.
use super::*;
use crate::abi::ctl::*;

#[derive(Clone, Copy)]
pub(super) struct Policy {
    tid: Tid,
    priority: u32,
    fixed: bool,
    marked: bool,
    disabled: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Override {
    tid: Tid,
    resource: u64,
    priority: u32,
}

impl Process {
    fn policy(&mut self, tid: Tid) -> Result<&mut Policy, u64> {
        let i = self
            .policies
            .iter()
            .position(|p| p.is_some_and(|p| p.tid == tid))
            .or_else(|| self.policies.iter().position(Option::is_none))
            .ok_or(ENOMEM)?;
        Ok(self.policies[i].get_or_insert(Policy {
            tid,
            priority: DEFAULT,
            fixed: false,
            marked: false,
            disabled: false,
        }))
    }

    pub fn qos(&self, tid: Tid) -> u32 {
        let base = self
            .policies
            .iter()
            .flatten()
            .find(|p| p.tid == tid)
            .map_or(DEFAULT, |p| p.priority);
        self.overrides
            .iter()
            .flatten()
            .filter(|o| o.tid == tid)
            .map(|o| o.priority)
            .chain(core::iter::once(base))
            .max_by_key(|p| p & 0x3fff)
            .unwrap_or(base)
    }

    pub fn fixed_priority(&self, tid: Tid) -> bool {
        self.policies
            .iter()
            .flatten()
            .any(|p| p.tid == tid && p.fixed)
    }

    pub(super) fn set_priority(&mut self, t: Tid, priority: u32) -> Result<(), u64> {
        self.policy(t)?.priority = priority;
        Ok(())
    }

    fn reset(&mut self, t: Tid) {
        for o in &mut self.overrides {
            if o.is_some_and(|o| o.tid == t) {
                *o = None;
            }
        }
    }

    pub(super) fn forget(&mut self, t: Tid) {
        self.reset(t);
        for p in &mut self.policies {
            if p.is_some_and(|p| p.tid == t) {
                *p = None;
            }
        }
    }

    pub(super) fn control(&mut self, me: Tid, ports: &impl Ports, a: [u64; 6]) -> Result<u64, u64> {
        let [cmd, arg, value, flags, ..] = a;
        let target = || ports.port_thread(arg as u32).ok_or(ESRCH);
        match cmd {
            GET_QOS => return Ok(self.qos(if arg == 0 { me } else { target()? }) as u64),
            QOS_MAX_PARALLELISM if value & !7 == 0 && flags == 0 => return Ok(1),
            SET_SELF => {
                if flags & !(QOS | VOUCHER | FIXED | TIMESHARE) != 0
                    || flags & (FIXED | TIMESHARE) == (FIXED | TIMESHARE)
                {
                    return Err(EINVAL);
                }
                let p = self.policy(me)?;
                if flags & QOS != 0 {
                    p.priority = arg as u32;
                }
                if flags & (FIXED | TIMESHARE) != 0 {
                    p.fixed = flags & FIXED != 0;
                }
            }
            QOS_OVERRIDE_START => {
                let tid = target()?;
                let slot = self
                    .overrides
                    .iter_mut()
                    .find(|o| o.is_none())
                    .ok_or(ENOMEM)?;
                *slot = Some(Override {
                    tid,
                    resource: flags,
                    priority: value as u32,
                });
            }
            QOS_OVERRIDE_END => {
                let tid = target()?;
                let o = self
                    .overrides
                    .iter_mut()
                    .find(|o| o.is_some_and(|o| o.tid == tid && o.resource == value))
                    .ok_or(EINVAL)?;
                *o = None;
            }
            QOS_OVERRIDE_RESET => self.reset(me),
            _ => return Err(EINVAL),
        }
        Ok(0)
    }

    pub(super) fn pending_cancel(&self, t: Tid) -> bool {
        self.policies
            .iter()
            .flatten()
            .any(|p| p.tid == t && p.marked && !p.disabled)
    }

    pub(super) fn mark(
        &mut self,
        threads: &mut impl Threads,
        ports: &impl Ports,
        name: u32,
    ) -> Result<u64, u64> {
        let t = ports.port_thread(name).ok_or(ESRCH)?;
        let p = self.policy(t)?;
        p.marked = true;
        if !p.disabled && !cfg!(feature = "ignore-markcancel") {
            self.interrupt(threads, t, EINTR);
        }
        Ok(0)
    }

    pub(super) fn canceled(&mut self, me: Tid, action: u32) -> Result<u64, u64> {
        let p = self.policy(me)?;
        match action {
            1 => p.disabled = false,
            2 => p.disabled = true,
            0 if p.marked && !p.disabled => p.marked = false,
            _ => return Err(EINVAL),
        }
        Ok(0)
    }
}
