//! Notification-only Mach readiness for a single C05 process.
//! Keep one Queue per target with the process across switches. Drop on exec
//! or exit. The embedding scheduler supplies the user task and kernel audit
//! token on every entry, including when checking a parked process. Refresh
//! after IPC mutations and on deadline ticks, then resume signalled waiters.
//! Queue keys are caller-owned K04 identifiers. No fd allocation or guest ABI.
#![no_std]
#![forbid(unsafe_code)]

use tirol_kevent_ext::{
    abi::{errno::*, Kev, EVFILT_MACHPORT},
    engine::{Call, Engine, Files, Outcome, Ports, Probe, Rcv, WaitId, Wake},
};
use tirol_mach::{abi::RCV_INVALID_DATA, Ipc, TaskId};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner(TaskId, u32, u32);

impl Owner {
    pub fn new(task: TaskId, audit: [u32; 8]) -> Self {
        Self(task, audit[5], audit[7])
    }
}

struct View<'a>(&'a Ipc, TaskId);
impl Ports for View<'_> {
    fn queued(&self, name: u32) -> Option<usize> {
        self.0.queued(self.1, name)
    }
    fn receive(&mut self, _: u32, _: u64, _: u64, _: bool) -> Rcv {
        // Changes requesting direct receive are refused before registration.
        Rcv {
            kr: RCV_INVALID_DATA,
            size: 0,
        }
    }
}

struct NoFiles;
impl Files for NoFiles {
    fn probe(&self, _: i32) -> Option<Probe> {
        None
    }
}

pub struct Queue<const K: usize, const W: usize> {
    owner: Owner,
    key: i32,
    engine: Engine<1, K, W>,
}

impl<const K: usize, const W: usize> Queue<K, W> {
    pub fn new(owner: Owner, key: i32) -> Result<Self, i32> {
        let mut engine = Engine::with_filters(1, 1, &[EVFILT_MACHPORT]);
        engine.kqueue(key)?;
        Ok(Self { owner, key, engine })
    }

    pub fn bind<'a>(&'a mut self, owner: Owner, ipc: &'a Ipc) -> Result<Bound<'a, K, W>, i32> {
        if self.owner != owner {
            return Err(EBADF);
        }
        Ok(Bound {
            queue: self,
            ports: View(ipc, owner.0),
        })
    }

    pub fn next_deadline(&self, now: u64) -> Option<u64> {
        self.engine.next_deadline(now)
    }

    pub fn check(&self) -> Result<(), &'static str> {
        self.engine.check()
    }
}

pub struct Bound<'a, const K: usize, const W: usize> {
    queue: &'a mut Queue<K, W>,
    ports: View<'a>,
}

impl<const K: usize, const W: usize> Bound<'_, K, W> {
    pub fn refresh(&mut self, now: u64, wake: &mut dyn FnMut(Wake)) {
        self.queue.engine.refresh_ports(&self.ports, wake);
        self.queue.engine.advance(now, wake);
    }

    /// Relative timeout and monotonic clock in ns. A blocked call resumes
    /// with its original WaitId, never by restarting the relative timeout.
    pub fn wait(
        &mut self,
        changes: &[Kev],
        out: &mut [Kev],
        timeout: Option<u64>,
        now: u64,
        wake: &mut dyn FnMut(Wake),
    ) -> Result<Outcome, i32> {
        if changes
            .iter()
            .any(|c| c.filter != EVFILT_MACHPORT || c.fflags != 0 || c.xflags != 0)
        {
            return Err(ENOTSUP);
        }
        self.refresh(now, wake);
        self.queue.engine.kevent(
            &NoFiles,
            &mut self.ports,
            Call::Kevent64 {
                kq: self.queue.key,
                timeout,
            },
            0,
            changes,
            out,
            now,
            wake,
        )
    }

    pub fn resume(
        &mut self,
        id: WaitId,
        out: &mut [Kev],
        now: u64,
        wake: &mut dyn FnMut(Wake),
    ) -> Result<Outcome, i32> {
        // The receive right may have died between wake and scheduling.
        self.queue.engine.refresh_ports(&self.ports, wake);
        self.queue
            .engine
            .resume(&NoFiles, &mut self.ports, id, out, now)
    }
}
