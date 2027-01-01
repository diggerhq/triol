//! The three calls. Takes a decoded [`Request`] and acts on typed task state, a checked
//! user address space (A06) and per-stream output. Register results follow the raw
//! Darwin kernel convention (carry + positive errno), not the C library's (-1 + errno).
use crate::decode::{decode, Request, Trap, Unsupported};
use crate::errno::{EBADF, EFAULT, EINVAL, ENOSYS};
use crate::frame::{Diagnostics, TrapFrame};
use crate::task::{Descriptor, RunState, Stream, Task};
use core::convert::Infallible;
use tirol_memory::{Access, AddressSpace, PhysMem, Probe};

/// Largest write XNU accepts (`nbyte > INT_MAX` is EINVAL, `bsd/kern/sys_generic.c`).
pub const WRITE_MAX: u64 = i32::MAX as u64;
/// Bytes moved per checked copy.
const CHUNK: usize = 256;

/// Separate stdout and stderr sinks. One write is `begin`, one or more `chunk`s, `end`,
/// all on the same stream, only after the whole user buffer was checked.
pub trait Output {
    /// Bytes this stream can still take. A write that does not fit is refused whole.
    fn room(&self, s: Stream) -> u64;
    fn begin(&mut self, s: Stream, len: u64);
    fn chunk(&mut self, s: Stream, bytes: &[u8]);
    fn end(&mut self, s: Stream);
}

