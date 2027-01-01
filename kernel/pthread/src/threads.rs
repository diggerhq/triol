//! [`Threads`] over the real F03 scheduler (`kernel/threads`).
//!
//! K01 threads are kernel-detached (Darwin joins in user space), so each one
//! is detached right after `spawn` and reaped by `exit`. A thread's saved
//! frame and TPIDRRO_EL0 live in its F03 `ThreadContext`; a result for a
//! blocked thread is written into that frame, and F03's own delivery record
//! is dropped when the thread is picked.
//!
//! Two things F03 v0 does not offer are handled here:
//! - No targeted wake: [`Threads::targeted_wake`] is false, so K01 reports
//!   `ULF_WAKE_THREAD` as unsupported (`ulock_wake_thread`).
//! - No way to remove a thread that never ran: [`Threads::discard`] marks it,
//!   and [`F03Threads::schedule`] ends it the moment it is picked, before any
//!   user instruction runs.

use crate::env::{Threads, Tid};
use tirol_threads::sched::{ExitStatus, Pick, Resources, Scheduler, State, Tid as FTid, Wait};
use tirol_threads::state::{ThreadContext, TlsState};
use tirol_traps::TrapFrame;

/// Quantum in scheduler ticks. K01 drives preemption itself (`preempt`), so
/// the F03 timer path is not used here.
const QUANTUM: u32 = 1;

/// Thread state as K01's tests and model see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    Free,
    Runnable,
    Running,
    Blocked(u64),
    Parked,
    /// Exited and not yet reaped (never for a detached K01 thread).
    Exited,
}

/// What to run next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Run(Tid),
    /// Live threads remain but none can run: without timeouts this is a hang.
    AllBlocked,
    /// No live threads.
    Empty,
}

pub struct F03Threads<const N: usize> {
    s: Scheduler<ThreadContext, N>,
    /// Slots discarded before they ran (bit per slot).
    doomed: [bool; N],
    last: Option<Tid>,
}

impl<const N: usize> Default for F03Threads<N> {
    fn default() -> Self {
        Self::new()
    }
}

fn blank() -> ThreadContext {
    ThreadContext::new_user(0, 0, TlsState::default())
}

impl<const N: usize> F03Threads<N> {
    pub fn new() -> Self {
        Self {
            s: Scheduler::new(blank(), QUANTUM),
            doomed: [false; N],
            last: None,
        }
    }

    /// The F03 scheduler underneath (read-only: invariants, counters).
    pub fn sched(&self) -> &Scheduler<ThreadContext, N> {
        &self.s
    }

    fn slot(&self, t: Tid) -> u8 {
        let f = FTid::from_raw(t).unwrap_or_else(|| panic!("bad tid {t:#x}"));
        assert!(
            (f.slot as usize) < N && self.s.tid(f.slot) == f && self.s.state(f.slot) != State::Free,
            "stale or unknown tid {t:#x}"
        );
        f.slot
    }

    pub fn state(&self, t: Tid) -> St {
        match self.s.state(self.slot(t)) {
            State::Free => St::Free,
            State::Runnable => St::Runnable,
            State::Running => St::Running,
            State::Blocked(Wait::Ulock(k)) => St::Blocked(k),
            State::Blocked(Wait::Park) => St::Parked,
            State::Blocked(Wait::Join(_)) => unreachable!("K01 never joins in the kernel"),
            State::Exited(_) => St::Exited,
        }
    }

    pub fn tpidrro(&self, t: Tid) -> u64 {
        self.s.ctx(self.slot(t)).tls.tpidrro_el0
    }

    /// The thread most recently spawned.
    pub fn last_spawned(&self) -> Option<Tid> {
        self.last
    }

    /// Live threads, not counting discarded ones that F03 has yet to end.
    pub fn live(&self) -> usize {
        self.s.live() - self.doomed.iter().filter(|&&d| d).count()
    }

    /// Runnable threads waiting for the CPU.
    pub fn runnable(&self) -> usize {
        self.s.queued()
    }

    pub fn switches(&self) -> u64 {
        self.s.switches
    }

    /// The current thread goes to the back of the run queue (if another can run).
    pub fn preempt(&mut self) {
        // F03 requeues whatever is current, so a thread that just blocked
        // or exited must not be yielded.
        let running = self.s.current_slot().map(|c| self.s.state(c)) == Some(State::Running);
        if running {
            self.s.yield_now().expect("current thread");
        }
    }

