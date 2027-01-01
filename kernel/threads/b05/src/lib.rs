//! F03 glue over a B05 task: the task's first thread, the ulock compare through
//! the task's address space, and process end (threads first, then the space).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

use tirol_memory::{AddressSpace, PhysMem};
use tirol_tasks::{Backend, Exit, Task};
use tirol_threads::sched::{Resources, Scheduler, Tid};
use tirol_threads::state::ThreadContext;
use tirol_threads::user::UserWords;

/// Reads user words of one task with user permissions (A06 `copy_in`).
pub struct TaskWords<'a, const P: usize, M> {
    pub space: &'a AddressSpace<P>,
    pub mem: &'a M,
}

impl<const P: usize, M: PhysMem> UserWords for TaskWords<'_, P, M> {
    fn load_u64(&self, va: u64) -> Option<u64> {
        let mut b = [0u8; 8];
        self.space.copy_in(self.mem, va, &mut b).ok()?;
        Some(u64::from_le_bytes(b))
    }
}

/// The resource record of a task's first thread: its stack and TLS belong to
/// the task (B05 maps the one stack page), so the thread owns nothing extra.
pub const FIRST_THREAD: Resources = Resources { stack: 0, tls: 0 };

/// Make the task's entry frame the first thread of `s`.
pub fn first_thread<const P: usize, const N: usize>(
    s: &mut Scheduler<ThreadContext, N>,
    task: &Task<P>,
) -> Result<Tid, tirol_threads::sched::Error> {
    s.spawn(ThreadContext::from_entry(*task.frame()), FIRST_THREAD)
}

/// How a process ended.
#[derive(Debug, PartialEq, Eq)]
pub struct End {
    /// Threads reaped by teardown.
    pub reaped: usize,
    /// Resource records handed to `release` (thread stacks, TLS).
    pub released: usize,
    pub task: Exit,
}

/// End the process: reap every thread and hand each thread's resources to
/// `release` first, so no thread can run or hold memory once the address space
/// is gone; then end the task (descriptors, then the space).
pub fn end_process<const P: usize, const N: usize>(
    s: &mut Scheduler<ThreadContext, N>,
    task: Task<P>,
    be: &mut impl Backend,
    mut release: impl FnMut(Resources),
) -> Result<End, tirol_memory::Error> {
    let reaped = s.teardown();
    let mut released = 0;
    while let Some(r) = s.take_released() {
        release(r);
        released += 1;
    }
    assert!(
        s.used() == 0 && s.held_resources() == 0,
        "threads outlive teardown"
    );
    let task = task.exit(be)?;
    Ok(End {
        reaped,
        released,
        task,
    })
}

/// B05-1: give a thread after the first its own stack in the task. Maps one
/// zeroed RW page below `top` (the thread's initial SP) and an unbacked guard
/// page below that, through the task's own backend. On failure nothing new
/// stays mapped. The returned record goes to `Scheduler::spawn`; hand it back
/// to [`unmap_thread_stack`] when the ledger releases it.
pub fn map_thread_stack<const P: usize>(
    task: &mut Task<P>,
    be: &mut impl Backend,
    top: u64,
) -> Result<Resources, tirol_memory::Error> {
    let page = be.granule().size();
    if top == 0 || top % page != 0 {
        return Err(tirol_memory::Error::Range);
    }
    be.map_zeroed(
        task.space_mut(),
        top - page,
        page,
        tirol_memory::Perm::RW,
        tirol_memory::Perm::RW,
    )?;
    if let Err(e) = task.space_mut().map_guard(top - 2 * page, page) {
        be.unmap(task.space_mut(), top - page, page)?;
        return Err(e);
    }
    Ok(Resources { stack: top, tls: 0 })
}

/// Return a released thread's stack and guard (B05-1 `Backend::unmap`: the
/// translation is invalidated before the frame goes back). The first thread's
/// record ([`FIRST_THREAD`]) owns no stack of its own and unmaps nothing.
pub fn unmap_thread_stack<const P: usize>(
    task: &mut Task<P>,
    be: &mut impl Backend,
    r: Resources,
) -> Result<(), tirol_memory::Error> {
    if r.stack == 0 {
        return Ok(());
    }
    let page = be.granule().size();
    be.unmap(task.space_mut(), r.stack - 2 * page, 2 * page)
}