/// What the trap layer must do next (the A07 v0 outcomes B02 can produce).
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome<Parked = Infallible, Diagnostic = Infallible> {
    /// Keep the frame untouched. Park on the wait id and resume with the
    /// saved token and fresh context on every wake (including spurious ones).
    Block(Parked),
    /// Signal death, distinct from exit. Never resume this frame. Without
    /// a termination context the diagnostic type makes this arm unreachable.
    Terminate { signal: u8, diagnostic: Diagnostic },
    /// Return to the guest with the frame as updated.
    Resume,
    /// The task called exit. Do not return to it. `code` is the wait status (rval & 0xff).
    Exit { rval: i32, code: u8 },
    /// Not served. The frame already holds C=1, x0=ENOSYS, x1=0, so resuming can never
    /// read as success. The caller must record it (T0 UNSUPPORTED) before resuming.
    Unsupported(Unsupported),
    /// A kernel invariant broke. The frame is unchanged.
    KernelPanic(Panic),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panic {
    /// `handle_svc` got a non-SVC exception class.
    NotSvc { ec: u8 },
    /// A call arrived for a task that already exited.
    TaskNotRunning,
    /// copy_in failed after the whole range probed readable.
    CopyAfterCheck,
}

/// Decode and serve one SVC from EL0.
pub fn handle_svc<const P: usize>(
    task: &mut Task,
    space: &AddressSpace<P>,
    mem: &impl PhysMem,
    out: &mut impl Output,
    f: &mut TrapFrame,
    diag: Diagnostics,
) -> Outcome {
    match decode(diag.esr, f) {
        Trap::Svc(req) => dispatch(task, space, mem, out, f, req),
        Trap::Other { ec } => Outcome::KernelPanic(Panic::NotSvc { ec }),
    }
}

/// Serve one decoded request.
pub fn dispatch<const P: usize>(
    task: &mut Task,
    space: &AddressSpace<P>,
    mem: &impl PhysMem,
    out: &mut impl Output,
    f: &mut TrapFrame,
    req: Request,
) -> Outcome {
    dispatch_with(
        task,
        f,
        req,
        |task, f, fd, buf, len| write(task, space, mem, out, f, fd, buf, len),
        |_| None,
    )
}

/// Common dispatch for v0 and kernels with a K04-1 context. Keep the
/// decoder's Unsupported::Bsd shape: K04-1 itself uses it to claim a trap.
/// Pass the original frame and ESR to K04-1 only for the three exact selectors.
pub fn dispatch_with<P>(
    task: &mut Task,
    f: &mut TrapFrame,
    req: Request,
    serve_write: impl FnOnce(&Task, &mut TrapFrame, i32, u64, u64) -> Outcome<P>,
    kevent: impl FnOnce(&mut TrapFrame) -> Option<Outcome<P>>,
) -> Outcome<P> {
    dispatch_extended(task, f, req, serve_write, kevent, |_| None)
}

/// Offer each extension only its exact BSD selectors before ENOSYS.
/// Keep the original frame intact for the handler's own claim check.
pub fn dispatch_extended<P, D>(
    task: &mut Task,
    f: &mut TrapFrame,
    req: Request,
    serve_write: impl FnOnce(&Task, &mut TrapFrame, i32, u64, u64) -> Outcome<P, D>,
    kevent: impl FnOnce(&mut TrapFrame) -> Option<Outcome<P, D>>,
    payload: impl FnOnce(&mut TrapFrame) -> Option<Outcome<P, D>>,
) -> Outcome<P, D> {
    if task.state() != RunState::Running {
        return Outcome::KernelPanic(Panic::TaskNotRunning);
    }
    match req {
        Request::Getpid => {
            f.set_ok(task.pid().get() as u64);
            Outcome::Resume
        }
        Request::Exit { rval } => {
            task.exit(rval);
            Outcome::Exit {
                rval,
                code: rval as u8,
            }
        }
        Request::Write { fd, buf, len } => serve_write(task, f, fd, buf, len),
        Request::Unsupported(u @ Unsupported::Bsd(369 | 374 | 375)) => {
            kevent(f).unwrap_or_else(|| unsupported(f, u))
        }
        Request::Unsupported(u @ Unsupported::Bsd(520 | 521)) => {
            payload(f).unwrap_or_else(|| unsupported(f, u))
        }
        Request::Unsupported(u) => unsupported(f, u),
    }
}

fn unsupported<P, D>(f: &mut TrapFrame, u: Unsupported) -> Outcome<P, D> {
    f.set_err(ENOSYS);
    Outcome::Unsupported(u)
}

#[allow(clippy::too_many_arguments)]
pub fn write<const P: usize, Parked, D>(
    task: &Task,
    space: &AddressSpace<P>,
    mem: &impl PhysMem,
    out: &mut impl Output,
    f: &mut TrapFrame,
    fd: i32,
    buf: u64,
    len: u64,
) -> Outcome<Parked, D> {
    // Order follows XNU write_internal: size limit, then descriptor, then the buffer.
    if len > WRITE_MAX {
        f.set_err(EINVAL);
        return Outcome::Resume;
    }
    let stream = match task.descriptor(fd) {
        Descriptor::Write(s) => s,
        Descriptor::Closed | Descriptor::ReadOnly => {
            f.set_err(EBADF);
            return Outcome::Resume;
        }
    };
    if len == 0 {
        // Nothing is read, so the pointer is not examined; no output record.
        f.set_ok(0);
        return Outcome::Resume;
    }
    if !readable(space, buf, len) {
        f.set_err(EFAULT);
        return Outcome::Resume;
    }
    if out.room(stream) < len {
        return unsupported(f, Unsupported::OutputLimit);
    }
    out.begin(stream, len);
    let mut tmp = [0u8; CHUNK];
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(CHUNK as u64) as usize;
        if space.copy_in(mem, buf + done, &mut tmp[..n]).is_err() {
            out.end(stream);
            return Outcome::KernelPanic(Panic::CopyAfterCheck);
        }
        out.chunk(stream, &tmp[..n]);
        done += n as u64;
    }
    out.end(stream);
    f.set_ok(len);
    Outcome::Resume
}

/// Every byte of `[buf, buf+len)` is user-readable. `len > 0`. A range that wraps the
/// address space is not readable (checked addition, never wrapping).
fn readable<const P: usize>(space: &AddressSpace<P>, buf: u64, len: u64) -> bool {
    let Some(end) = buf.checked_add(len) else {
        return false;
    };
    let g = space.granule();
    let mut page = g.align_down(buf);
    while page < end {
        if !matches!(space.probe(page, Access::Read), Probe::Mapped { .. }) {
            return false;
        }
        match page.checked_add(g.size()) {
            Some(next) => page = next,
            None => break,
        }
    }
    true
}
