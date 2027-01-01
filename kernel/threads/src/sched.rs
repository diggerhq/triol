//! Single-vCPU scheduler policy. Target independent, no allocation.
//!
//! The scheduler never touches CPU registers. It owns one saved context `C` per
//! thread slot and tells the caller, through [`Scheduler::pick`], which context
//! to save and which to load. Every operation acts on the current thread (the
//! one whose system call or timer interrupt is being handled) and leaves the
//! choice of the next thread to `pick`.
//!
//! Rules this module enforces (host tests and the explorer check them):
//! - A thread id is a slot plus a generation; a stale id never names a reused
//!   slot.
//! - The run queue is FIFO and holds exactly the runnable threads.
//! - `ulock_wait` compares the user value and blocks in the same step (the
//!   caller runs it with interrupts masked), so a wake that happens before the
//!   wait is never lost: the wait returns [`Error::Again`].
//! - A park permit survives an `unpark` that comes before the `park`.
//! - Cancellation is deferred: it is observed at the next cancellation point
//!   (`ulock_wait`, `park`, `join`, `testcancel`) or interrupts one in
//!   progress. The call returns [`Error::Canceled`]; the caller then ends the
//!   thread.
//! - Each thread holds at most one [`Resources`] record. Exit and teardown move
//!   it to a release queue the caller drains, so ownership is never dropped
//!   silently; [`Scheduler::held_resources`] plus the queue length is every
//!   record handed in and not yet drained.

/// A thread id: slot index plus the slot's generation at spawn time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tid {
    pub slot: u8,
    pub gen: u32,
}

impl Tid {
    /// Wire form: generation in bits 8..40, slot in bits 0..8. Never zero for
    /// a live thread (generations start at 1).
    pub const fn raw(self) -> u64 {
        (self.gen as u64) << 8 | self.slot as u64
    }

    pub const fn from_raw(raw: u64) -> Option<Self> {
        if raw >> 40 != 0 || raw >> 8 == 0 {
            return None;
        }
        Some(Self {
            slot: raw as u8,
            gen: (raw >> 8) as u32,
        })
    }
}

/// Memory a thread owns that its owner (the task, B05) must release: opaque
/// tokens, for example the user stack mapping and the TLS block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resources {
    pub stack: u64,
    pub tls: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExitStatus {
    Value(u64),
    Canceled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wait {
    Ulock(u64),
    Park,
    Join(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Free,
    Runnable,
    Running,
    Blocked(Wait),
    Exited(ExitStatus),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    /// No free thread slot. Nothing changed.
    Full,
    /// The id is stale, free or out of range.
    NoThread,
    /// `join` on itself.
    SelfJoin,
    /// `join` or `detach` of a thread that is detached or already has a joiner.
    Busy,
    /// `ulock_wait`: the value no longer matched, so the thread did not block.
    Again,
    /// A cancellation request was observed at this cancellation point.
    Canceled,
    /// The call needs a current thread and there is none.
    NoCurrent,
}

/// What a completed call returns to the thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delivery {
    Woken,
    Joined(ExitStatus),
}

/// Result of a call that may block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Call {
    Done(Delivery),
    /// The current thread blocked. Its result is delivered when it next runs
    /// (see [`Scheduler::take_delivery`]).
    Blocked,
}

/// What the caller must do after an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    /// Keep running the current thread.
    Same(u8),
    /// Save the live context into `save` (if any) and load `load`.
    Switch { save: Option<u8>, load: u8 },
    /// The last thread exited. Call [`Scheduler::teardown`].
    ProcessExit,
    /// Live threads remain, all blocked, and v0 has no timeouts: nothing can
    /// ever wake them. The caller tears the process down.
    Deadlock,
}

#[derive(Clone, Copy, Debug)]
struct Slot<C> {
    state: State,
    gen: u32,
    ctx: C,
    res: Option<Resources>,
    permit: bool,
    cancel: bool,
    detached: bool,
    joiner: Option<u8>,
    delivery: Option<Result<Delivery, Error>>,
    /// Order in which the thread blocked, for FIFO wakeups.
    seq: u64,
}

pub struct Scheduler<C: Copy, const N: usize> {
    slots: [Slot<C>; N],
    queue: [u8; N],
    q_head: usize,
    q_len: usize,
    current: Option<u8>,
    quantum: u32,
    ticks: u32,
    seq: u64,
    released: [Option<Resources>; N],
    released_len: usize,
    /// Counters for evidence and tests.
    pub switches: u64,
    pub preemptions: u64,
}

