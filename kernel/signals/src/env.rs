//! What K03 needs from the rest of the kernel.

/// Kernel services the syscall layer asks for. F06 answers process questions, F04
/// thread ports, the timer driver the clock.
pub trait Env {
    /// The thread index named by `port` in the caller's port space (`__pthread_kill`).
    fn thread_of_port(&self, port: u32) -> Option<usize>;
    /// Whether another process with this pid exists (kill to a foreign pid).
    fn pid_exists(&self, pid: i32) -> bool;
    /// Monotonic microseconds.
    fn now_us(&self) -> u64;
}
