//! What K01 needs from the rest of the kernel. Each trait names its owner.
//! [`crate::threads`] implements [`Threads`] over F03; the F04 stand-in in
//! [`crate::stubs`] implements [`Ports`].

use tirol_traps::TrapFrame;

/// Opaque thread handle from the scheduler (F03 `Tid::raw`). Nonzero and
/// never reused within a process, so it also serves as `thread_selfid`.
pub type Tid = u64;

/// F03 scheduler, as K01 uses it. All calls act on behalf of the current
/// thread, inside one system call with interrupts masked, so a compare made
/// by the caller and the block that follows are one step.
pub trait Threads {
    /// Remove one specific blocked wait, leaving no pending F03 cancellation.
    fn interrupt_wait(&mut self, t: Tid);
    fn current(&self) -> Tid;
    /// A new runnable EL0 thread with this frame and TPIDRRO_EL0. It is
    /// detached from the kernel's point of view: Darwin joins in user space.
    /// `None` when no slot is free; nothing changed.
    fn spawn(&mut self, frame: TrapFrame, tpidrro: u64) -> Option<Tid>;
    /// Remove a thread that was spawned but has never run (undo of a failed
    /// create).
    fn discard(&mut self, t: Tid);
    /// End the current thread; its slot is reaped.
    fn exit_current(&mut self);
    /// Block the current thread on `key` (a user address).
    fn block_current(&mut self, key: u64);
    /// Whether [`Threads::wake_one`] can wake one named thread
    /// (`ULF_WAKE_THREAD`). When false K01 reports it unsupported.
    fn targeted_wake(&self) -> bool;
    /// Release the oldest waiter on `key` (or `only` that thread, if it waits
    /// there) and make it runnable. Its result is whatever its saved frame
    /// holds, so the caller writes that next via [`Threads::frame_mut`].
    fn wake_one(&mut self, key: u64, only: Option<Tid>) -> Option<Tid>;
    /// Threads blocked on `key` now.
    fn waiters(&self, key: u64) -> usize;
    /// Park the current thread until [`Threads::unpark`] (workqueue idle).
    fn park_current(&mut self);
    fn unpark(&mut self, t: Tid) -> bool;
    /// Saved frame of a thread that is not running (to deliver a result).
    fn frame_mut(&mut self, t: Tid) -> &mut TrapFrame;
    fn set_tpidrro(&mut self, t: Tid, v: u64);
}

/// F04 Mach port names for threads.
pub trait Ports {
    /// A send right to `t`'s thread port in the task's space (new name or an
    /// added user reference). `None` when the space is full.
    fn thread_port(&mut self, t: Tid) -> Option<u32>;
    /// The thread a name denotes, if it is a live thread port.
    fn port_thread(&self, name: u32) -> Option<Tid>;
    /// Drop one user reference. False for a bad name.
    fn deallocate(&mut self, name: u32) -> bool;
}

/// A user address-space access failed (unmapped or no permission).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault;

/// A06 checked user copies (copyin/copyout: any alignment). Aligned 4- and
/// 8-byte accesses are single-copy atomic on AArch64, which the ulock compare
/// relies on; the ulock calls check alignment themselves.
pub trait UserMem {
    fn read_u32(&self, va: u64) -> Result<u32, Fault>;
    fn read_u64(&self, va: u64) -> Result<u64, Fault>;
    fn write_u32(&mut self, va: u64, v: u32) -> Result<(), Fault>;
    fn write_u64(&mut self, va: u64, v: u64) -> Result<(), Fault>;
}

/// A06/B01 mappings for kernel-allocated workqueue stacks.
pub trait Vm {
    /// Map `len` zeroed RW bytes with the first `guard` bytes left
    /// inaccessible. Returns the base (start of the guard).
    fn map_stack(&mut self, len: u64, guard: u64) -> Option<u64>;
    /// Unmap a range the task owns (bsdthread_terminate frees a stack).
    fn unmap(&mut self, va: u64, len: u64) -> bool;
    fn page_size(&self) -> u64;
}

/// Nanoseconds in the timer's monotonic domain. Absolute semaphore
/// deadlines use wall time when the platform supplies it.
pub trait Clock {
    fn now_ns(&self) -> u64;
    fn wall_ns(&self) -> u64 {
        self.now_ns()
    }
}