impl<C: Copy, const N: usize> Scheduler<C, N> {
    /// `blank` fills unused context slots. `quantum` is the number of timer
    /// ticks a thread runs before it is preempted in favour of a runnable one.
    pub fn new(blank: C, quantum: u32) -> Self {
        assert!(N > 0 && N <= 255 && quantum > 0);
        Self {
            slots: [Slot {
                state: State::Free,
                gen: 0,
                ctx: blank,
                res: None,
                permit: false,
                cancel: false,
                detached: false,
                joiner: None,
                delivery: None,
                seq: 0,
            }; N],
            queue: [0; N],
            q_head: 0,
            q_len: 0,
            current: None,
            quantum,
            ticks: 0,
            seq: 0,
            released: [None; N],
            released_len: 0,
            switches: 0,
            preemptions: 0,
        }
    }

    // ---- queries ----------------------------------------------------------

    pub fn current(&self) -> Option<Tid> {
        self.current.map(|s| self.tid(s))
    }

    pub fn current_slot(&self) -> Option<u8> {
        self.current
    }

    pub fn state(&self, slot: u8) -> State {
        self.slots[slot as usize].state
    }

    pub fn tid(&self, slot: u8) -> Tid {
        Tid {
            slot,
            gen: self.slots[slot as usize].gen,
        }
    }

    pub fn ctx(&self, slot: u8) -> &C {
        &self.slots[slot as usize].ctx
    }

    pub fn ctx_mut(&mut self, slot: u8) -> &mut C {
        &mut self.slots[slot as usize].ctx
    }

    /// Threads that can still run or be woken (not free, not exited).
    pub fn live(&self) -> usize {
        self.slots.iter().filter(|s| is_live(s.state)).count()
    }

    /// Slots in use, including exited threads not yet joined.
    pub fn used(&self) -> usize {
        self.slots.iter().filter(|s| s.state != State::Free).count()
    }

    /// Runnable threads waiting for the CPU.
    pub fn queued(&self) -> usize {
        self.q_len
    }

    /// Whether a timer tick now would preempt the current thread (with the
    /// quantum used up).
    pub fn tick_would_preempt(&self) -> bool {
        self.current.is_some() && self.q_len > 0 && self.ticks.saturating_add(1) >= self.quantum
    }

    pub fn held_resources(&self) -> usize {
        self.slots.iter().filter(|s| s.res.is_some()).count()
    }

    pub fn pending_releases(&self) -> usize {
        self.released_len
    }

    /// Next record the caller must release (exit or teardown order).
    pub fn take_released(&mut self) -> Option<Resources> {
        if self.released_len == 0 {
            return None;
        }
        let r = self.released[0].take();
        self.released.copy_within(1..self.released_len, 0);
        self.released_len -= 1;
        self.released[self.released_len] = None;
        r
    }

    /// Result for a thread that blocked and has been resumed.
    pub fn take_delivery(&mut self, slot: u8) -> Option<Result<Delivery, Error>> {
        self.slots[slot as usize].delivery.take()
    }

    // ---- creation ---------------------------------------------------------

    /// Create a runnable thread. On `Err(Full)` nothing changed and `res`
    /// stays the caller's.
    pub fn spawn(&mut self, ctx: C, res: Resources) -> Result<Tid, Error> {
        let slot = self
            .slots
            .iter()
            .position(|s| s.state == State::Free)
            .ok_or(Error::Full)? as u8;
        let s = &mut self.slots[slot as usize];
        s.gen = s.gen.wrapping_add(1).max(1);
        s.ctx = ctx;
        s.res = Some(res);
        s.permit = false;
        s.cancel = false;
        s.detached = false;
        s.joiner = None;
        s.delivery = None;
        s.state = State::Runnable;
        self.enqueue(slot);
        Ok(self.tid(slot))
    }

    // ---- scheduling -------------------------------------------------------

    /// One timer tick while the current thread runs. Returns true if the
    /// current thread was preempted (call [`pick`](Self::pick)).
    pub fn tick(&mut self) -> bool {
        let Some(cur) = self.current else {
            return false;
        };
        self.ticks = self.ticks.saturating_add(1);
        if self.ticks < self.quantum || self.q_len == 0 {
            return false;
        }
        self.preemptions += 1;
        self.requeue(cur);
        true
    }

    /// Give up the CPU if another thread is runnable.
    pub fn yield_now(&mut self) -> Result<(), Error> {
        let cur = self.current.ok_or(Error::NoCurrent)?;
        if self.q_len > 0 {
            self.requeue(cur);
        }
        Ok(())
    }

    /// Decide what runs next. Call after every operation.
    pub fn pick(&mut self) -> Pick {
        if let Some(cur) = self.current {
            if self.slots[cur as usize].state == State::Running {
                return Pick::Same(cur);
            }
        }
        let save = self.current.filter(|&c| {
            matches!(
                self.slots[c as usize].state,
                State::Runnable | State::Blocked(_)
            )
        });
        self.current = None;
        if let Some(next) = self.dequeue() {
            self.slots[next as usize].state = State::Running;
            self.current = Some(next);
            self.ticks = 0;
            self.switches += 1;
            return Pick::Switch { save, load: next };
        }
        if self.live() == 0 {
            Pick::ProcessExit
        } else {
            Pick::Deadlock
        }
    }

