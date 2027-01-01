//! STUB of the F03 scheduler surface K01 uses: a fixed thread table with
//! generation-checked ids, a FIFO run queue, address-keyed FIFO wait queues
//! and park. One vCPU; the caller decides when to preempt.

use crate::env::{Threads, Tid};
use tirol_traps::TrapFrame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    Free,
    Runnable,
    Running,
    Blocked(u64),
    Parked,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    st: St,
    gen: u32,
    frame: TrapFrame,
    tpidrro: u64,
    /// FIFO order in the run queue or a wait queue.
    seq: u64,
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

pub struct StubThreads<const N: usize> {
    slots: [Slot; N],
    current: Option<usize>,
    seq: u64,
    last: Option<Tid>,
    pub switches: u64,
}

impl<const N: usize> Default for StubThreads<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StubThreads<N> {
    pub fn new() -> Self {
        assert!(N > 0 && N < 256);
        let blank = Slot {
            st: St::Free,
            gen: 0,
            frame: TrapFrame::new_user(0, 0),
            tpidrro: 0,
            seq: 0,
        };
        Self {
            slots: [blank; N],
            current: None,
            seq: 0,
            last: None,
            switches: 0,
        }
    }

    fn tid(&self, i: usize) -> Tid {
        ((self.slots[i].gen as u64) << 8) | i as u64
    }

    fn slot(&self, t: Tid) -> usize {
        let i = (t & 0xff) as usize;
        assert!(
            i < N && self.slots[i].st != St::Free && self.tid(i) == t,
            "stale or unknown tid {t:#x}"
        );
        i
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    pub fn state(&self, t: Tid) -> St {
        self.slots[self.slot(t)].st
    }

    pub fn tpidrro(&self, t: Tid) -> u64 {
        self.slots[self.slot(t)].tpidrro
    }

    /// The thread most recently spawned.
    pub fn last_spawned(&self) -> Option<Tid> {
        self.last
    }

    pub fn live(&self) -> usize {
        self.slots.iter().filter(|s| s.st != St::Free).count()
    }

    pub fn runnable(&self) -> usize {
        self.slots.iter().filter(|s| s.st == St::Runnable).count()
    }

    /// The current thread goes to the back of the run queue.
    pub fn preempt(&mut self) {
        if let Some(i) = self.current {
            if self.slots[i].st == St::Running {
                self.slots[i].st = St::Runnable;
                self.slots[i].seq = self.next_seq();
            }
        }
    }

    /// Keep the running thread, else take the head of the run queue.
    pub fn schedule(&mut self) -> Next {
        if let Some(i) = self.current {
            if self.slots[i].st == St::Running {
                return Next::Run(self.tid(i));
            }
        }
        let pick = (0..N)
            .filter(|&i| self.slots[i].st == St::Runnable)
            .min_by_key(|&i| self.slots[i].seq);
        match pick {
            Some(i) => {
                if self.current != Some(i) {
                    self.switches += 1;
                }
                self.slots[i].st = St::Running;
                self.current = Some(i);
                Next::Run(self.tid(i))
            }
            None if self.live() > 0 => Next::AllBlocked,
            None => Next::Empty,
        }
    }
}

impl<const N: usize> Threads for StubThreads<N> {
    fn current(&self) -> Tid {
        self.tid(self.current.expect("no current thread"))
    }
    fn spawn(&mut self, frame: TrapFrame, tpidrro: u64) -> Option<Tid> {
        let i = (0..N).find(|&i| self.slots[i].st == St::Free)?;
        let seq = self.next_seq();
        let s = &mut self.slots[i];
        s.gen = s.gen.wrapping_add(1).max(1);
        s.st = St::Runnable;
        s.frame = frame;
        s.tpidrro = tpidrro;
        s.seq = seq;
        self.last = Some(self.tid(i));
        self.last
    }
    fn discard(&mut self, t: Tid) {
        let i = self.slot(t);
        assert_eq!(
            self.slots[i].st,
            St::Runnable,
            "discard of a thread that ran"
        );
        self.slots[i].st = St::Free;
    }
    fn exit_current(&mut self) {
        let i = self.current.expect("no current thread");
        self.slots[i].st = St::Free;
    }
    fn block_current(&mut self, key: u64) {
        let i = self.current.expect("no current thread");
        self.slots[i].st = St::Blocked(key);
        self.slots[i].seq = self.next_seq();
    }
    fn wake_one(&mut self, key: u64, only: Option<Tid>) -> Option<Tid> {
        let i = (0..N)
            .filter(|&i| self.slots[i].st == St::Blocked(key))
            .filter(|&i| only.is_none_or(|t| self.tid(i) == t))
            .min_by_key(|&i| self.slots[i].seq)?;
        self.slots[i].st = St::Runnable;
        self.slots[i].seq = self.next_seq();
        Some(self.tid(i))
    }
    fn waiters(&self, key: u64) -> usize {
        self.slots
            .iter()
            .filter(|s| s.st == St::Blocked(key))
            .count()
    }
    fn park_current(&mut self) {
        let i = self.current.expect("no current thread");
        self.slots[i].st = St::Parked;
    }
    fn unpark(&mut self, t: Tid) -> bool {
        let i = self.slot(t);
        if self.slots[i].st != St::Parked {
            return false;
        }
        self.slots[i].st = St::Runnable;
        self.slots[i].seq = self.next_seq();
        true
    }
    fn frame_mut(&mut self, t: Tid) -> &mut TrapFrame {
        let i = self.slot(t);
        &mut self.slots[i].frame
    }
    fn set_tpidrro(&mut self, t: Tid, v: u64) {
        let i = self.slot(t);
        self.slots[i].tpidrro = v;
    }
}

impl<const N: usize> StubThreads<N> {
    /// Install the process's first thread as running.
    pub fn adopt_main(&mut self, frame: TrapFrame) -> Tid {
        let t = self.spawn(frame, 0).expect("empty table");
        let i = self.slot(t);
        self.slots[i].st = St::Running;
        self.current = Some(i);
        t
    }
}
