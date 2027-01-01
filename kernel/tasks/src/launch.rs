//! Building a task: map, load, protect, and the initial user frame.
use crate::check::{check, perms, reserved};
use crate::Backend;
use crate::{Config, Error, Handles, Result, SegmentPlan, Step, TrapFrame, CHALLENGE_LEN, HANDLES};
use tirol_memory::{AddressSpace, Asid, Perm};

/// A launched task: PID, its exclusively owned address space, the frame to enter EL0
/// with, and its descriptor table. End it with [`Task::exit`]; dropping it leaks its
/// frames (A06 reports them in `live_frames`).
pub struct Task<const P: usize> {
    pid: i32,
    space: AddressSpace<P>,
    frame: TrapFrame,
    handles: Handles,
}

/// What ending a task released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exit {
    pub pid: i32,
    /// Descriptors closed, ascending; the first `closed_count` entries are valid.
    pub closed: [i32; HANDLES],
    pub closed_count: usize,
    /// Frames the destroyed address space returned.
    pub frames_released: usize,
    /// Descriptors still open after closing; always 0 unless the table is broken.
    /// B06 uses it for the T0 CLEAN descriptor delta.
    pub handles_left: usize,
}

/// Launch `plan`, parsed by A05 from exactly `image`, as task `pid` with address-space
/// identifier `asid`, through `be`.
///
/// Entry state is the kernel's alone: PC from the plan, SP = `cfg.stack_top`, x0 = the
/// challenge VA, x1 = 16, every other general register zero, SPSR = EL0t with DAIF and
/// flags clear. Nothing else from the file's thread state is used (A05 reads only its PC).
///
/// On error nothing stays allocated: checks run before the address space exists, and any
/// later failure destroys it (returning every frame and the ASID) before returning.
#[allow(clippy::too_many_arguments)]
pub fn launch<const P: usize>(
    image: &[u8],
    plan: &SegmentPlan,
    cfg: &Config,
    challenge: &[u8; CHALLENGE_LEN],
    pid: i32,
    asid: Asid,
    be: &mut impl Backend,
) -> Result<Task<P>> {
    let g = be.granule();
    if pid <= 0 {
        return Err(Error::Rejected(crate::Reject::Pid));
    }
    check(plan, image.len() as u64, cfg, g, P).map_err(Error::Rejected)?;
    let [stack, guard, chal] = reserved(cfg, g).map_err(Error::Rejected)?;
    let page = g.size();

    let mut space = be
        .create::<P>(asid, cfg.window)
        .map_err(|err| Error::Memory {
            step: Step::Space,
            err,
        })?;

    let built = (|| -> core::result::Result<(), (Step, tirol_memory::Error)> {
        for (i, s) in plan.segments().iter().enumerate() {
            let n = i as u8;
            // check() proved these convert; stage at R (or none) until every byte is in.
            let (_, max) = perms(s).map_err(|_| (Step::Map(n), tirol_memory::Error::Protection))?;
            let stage = if max.read() { Perm::R } else { Perm::NONE };
            be.map_zeroed(&mut space, s.va, s.memory_size, stage, max)
                .map_err(|e| (Step::Map(n), e))?;
            let bytes = &image[s.file_offset as usize..(s.file_offset + s.file_size) as usize];
            be.kernel_write(&space, s.va, bytes)
                .map_err(|e| (Step::Load(n), e))?;
        }
        be.map_zeroed(&mut space, stack, page, Perm::RW, Perm::RW)
            .map_err(|e| (Step::Stack, e))?;
        space.map_guard(guard, page).map_err(|e| (Step::Guard, e))?;
        be.map_zeroed(&mut space, chal, page, Perm::R, Perm::R)
            .map_err(|e| (Step::Challenge, e))?;
        be.kernel_write(&space, chal, challenge)
            .map_err(|e| (Step::Challenge, e))?;
        // Final protections last, so a page becomes executable only after its bytes are
        // written (A06 emits the instruction sync for it here).
        for (i, s) in plan.segments().iter().enumerate() {
            let n = i as u8;
            let (init, max) =
                perms(s).map_err(|_| (Step::Protect(n), tirol_memory::Error::Protection))?;
            let stage = if max.read() { Perm::R } else { Perm::NONE };
            if init != stage {
                be.protect(&mut space, s.va, s.memory_size, init)
                    .map_err(|e| (Step::Protect(n), e))?;
            }
        }
        Ok(())
    })();

    if let Err((step, err)) = built {
        return match be.destroy(space) {
            Ok(()) => Err(Error::Memory { step, err }),
            Err(err) => Err(Error::Rollback { step, err }),
        };
    }

    let mut frame = TrapFrame::new_user(plan.pc(), cfg.stack_top);
    frame.x[0] = chal;
    frame.x[1] = CHALLENGE_LEN as u64;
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
    pub fn frame(&self) -> &TrapFrame {
        &self.frame
    }
    pub fn frame_mut(&mut self) -> &mut TrapFrame {
        &mut self.frame
    }
    pub fn space(&self) -> &AddressSpace<P> {
        &self.space
    }
    /// The task's address space, for mappings made after launch (B05-1: a thread stack
    /// and its guard for every thread after the first). Pass it to the same [`Backend`]
    /// the task was launched with (`map_zeroed`, `unmap`, `protect`) or to A06
    /// `map_guard`. The launch mappings (segments, stack, guard, challenge) are the
    /// caller's to leave alone; A06 refuses an overlapping mapping. [`Task::exit`]
    /// still destroys the whole space, so anything mapped here and not unmapped is
    /// returned there.
    pub fn space_mut(&mut self) -> &mut AddressSpace<P> {
        &mut self.space
    }
    pub fn handles(&self) -> &Handles {
        &self.handles
    }
    pub fn handles_mut(&mut self) -> &mut Handles {
        &mut self.handles
    }

    /// End the task, on exit or fault alike: close every descriptor in ascending order,
    /// then destroy the address space. A destroy error means A06 found an ownership
    /// violation; the caller must treat it as fatal.
    pub fn exit(
        mut self,
        be: &mut impl Backend,
    ) -> core::result::Result<Exit, tirol_memory::Error> {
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
