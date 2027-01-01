//! B07: launch a prepared address space.
//!
//! B05 (`kernel/tasks`) builds a task only from an A05 plan of one static image. A
//! dynamic program is mapped by C05 (`runtime/start`) through A06 instead; this crate
//! turns that prepared space and its A07 entry frame into a task with B05's handle table
//! (`Handles::v0`), B05's `Exit` record and B05's teardown (`Backend::destroy`), using
//! only B05's public API.
//!
//! The frame is checked against the space before anything else happens: an entry whose
//! PC or SP lies outside the space, or that would not start at EL0t, is refused and the
//! space is torn down through the backend, exactly as a failed B05 launch is.
#![no_std]
#![forbid(unsafe_code)]

use tirol_memory::{Access, AddressSpace, Probe};
use tirol_tasks::{Backend, Exit, Handles};
use tirol_traps::frame::USER_SPSR;
use tirol_traps::TrapFrame;

/// Why a prepared launch was refused. Nothing was entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    /// PID must be positive.
    Pid,
    /// SPSR must be EL0t with DAIF and NZCV clear (A07 `USER_SPSR`).
    Spsr(u64),
    /// PC must be 4-byte aligned.
    PcAlign(u64),
    /// PC must be on a page of the space that EL0 may execute.
    PcNotExecutable(u64),
    /// SP must be 16-byte aligned.
    SpAlign(u64),
    /// The 16 bytes below SP must be on a page of the space that EL0 may write.
    SpNotWritable(u64),
    /// The space maps nothing.
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Refused before entry; the space was destroyed.
    Rejected(Reject),
    /// Refused, and destroying the space failed: an A06 ownership violation, fatal.
    Rollback(Reject, tirol_memory::Error),
}

/// Checks `frame` against `space` without changing either.
pub fn check<const P: usize>(
    space: &AddressSpace<P>,
    pid: i32,
    frame: &TrapFrame,
) -> Result<(), Reject> {
    if pid <= 0 {
        return Err(Reject::Pid);
    }
    if space.mapped_pages() == 0 {
        return Err(Reject::Empty);
    }
    if frame.spsr_el1 != USER_SPSR {
        return Err(Reject::Spsr(frame.spsr_el1));
    }
    let pc = frame.elr_el1;
    if pc % 4 != 0 {
        return Err(Reject::PcAlign(pc));
    }
    if !matches!(space.probe(pc, Access::Exec), Probe::Mapped { .. }) {
        return Err(Reject::PcNotExecutable(pc));
    }
    let sp = frame.sp_el0;
    if sp % 16 != 0 {
        return Err(Reject::SpAlign(sp));
    }
    // 16-aligned, so [sp-16, sp) lies in one page.
    let below = sp.checked_sub(16).ok_or(Reject::SpNotWritable(sp))?;
    if !matches!(space.probe(below, Access::Write), Probe::Mapped { .. }) {
        return Err(Reject::SpNotWritable(sp));
    }
    Ok(())
}

/// A running task built from a prepared space: the B05 task shape (pid, space, A07
/// frame, B05 handle table) without B05's loader.
pub struct Task<const P: usize> {
    pid: i32,
    space: AddressSpace<P>,
    frame: TrapFrame,
    handles: Handles,
}

/// Start a task from `space` and `frame`. On refusal the space is destroyed through
/// `be`, so a refused launch leaks nothing, as with B05.
pub fn from_prepared<const P: usize>(
    pid: i32,
    space: AddressSpace<P>,
    frame: TrapFrame,
    be: &mut impl Backend,
) -> Result<Task<P>, Error> {
    if let Err(r) = check(&space, pid, &frame) {
        return match be.destroy(space) {
            Ok(()) => Err(Error::Rejected(r)),
            Err(e) => Err(Error::Rollback(r, e)),
        };
    }
    Ok(Task {
        pid,
        space,
        frame,
        handles: Handles::v0(),
    })
}

impl<const P: usize> Task<P> {
    pub fn pid(&self) -> i32 {
        self.pid
    }
    /// The frame for the first `eret`, as checked.
    pub fn frame(&self) -> &TrapFrame {
        &self.frame
    }
    pub fn frame_mut(&mut self) -> &mut TrapFrame {
        &mut self.frame
    }
    pub fn space(&self) -> &AddressSpace<P> {
        &self.space
    }
    pub fn handles(&self) -> &Handles {
        &self.handles
    }
    pub fn handles_mut(&mut self) -> &mut Handles {
        &mut self.handles
    }

    /// End the task as B05 does: close every descriptor in ascending order, then
    /// destroy the space. A destroy error is an A06 ownership violation, fatal.
    pub fn exit(mut self, be: &mut impl Backend) -> Result<Exit, tirol_memory::Error> {
        let (closed, closed_count) = self.handles.close_all();
        let handles_left = self.handles.live();
        let frames_released = self.space.mapped_pages();
        be.destroy(self.space)?;
        Ok(Exit {
            pid: self.pid,
            closed,
            closed_count,
            frames_released,
            handles_left,
        })
    }
}
