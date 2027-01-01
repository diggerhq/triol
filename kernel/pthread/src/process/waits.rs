//! F03 owns FIFO order. K01 owns the deadline and result convention until
//! one of wake, expiry or cancellation removes the record under masked IRQs.
use super::*;
use crate::env::Clock;

#[derive(Clone, Copy)]
pub(super) struct Waiter {
    tid: Tid,
    deadline: Option<u64>,
    flags: u32,
}

// Semaphore names never alias aligned ulocks or the harness's halt key (1).
fn sem_key(name: u32) -> u64 {
    (name as u64) << 2 | 1
}

impl Process {
    pub fn next_deadline(&self) -> Option<u64> {
        self.waits.iter().flatten().filter_map(|w| w.deadline).min()
    }

    pub fn tick(&mut self, threads: &mut impl Threads, clock: &dyn Clock) {
        if cfg!(feature = "never-expire") {
            return;
        }
        let now = clock.now_ns();
        for i in 0..self.waits.len() {
            if let Some(w) = self.waits[i] {
                if w.deadline.is_some_and(|d| d <= now) {
                    self.interrupt(threads, w.tid, ETIMEDOUT);
                }
            }
        }
    }

    fn take_wait(&mut self, tid: Tid) -> Option<Waiter> {
        self.waits
            .iter_mut()
            .find(|w| w.is_some_and(|w| w.tid == tid))?
            .take()
    }

    pub(super) fn interrupt(&mut self, threads: &mut impl Threads, tid: Tid, errno: u64) {
        if let Some(w) = self.take_wait(tid) {
            threads.interrupt_wait(tid);
            let _ = ulerr(threads.frame_mut(tid), w.flags, errno);
        }
    }

    pub(super) fn block(
        &mut self,
        threads: &mut impl Threads,
        f: &mut TrapFrame,
        key: u64,
        flags: u32,
        deadline: Option<u64>,
    ) -> Outcome {
        let tid = threads.current();
        if self.pending_cancel(tid) {
            return ulerr(f, flags, EINTR);
        }
        let Some(slot) = self.waits.iter_mut().find(|w| w.is_none()) else {
            return ulerr(f, flags, ENOMEM);
        };
        *slot = Some(Waiter {
            tid,
            deadline,
            flags,
        });
        ok(f, 0);
        threads.block_current(key);
        Outcome::Blocked
    }

    pub(super) fn wake(
        &mut self,
        threads: &mut impl Threads,
        key: u64,
        only: Option<Tid>,
    ) -> Option<Tid> {
        let t = threads.wake_one(key, only)?;
        self.take_wait(t).expect("F03 waiter without K01 record");
        Some(t)
    }

    /// Stand-in for F04 semaphore_signal, including signal-before-wait.
    pub fn signal(&mut self, threads: &mut impl Threads, name: u32) -> Result<(), u64> {
        if name == 0 {
            return Err(EINVAL);
        }
        if let Some(t) = self.wake(threads, sem_key(name), None) {
            ok(threads.frame_mut(t), 0);
            return Ok(());
        }
        let i = self
            .credits
            .iter()
            .position(|&(n, _)| n == name)
            .or_else(|| self.credits.iter().position(|&(_, c)| c == 0))
            .ok_or(ENOMEM)?;
        self.credits[i] = (name, self.credits[i].1.checked_add(1).ok_or(EAGAIN)?);
        Ok(())
    }

    pub(super) fn semwait<T: Threads, P, M, V>(
        &mut self,
        env: &mut Env<'_, T, P, M, V>,
        f: &mut TrapFrame,
        a: [u64; 6],
    ) -> Outcome {
        let [cond, signal, timed, relative, sec, nsec] = a;
        let name = cond as u32;
        if name == 0 || timed > 1 || relative > 1 {
            return ulerr(f, 0, EINVAL);
        }
        let now = env.clock.now_ns();
        let deadline = if timed != 0 {
            if nsec >= 1_000_000_000 || (sec as i64) < 0 {
                return ulerr(f, 0, EINVAL);
            }
            let Some(ns) = sec
                .checked_mul(1_000_000_000)
                .and_then(|s| s.checked_add(nsec))
            else {
                return ulerr(f, 0, EINVAL);
            };
            let delta = if relative != 0 {
                ns
            } else {
                ns.saturating_sub(env.clock.wall_ns())
            };
            Some(now.saturating_add(delta))
        } else {
            None
        };
        if self.pending_cancel(env.threads.current()) {
            return ulerr(f, 0, EINTR);
        }
        if signal as u32 != 0 {
            if let Err(e) = self.signal(env.threads, signal as u32) {
                return ulerr(f, 0, e);
            }
        }
        if let Some((_, count)) = self
            .credits
            .iter_mut()
            .find(|entry| entry.0 == name && entry.1 != 0)
        {
            *count -= 1;
            ok(f, 0);
            return Outcome::Resume;
        }
        if deadline == Some(now) {
            return ulerr(f, 0, ETIMEDOUT);
        }
        self.block(env.threads, f, sem_key(name), 0, deadline)
    }
}
