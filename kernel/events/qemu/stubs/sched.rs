//! STUB (F03 stand-in) for the F07 QEMU harness: a deliberately minimal
//! cooperative scheduler for up to three EL0 threads of one process.
//!
//! Replaced by: F03's scheduler (`kernel/threads`, PR #31, unmerged) once
//! merged. What it does, and no more: spawn, round-robin ready queue (FIFO),
//! block the running thread on a hub `WaitId` or on a join, wake by
//! `WaitId` (idempotent: a wake for a thread that is not blocked on that id
//! is ignored), exit with a value, and tell the caller when every live thread
//! is blocked. No preemption: a thread runs until it blocks or exits, so the
//! order of a case is a function of its code and of the hub's wakes.

use tirol_events::events::WaitId;

pub const NT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Wait(WaitId),
    Join(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    Ready,
    Running,
    Blocked(Block),
    Exited(u64),
}

pub enum Pick {
    Run(usize),
    /// Live threads exist and all are blocked.
    AllBlocked,
    /// Every spawned thread has exited.
    AllExited,
}

pub struct Sched<C: Copy> {
    pub ctx: [C; NT],
    state: [State; NT],
    queue: [usize; NT],
    head: usize,
    len: usize,
    current: Option<usize>,
}

impl<C: Copy> Sched<C> {
    pub const fn new(blank: C) -> Self {
        Self {
            ctx: [blank; NT],
            state: [State::Free; NT],
            queue: [0; NT],
            head: 0,
            len: 0,
            current: None,
        }
    }

    fn push(&mut self, t: usize) {
        self.queue[(self.head + self.len) % NT] = t;
        self.len += 1;
    }

    pub fn spawn(&mut self, ctx: C) -> Option<usize> {
        let t = self.state.iter().position(|s| *s == State::Free)?;
        self.ctx[t] = ctx;
        self.state[t] = State::Ready;
        self.push(t);
        Some(t)
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn state(&self, t: usize) -> State {
        self.state.get(t).copied().unwrap_or(State::Free)
    }

    /// The running thread blocks.
    pub fn block(&mut self, why: Block) {
        if let Some(t) = self.current.take() {
            self.state[t] = State::Blocked(why);
        }
    }

    /// The running thread exits; its joiners become ready.
    pub fn exit(&mut self, v: u64) {
        let Some(t) = self.current.take() else { return };
        self.state[t] = State::Exited(v);
        for j in 0..NT {
            if self.state[j] == State::Blocked(Block::Join(t)) {
                self.state[j] = State::Ready;
                self.push(j);
            }
        }
    }

    /// Wake the thread blocked on `id`. Returns it if it was blocked.
    pub fn wake(&mut self, id: WaitId) -> Option<usize> {
        let t = self
            .state
            .iter()
            .position(|s| *s == State::Blocked(Block::Wait(id)))?;
        self.state[t] = State::Ready;
        self.push(t);
        Some(t)
    }

    /// The running thread keeps running; otherwise the head of the queue.
    pub fn pick(&mut self) -> Pick {
        if let Some(t) = self.current {
            return Pick::Run(t);
        }
        if self.len > 0 {
            let t = self.queue[self.head];
            self.head = (self.head + 1) % NT;
            self.len -= 1;
            self.state[t] = State::Running;
            self.current = Some(t);
            return Pick::Run(t);
        }
        if self.state.iter().any(|s| matches!(s, State::Blocked(_))) {
            Pick::AllBlocked
        } else {
            Pick::AllExited
        }
    }
}