    // ---- wait and wake ----------------------------------------------------

    /// Block on `addr` if the user word still holds the expected value.
    /// `matches` is that comparison, made by the caller in the same
    /// uninterruptible step.
    pub fn ulock_wait(&mut self, addr: u64, matches: bool) -> Result<Call, Error> {
        let cur = self.cancel_point()?;
        if !matches {
            return Err(Error::Again);
        }
        self.block(cur, Wait::Ulock(addr));
        Ok(Call::Blocked)
    }

    /// Wake the oldest waiter on `addr` (or all). Returns how many woke.
    pub fn ulock_wake(&mut self, addr: u64, all: bool) -> usize {
        let mut n = 0;
        while let Some(w) = self.oldest(Wait::Ulock(addr)) {
            self.resume(w, Ok(Delivery::Woken));
            n += 1;
            if !all {
                break;
            }
        }
        n
    }

    /// Consume the park permit or block until [`unpark`](Self::unpark).
    pub fn park(&mut self) -> Result<Call, Error> {
        let cur = self.cancel_point()?;
        let s = &mut self.slots[cur as usize];
        if s.permit {
            s.permit = false;
            return Ok(Call::Done(Delivery::Woken));
        }
        self.block(cur, Wait::Park);
        Ok(Call::Blocked)
    }

    /// Wake `tid` from `park`, or leave it a permit (at most one).
    pub fn unpark(&mut self, tid: Tid) -> Result<(), Error> {
        let slot = self.live_slot(tid)?;
        if self.slots[slot as usize].state == State::Blocked(Wait::Park) {
            self.resume(slot, Ok(Delivery::Woken));
        } else {
            self.slots[slot as usize].permit = true;
        }
        Ok(())
    }

    // ---- join, detach, cancel, exit ---------------------------------------

    pub fn join(&mut self, tid: Tid) -> Result<Call, Error> {
        let cur = self.current.ok_or(Error::NoCurrent)?;
        let slot = self.slot_of(tid)?;
        if slot == cur {
            return Err(Error::SelfJoin);
        }
        let t = &self.slots[slot as usize];
        if t.detached || t.joiner.is_some() {
            return Err(Error::Busy);
        }
        let cur = self.cancel_point()?;
        if let State::Exited(status) = self.slots[slot as usize].state {
            self.free(slot);
            return Ok(Call::Done(Delivery::Joined(status)));
        }
        self.slots[slot as usize].joiner = Some(cur);
        self.block(cur, Wait::Join(slot));
        Ok(Call::Blocked)
    }

    pub fn detach(&mut self, tid: Tid) -> Result<(), Error> {
        let slot = self.slot_of(tid)?;
        let t = &mut self.slots[slot as usize];
        if t.detached || t.joiner.is_some() {
            return Err(Error::Busy);
        }
        if matches!(t.state, State::Exited(_)) {
            self.free(slot);
        } else {
            t.detached = true;
        }
        Ok(())
    }

    /// Request cancellation of a live thread. A blocked target is interrupted
    /// now; a running or runnable one sees it at its next cancellation point.
    pub fn cancel(&mut self, tid: Tid) -> Result<(), Error> {
        let slot = self.live_slot(tid)?;
        self.slots[slot as usize].cancel = true;
        if let State::Blocked(w) = self.slots[slot as usize].state {
            if let Wait::Join(t) = w {
                self.slots[t as usize].joiner = None;
            }
            self.slots[slot as usize].cancel = false;
            self.resume(slot, Err(Error::Canceled));
        }
        Ok(())
    }

    /// Explicit cancellation point.
    pub fn testcancel(&mut self) -> Result<(), Error> {
        self.cancel_point().map(|_| ())
    }

    /// End the current thread. Its resources go to the release queue, its
    /// joiner (if any) is woken with the status and the slot is reaped; a
    /// detached thread is reaped at once; otherwise it waits as a zombie.
    /// After the last live thread exits, `pick` returns `ProcessExit`.
    pub fn exit(&mut self, status: ExitStatus) -> Result<(), Error> {
        let cur = self.current.ok_or(Error::NoCurrent)?;
        self.release(cur);
        let s = &mut self.slots[cur as usize];
        s.state = State::Exited(status);
        s.cancel = false;
        s.permit = false;
        if let Some(j) = s.joiner.take() {
            self.free(cur);
            self.resume(j, Ok(Delivery::Joined(status)));
        } else if s.detached {
            self.free(cur);
        }
        Ok(())
    }