    /// Keep the running thread, else take the head of the run queue.
    pub fn schedule(&mut self) -> Next {
        loop {
            match self.s.pick() {
                Pick::Same(slot) => return Next::Run(self.s.tid(slot).raw()),
                Pick::Switch { load, .. } => {
                    if core::mem::take(&mut self.doomed[load as usize]) {
                        // Discarded before it ran: end it now, unseen.
                        self.s.exit(ExitStatus::Value(0)).expect("current thread");
                        self.drain();
                        continue;
                    }
                    let _ = self.s.take_delivery(load);
                    return Next::Run(self.s.tid(load).raw());
                }
                Pick::ProcessExit => return Next::Empty,
                Pick::Deadlock => return Next::AllBlocked,
            }
        }
    }

    /// Install the process's first thread as running.
    pub fn adopt_main(&mut self, frame: TrapFrame) -> Tid {
        let t = self.spawn(frame, 0).expect("empty table");
        match self.schedule() {
            Next::Run(r) if r == t => t,
            other => panic!("main not picked: {other:?}"),
        }
    }

    /// Resource records are placeholders (K01 stacks belong to user space or
    /// to `Vm`); drop them as F03 releases them.
    fn drain(&mut self) {
        while self.s.take_released().is_some() {}
    }
}

impl<const N: usize> Threads for F03Threads<N> {
    fn interrupt_wait(&mut self, t: Tid) {
        let slot = self.slot(t);
        assert!(matches!(self.s.state(slot), State::Blocked(Wait::Ulock(_))));
        // F03 consumes cancellation immediately for a blocked target.
        self.s.cancel(self.s.tid(slot)).expect("live waiter");
    }
    fn current(&self) -> Tid {
        self.s.current().expect("no current thread").raw()
    }
    fn spawn(&mut self, frame: TrapFrame, tpidrro: u64) -> Option<Tid> {
        let ctx = ThreadContext {
            frame,
            tls: TlsState {
                tpidr_el0: 0,
                tpidrro_el0: tpidrro,
            },
            ..blank()
        };
        let t = self.s.spawn(ctx, Resources { stack: 0, tls: 0 }).ok()?;
        self.s.detach(t).expect("fresh thread detaches");
        self.last = Some(t.raw());
        self.last
    }
    fn discard(&mut self, t: Tid) {
        let slot = self.slot(t);
        assert_eq!(
            self.s.state(slot),
            State::Runnable,
            "discard of a thread that ran"
        );
        self.doomed[slot as usize] = true;
    }
    fn exit_current(&mut self) {
        self.s.exit(ExitStatus::Value(0)).expect("current thread");
        self.drain();
    }
    fn block_current(&mut self, key: u64) {
        // The caller made the compare; K01 never requests cancellation.
        self.s.ulock_wait(key, true).expect("current thread blocks");
    }
    fn targeted_wake(&self) -> bool {
        false
    }
    fn wake_one(&mut self, key: u64, only: Option<Tid>) -> Option<Tid> {
        assert!(only.is_none(), "F03 v0 has no targeted wake");
        let before: [bool; N] =
            core::array::from_fn(|i| self.s.state(i as u8) == State::Blocked(Wait::Ulock(key)));
        if self.s.ulock_wake(key, false) == 0 {
            return None;
        }
        let slot = (0..N)
            .find(|&i| before[i] && self.s.state(i as u8) != State::Blocked(Wait::Ulock(key)))?;
        Some(self.s.tid(slot as u8).raw())
    }
    fn waiters(&self, key: u64) -> usize {
        (0..N)
            .filter(|&i| self.s.state(i as u8) == State::Blocked(Wait::Ulock(key)))
            .count()
    }
    fn park_current(&mut self) {
        // K01 unparks only parked threads, so no permit is ever pending.
        let r = self.s.park().expect("current thread parks");
        debug_assert_eq!(r, tirol_threads::sched::Call::Blocked);
    }
    fn unpark(&mut self, t: Tid) -> bool {
        let slot = self.slot(t);
        if self.s.state(slot) != State::Blocked(Wait::Park) {
            return false;
        }
        self.s.unpark(self.s.tid(slot)).is_ok()
    }
    fn frame_mut(&mut self, t: Tid) -> &mut TrapFrame {
        let slot = self.slot(t);
        &mut self.s.ctx_mut(slot).frame
    }
    fn set_tpidrro(&mut self, t: Tid, v: u64) {
        let slot = self.slot(t);
        self.s.ctx_mut(slot).tls.tpidrro_el0 = v;
    }
}
