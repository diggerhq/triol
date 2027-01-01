//! Typed task state for the three calls: PID, run state and a fixed descriptor table.

/// A positive process ID (`pid_t` is `int`). Zero and negatives are unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pid(i32);

impl Pid {
    pub fn new(v: i32) -> Option<Pid> {
        (v > 0).then_some(Pid(v))
    }
    pub fn get(self) -> i32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Running,
    /// `exit(rval)` was called; holds rval as the guest passed it.
    Exited(i32),
}

/// Output streams. Each is a separate sink; bytes never cross between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Descriptor {
    Closed,
    /// Open without write access (v0 stdin; there is no input yet).
    ReadOnly,
    Write(Stream),
}

/// Fixed descriptor table size in v0.
pub const FDS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pid: Pid,
    state: RunState,
    fds: [Descriptor; FDS],
}

impl Task {
    /// A running task with fd 0 read-only, fd 1 stdout, fd 2 stderr.
    pub fn new(pid: Pid) -> Task {
        Task {
            pid,
            state: RunState::Running,
            fds: [
                Descriptor::ReadOnly,
                Descriptor::Write(Stream::Stdout),
                Descriptor::Write(Stream::Stderr),
            ],
        }
    }
    pub fn pid(&self) -> Pid {
        self.pid
    }
    pub fn state(&self) -> RunState {
        self.state
    }
    /// Descriptor for an `int` fd; negatives and out-of-table values are `Closed`.
    pub fn descriptor(&self, fd: i32) -> Descriptor {
        usize::try_from(fd)
            .ok()
            .and_then(|i| self.fds.get(i).copied())
            .unwrap_or(Descriptor::Closed)
    }
    /// Open descriptors, for the T0 CLEAN delta.
    pub fn live_descriptors(&self) -> usize {
        self.fds
            .iter()
            .filter(|d| **d != Descriptor::Closed)
            .count()
    }
    /// Wait-status exit code (`rval & 0xff`), what a parent and the T0 EXIT record see.
    pub fn exit_code(&self) -> Option<u8> {
        match self.state {
            RunState::Exited(rval) => Some(rval as u8),
            RunState::Running => None,
        }
    }
    /// End the task and close every descriptor.
    pub(crate) fn exit(&mut self, rval: i32) {
        self.state = RunState::Exited(rval);
        self.fds = [Descriptor::Closed; FDS];
    }
}