    /// Tear the whole process down (process exit, fatal fault or deadlock):
    /// every thread is reaped and every resource record queued for release.
    /// Returns the number of slots reaped.
    pub fn teardown(&mut self) -> usize {
        let mut n = 0;
        for slot in 0..N as u8 {
            if self.slots[slot as usize].state != State::Free {
                self.release(slot);
                self.free(slot);
                n += 1;
            }
        }
        self.q_head = 0;
        self.q_len = 0;
        self.current = None;
        n
    }

    // ---- invariants -------------------------------------------------------

    /// Structural invariants; the explorer checks them after every step.
    pub fn check(&self) -> Result<(), &'static str> {
        let mut in_queue = [false; N];
        for i in 0..self.q_len {
            let s = self.queue[(self.q_head + i) % N] as usize;
            if in_queue[s] {
                return Err("thread queued twice");
            }
            in_queue[s] = true;
        }
        let mut running = 0;
        for (i, s) in self.slots.iter().enumerate() {
            if (s.state == State::Runnable) != in_queue[i] {
                return Err("run queue differs from runnable set");
            }
            match s.state {
                State::Running => {
                    running += 1;
                    if self.current != Some(i as u8) {
                        return Err("running thread is not current");
                    }
                }
                State::Blocked(Wait::Join(t)) => {
                    if self.slots[t as usize].joiner != Some(i as u8) {
                        return Err("join waiter not recorded on target");
                    }
                }
                State::Free => {
                    if s.res.is_some() || s.joiner.is_some() || s.delivery.is_some() {
                        return Err("free slot holds state");
                    }
                }
                State::Exited(_) => {
                    if s.res.is_some() {
                        return Err("exited thread holds resources");
                    }
                }
                _ => {}
            }
            if let Some(j) = s.joiner {
                if self.slots[j as usize].state != State::Blocked(Wait::Join(i as u8)) {
                    return Err("joiner is not waiting on this thread");
                }
            }
        }
        if running > 1 {
            return Err("more than one running thread");
        }
        Ok(())
    }

    // ---- internals --------------------------------------------------------

    fn cancel_point(&mut self) -> Result<u8, Error> {
        let cur = self.current.ok_or(Error::NoCurrent)?;
        let s = &mut self.slots[cur as usize];
        if s.cancel {
            s.cancel = false;
            return Err(Error::Canceled);
        }
        Ok(cur)
    }

    fn block(&mut self, slot: u8, w: Wait) {
        self.seq += 1;
        let s = &mut self.slots[slot as usize];
        s.state = State::Blocked(w);
        s.seq = self.seq;
    }

    fn resume(&mut self, slot: u8, d: Result<Delivery, Error>) {
        let s = &mut self.slots[slot as usize];
        s.delivery = Some(d);
        s.state = State::Runnable;
        self.enqueue(slot);
    }

    fn requeue(&mut self, slot: u8) {
        self.slots[slot as usize].state = State::Runnable;
        self.enqueue(slot);
    }

    fn oldest(&self, w: Wait) -> Option<u8> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.state == State::Blocked(w))
            .min_by_key(|(_, s)| s.seq)
            .map(|(i, _)| i as u8)
    }

    fn release(&mut self, slot: u8) {
        if let Some(r) = self.slots[slot as usize].res.take() {
            self.released[self.released_len] = Some(r);
            self.released_len += 1;
        }
    }

    fn free(&mut self, slot: u8) {
        let s = &mut self.slots[slot as usize];
        debug_assert!(s.res.is_none());
        s.state = State::Free;
        s.joiner = None;
        s.delivery = None;
        s.detached = false;
        s.cancel = false;
        s.permit = false;
    }

    fn slot_of(&self, tid: Tid) -> Result<u8, Error> {
        let s = self.slots.get(tid.slot as usize).ok_or(Error::NoThread)?;
        if s.state == State::Free || s.gen != tid.gen {
            return Err(Error::NoThread);
        }
        Ok(tid.slot)
    }

    fn live_slot(&self, tid: Tid) -> Result<u8, Error> {
        let slot = self.slot_of(tid)?;
        if is_live(self.slots[slot as usize].state) {
            Ok(slot)
        } else {
            Err(Error::NoThread)
        }
    }

    fn enqueue(&mut self, slot: u8) {
        debug_assert!(self.q_len < N);
        self.queue[(self.q_head + self.q_len) % N] = slot;
        self.q_len += 1;
    }

    fn dequeue(&mut self) -> Option<u8> {
        if self.q_len == 0 {
            return None;
        }
        let s = self.queue[self.q_head];
        self.q_head = (self.q_head + 1) % N;
        self.q_len -= 1;
        Some(s)
    }
}

fn is_live(s: State) -> bool {
    matches!(s, State::Runnable | State::Running | State::Blocked(_))
}
