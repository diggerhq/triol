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
//!
//! F08-4: [`launch`] also gives the initial thread its Darwin TSD (docs/decisions.md):
//! a zeroed page of at least [`TSD_WORDS`] words mapped read-write at EL0, slot 0 holding
//! its own address, and returns the EL0 entry registers ([`El0Regs`]): TPIDRRO_EL0 at the
//! TSD and CNTKCTL_EL1 with EL0 virtual-counter access on. The kernel installs them with
//! [`arch::install`] right before the first `eret`. TSDs of later threads are K01/L06's.
#![no_std]
#![deny(unsafe_code)]

use tirol_memory::{Access, AddressSpace, Perm, Probe};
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
    /// The TSD address must be granule aligned, nonzero and on an unmapped page.
    Tsd(u64),
}

/// Words in the Darwin TSD: slot 0 self, slot 1 errno, slot 2 onward pthread keys.
pub const TSD_WORDS: usize = 512;
/// CNTKCTL_EL1.EL0VCTEN: EL0 reads of CNTVCT_EL0 (and CNTFRQ_EL0) do not trap.
pub const CNTKCTL_EL0VCTEN: u64 = 1 << 1;

/// System registers the kernel sets for EL0 before the first `eret`, beyond the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct El0Regs {
    /// The TSD address; 0 for a task started by [`from_prepared`] (no TSD).
    pub tpidrro_el0: u64,
    /// EL0 timer access: [`CNTKCTL_EL0VCTEN`], event stream and EL0 timers off.
    pub cntkctl_el1: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Refused before entry; the space was destroyed.
    Rejected(Reject),
    /// Refused, and destroying the space failed: an A06 ownership violation, fatal.
    Rollback(Reject, tirol_memory::Error),
    /// Mapping or writing the TSD failed, then the space was destroyed; the second
    /// error is set if destroying it failed too (fatal, as for `Rollback`).
    TsdMemory(tirol_memory::Error, Option<tirol_memory::Error>),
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
    tsd: u64,
}

/// Start a task from `space` and `frame`. On refusal the space is destroyed through
/// `be`, so a refused launch leaks nothing, as with B05.
///
/// This B07 entry point maps no TSD: its task's [`El0Regs::tpidrro_el0`] is 0, the gap
/// F08-4 closes with [`launch`]. Kept unchanged for existing callers (C06).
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
        tsd: 0,
    })
}

/// [`from_prepared`], plus the initial thread's TSD at `tsd_va`: one zeroed granule page
/// (at least [`TSD_WORDS`] words), read-write at EL0 and never executable, whose slot 0
/// holds `tsd_va`. The space is destroyed on any refusal or failure.
pub fn launch<const P: usize>(
    pid: i32,
    mut space: AddressSpace<P>,
    frame: TrapFrame,
    tsd_va: u64,
    be: &mut impl Backend,
) -> Result<Task<P>, Error> {
    let page = be.granule().size();
    let placed = check(&space, pid, &frame).and_then(|()| {
        // One page must hold the whole TSD; an unmapped, non-guard page cannot overlap
        // the stack, the image or anything C05 prepared.
        let ok = tsd_va != 0
            && tsd_va % page == 0
            && page >= (TSD_WORDS * 8) as u64
            && space.probe(tsd_va, Access::Read) == Probe::Unmapped;
        if ok {
            Ok(())
        } else {
            Err(Reject::Tsd(tsd_va))
        }
    });
    if let Err(r) = placed {
        return match be.destroy(space) {
            Ok(()) => Err(Error::Rejected(r)),
            Err(e) => Err(Error::Rollback(r, e)),
        };
    }
    let mapped = be
        .map_zeroed(&mut space, tsd_va, page, Perm::RW, Perm::RW)
        .and_then(|()| be.kernel_write(&space, tsd_va, &tsd_va.to_le_bytes()));
    if let Err(e) = mapped {
        return match be.destroy(space) {
            Ok(()) => Err(Error::TsdMemory(e, None)),
            Err(d) => Err(Error::TsdMemory(e, Some(d))),
        };
    }
    Ok(Task {
        pid,
        space,
        frame,
        handles: Handles::v0(),
        tsd: tsd_va,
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
    /// The registers to install with [`arch::install`] before the first `eret`.
    pub fn el0_regs(&self) -> El0Regs {
        El0Regs {
            tpidrro_el0: self.tsd,
            cntkctl_el1: CNTKCTL_EL0VCTEN,
        }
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

/// Installing [`El0Regs`] on the CPU. The only unsafe code in this crate.
#[cfg(all(target_arch = "aarch64", target_os = "none"))]
#[allow(unsafe_code)]
pub mod arch {
    use super::El0Regs;
    use core::arch::asm;

    /// Write TPIDRRO_EL0 and CNTKCTL_EL1, then synchronize.
    ///
    /// # Safety
    /// Call at EL1 with this task's translations active, just before entering it at
    /// EL0 on this CPU. Neither register affects EL1 memory or control flow; the caller
    /// owns the CPU (single vCPU, interrupts masked) so no other task's values are live.
    pub unsafe fn install(r: &El0Regs) {
        // SAFETY: EL1 system register writes with no memory effect (see above).
        unsafe {
            asm!(
                "msr tpidrro_el0, {t}",
                "msr cntkctl_el1, {c}",
                "isb",
                t = in(reg) r.tpidrro_el0,
                c = in(reg) r.cntkctl_el1,
                options(nostack, nomem),
            )
        }
    }
}
