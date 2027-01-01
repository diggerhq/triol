//! The harness's threads on F03's real scheduler (`kernel/threads`,
//! `tirol_threads::sched::Scheduler`), replacing the earlier stand-in.
//!
//! The mapping, and no more:
//! - A thread blocked in kevent or poll is `park`ed, and its hub `WaitId` is
//!   remembered in `waiting`. The hub's wake callback finds the thread parked
//!   on that id and `unpark`s it. A wake for an id no thread is parked on is
//!   ignored, so no stray park permit is left for a later wait.
//! - spawn and join use F03's generation-checked `Tid` in its wire form, so
//!   joining a reaped or reused slot fails instead of reading another
//!   thread's value.
//! - There is no timer preemption (the quantum is never ticked): a thread runs
//!   until it blocks or exits, so a case's order depends only on its code and
//!   on the hub's wakes.
//! - `Resources` carries no token (stacks are static, one per slot); records
//!   released on exit and teardown are drained at once.

use tirol_events::events::WaitId;
use tirol_threads::sched::{
    Call, Delivery, ExitStatus, Pick as F03Pick, Resources, Scheduler, State, Tid, Wait,
};
use tirol_traps::TrapFrame;

pub const NT: usize = 3;

pub enum Pick {
    Run(usize),
    /// Live threads exist and all are blocked.
    AllBlocked,
    /// Every thread has exited; the value is the main thread's exit value.
    AllExited(u64),
}

pub struct Threads {
    s: Option<Scheduler<TrapFrame, NT>>,
    waiting: [Option<WaitId>; NT],
}

impl Threads {
    pub const fn new() -> Self {
        Self {
            s: None,
            waiting: [None; NT],
        }
    }

    /// A fresh scheduler for a new process.
    pub fn reset(&mut self) {
        self.s = Some(Scheduler::new(TrapFrame::zeroed(), u32::MAX));
        self.waiting = [None; NT];
    }

    fn s(&mut self) -> &mut Scheduler<TrapFrame, NT> {
        self.s.as_mut().expect("reset before use")
    }

    fn s_ref(&self) -> &Scheduler<TrapFrame, NT> {
        self.s.as_ref().expect("reset before use")
    }

    fn drain(&mut self) {
        while self.s().take_released().is_some() {}
    }

    pub fn ctx(&self, t: usize) -> TrapFrame {
        *self.s_ref().ctx(t as u8)
    }

    pub fn ctx_mut(&mut self, t: usize) -> &mut TrapFrame {
        self.s().ctx_mut(t as u8)
    }

    pub fn current(&self) -> Option<usize> {
        self.s.as_ref()?.current_slot().map(usize::from)
    }

    /// Spawn: (slot, wire tid), or None when every slot is taken.
    pub fn spawn(&mut self, ctx: TrapFrame, stack: u64) -> Option<(usize, u64)> {
        let res = Resources { stack, tls: 0 };
        let tid = self.s().spawn(ctx, res).ok()?;
        self.waiting[tid.slot as usize] = None;
        Some((tid.slot as usize, tid.raw()))
    }

    /// The running thread `t` waits on `id`. Returns false when a park
    /// permit let it continue (it is still running and resumes at once).
    pub fn block_wait(&mut self, t: usize, id: WaitId) -> bool {
        self.waiting[t] = Some(id);
        matches!(self.s().park(), Ok(Call::Blocked))
    }

    /// Wake the thread parked on `id`. Returns it if one was.
    pub fn wake(&mut self, id: WaitId) -> Option<usize> {
        let t = (0..NT).find(|&t| self.waiting[t] == Some(id))?;
        if self.s_ref().state(t as u8) != State::Blocked(Wait::Park) {
            return None;
        }
        let tid = self.s_ref().tid(t as u8);
        self.s().unpark(tid).ok()?;
        self.waiting[t] = None;
        Some(t)
    }

    /// join(wire tid): Ok(Some(value)) now, Ok(None) when the caller blocked,
    /// Err(()) for a bad, stale, own or already-joined tid.
    pub fn join(&mut self, raw: u64) -> Result<Option<u64>, ()> {
        let tid = Tid::from_raw(raw).ok_or(())?;
        match self.s().join(tid) {
            Ok(Call::Done(d)) => Ok(Some(value(Some(Ok(d))))),
            Ok(Call::Blocked) => Ok(None),
            Err(_) => Err(()),
        }
    }

    /// The value a join that blocked in thread `t` delivers.
    pub fn joined(&mut self, t: usize) -> u64 {
        let d = self.s().take_delivery(t as u8);
        value(d)
    }

    pub fn exit(&mut self, v: u64) {
        let _ = self.s().exit(ExitStatus::Value(v));
        self.drain();
    }

    pub fn pick(&mut self) -> Pick {
        let p = self.s().pick();
        self.drain();
        match p {
            F03Pick::Same(t) | F03Pick::Switch { load: t, .. } => Pick::Run(t as usize),
            F03Pick::Deadlock => Pick::AllBlocked,
            F03Pick::ProcessExit => Pick::AllExited(match self.s_ref().state(0) {
                State::Exited(ExitStatus::Value(v)) => v,
                _ => 999,
            }),
        }
    }
}

fn value(d: Option<Result<Delivery, tirol_threads::sched::Error>>) -> u64 {
    match d {
        Some(Ok(Delivery::Joined(ExitStatus::Value(v)))) => v,
        _ => u64::MAX,
    }
}
