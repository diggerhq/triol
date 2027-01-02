//! Prepare one task for user-mode entry: plan and load the program (A12 + C03), map the
//! interpreter separately, map the store, handoff page and stack, and return the entry
//! register state. Nothing runs here; the kernel enters EL0 with [`Entry`].
use crate::handoff::Handoff;
use crate::interp;
use crate::stack;
use crate::store::GuestStore;
use crate::StartError;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use tirol_link_plan::Request;
pub use tirol_linker::LinkProfile;
use tirol_linker::{LoadError, Mapped, Program};
use tirol_memory::{AddressSpace, FrameSource, HwSink, Perm, PhysMem};
use tirol_traps::TrapFrame;

pub const EXIT_IMAGE: &str = "/usr/lib/libSystem.B.dylib";
pub const EXIT_SYMBOL: &str = "_exit";
/// SPSR for the first entry: EL0t, interrupts unmasked, flags clear.
pub const ENTRY_SPSR: u64 = tirol_traps::frame::USER_SPSR;

pub struct LaunchRequest<'a> {
    pub main: &'a str,
    /// Image slides (main included); unlisted images get 0.
    pub slides: &'a [(&'a str, u64)],
    pub interp_slide: u64,
    pub store_va: u64,
    pub handoff_va: u64,
    /// Exclusive top of the stack; one guard page sits below `stack_top - stack_size`.
    pub stack_top: u64,
    pub stack_size: u64,
    pub args: &'a [&'a str],
    pub env: &'a [&'a str],
}

/// Register state for the first EL0 entry. Every register not named here is zero,
/// x18 included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub pc: u64,
    pub sp: u64,
    pub x0: u64,
    pub spsr: u64,
}

impl Entry {
    /// The A07 frame the kernel (B05) installs for the first `eret`: pc, sp and x0 from
    /// the launch, every other general register zero, EL0t.
    pub fn frame(&self) -> TrapFrame {
        let mut f = TrapFrame::new_user(self.pc, self.sp);
        f.x[0] = self.x0;
        f.spsr_el1 = self.spsr;
        f
    }
}

#[derive(Debug)]
pub struct Launched {
    pub program: Program,
    pub interp_path: String,
    pub interp_base: u64,
    pub interp_mapped: Vec<Mapped>,
    pub exit_pc: u64,
    pub store: (u64, u64),
    pub handoff: (u64, u64),
    pub stack: (u64, u64),
    pub guard: (u64, u64),
    pub apple: Vec<String>,
    pub entry: Entry,
}

fn align_up(x: u64, page: u64) -> Option<u64> {
    x.checked_add(page - 1).map(|v| v & !(page - 1))
}

#[allow(clippy::too_many_arguments)]
pub fn launch<const P: usize>(
    store: &GuestStore,
    req: &LaunchRequest<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
) -> Result<Launched, StartError> {
    launch_inner(
        LinkProfile::Strict,
        store,
        req,
        space,
        frames,
        mem,
        hw,
        None,
    )
    .map(|(task, _)| task)
}
/// Select a dependency profile. Signed images remain refused.
pub fn launch_with_profile<const P: usize>(
    profile: LinkProfile,
    store: &GuestStore,
    req: &LaunchRequest<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
) -> Result<Launched, StartError> {
    launch_inner(profile, store, req, space, frames, mem, hw, None).map(|(task, _)| task)
}
pub use tirol_linker::{CsopsError, Identity, PageVerdict, Pending, Report, TaskSlot};
/// K08 preflight for the aliases profile. Retain main task state for the caller.
pub fn launch_verified_aliases<'a, const P: usize>(
    store: &'a GuestStore,
    req: &LaunchRequest<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    report: &mut Report,
) -> Result<(Launched, Pending<'a>), StartError> {
    *report = Report::default();
    let (task, pending) = launch_inner(
        LinkProfile::Aliases,
        store,
        req,
        space,
        frames,
        mem,
        hw,
        Some(report),
    )?;
    Ok((
        task,
        pending.ok_or(StartError::Layout {
            why: "missing enforcement state".to_string(),
        })?,
    ))
}
fn launch_inner<'a, const P: usize>(
    profile: LinkProfile,
    store: &'a GuestStore,
    req: &LaunchRequest<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    report: Option<&mut Report>,
) -> Result<(Launched, Option<Pending<'a>>), StartError> {
    let page = space.granule().size();
    let mem_err = |op: &'static str| move |e| StartError::Memory { op, err: e };
    for (what, va) in [
        ("store", req.store_va),
        ("handoff", req.handoff_va),
        ("stack top", req.stack_top),
        ("stack size", req.stack_size),
        ("interpreter slide", req.interp_slide),
    ] {
        if va % page != 0 || (what == "stack size" && va == 0) {
            return Err(StartError::Layout {
                why: format!("{what} not page aligned"),
            });
        }
    }

    // 1. Plan; the interpreter is resolved before anything is mapped.
    let request = Request {
        main: req.main,
        slides: req.slides,
    };
    let verified_aliases = profile == LinkProfile::Aliases && report.is_some();
    let (plan, resolved_exit) = if verified_aliases {
        tirol_linker::plan_aliases_with_function(store, &request, EXIT_IMAGE, EXIT_SYMBOL)
            .map_err(StartError::Load)?
    } else {
        (
            profile
                .plan(store, &request)
                .map_err(|e| StartError::Load(LoadError::Plan(e)))?,
            None,
        )
    };
    let ie = interp::resolve(plan.dylinker.as_deref(), store)?;
    let shape = if store.verify_interpreter {
        if !verified_aliases {
            return Err(StartError::Layout {
                why: "signed interpreter requires verified aliases".into(),
            });
        }
        interp::signed_shape(ie, page)?
    } else {
        interp::shape(ie)?
    };
    // 2. Program images, fixups applied (C03).
    let (program, pending) = match report {
        Some(out) => tirol_linker::load_c05_enforced_profile(
            profile, &plan, store, space, frames, mem, hw, out,
        )
        .map(|(program, pending)| (program, Some(pending))),
        None => tirol_linker::load_c05_profile(profile, &plan, store, space, frames, mem, hw)
            .map(|program| (program, None)),
    }
    .map_err(StartError::Load)?;

    // 3. Interpreter, mapped on its own at its own slide.
    let mut interp_mapped = Vec::new();
    for (name, vmaddr, vmsize, fileoff, filesize, initprot, maxprot) in &shape.segments {
        if *vmsize == 0 {
            continue;
        }
        let va = vmaddr
            .checked_add(req.interp_slide)
            .ok_or(StartError::Layout {
                why: "interpreter slide overflows".to_string(),
            })?;
        let perm = Perm::from_bits(*initprot as u8).map_err(mem_err("interp perm"))?;
        let max = Perm::from_bits(*maxprot as u8).map_err(mem_err("interp perm"))?;
        if *initprot == 0 {
            return Err(StartError::InterpreterShape {
                path: ie.path.clone(),
                why: "reserved segment",
            });
        }
        space
            .map_zeroed(frames, mem, hw, va, *vmsize, perm, max)
            .map_err(mem_err("interp map"))?;
        let (o, n) = (*fileoff as usize, *filesize as usize);
        let bytes = ie.bytes.get(o..o + n).ok_or(StartError::InterpreterShape {
            path: ie.path.clone(),
            why: "segment bytes outside the image",
        })?;
        space
            .kernel_write(mem, hw, va, bytes)
            .map_err(mem_err("interp copy"))?;
        if store.verify_interpreter {
            let mut buf = [0u8; 512];
            for (i, chunk) in bytes.chunks(512).enumerate() {
                let dst = &mut buf[..chunk.len()];
                space
                    .copy_in(mem, va + (i * 512) as u64, dst)
                    .map_err(mem_err("interpreter readback"))?;
                if dst != chunk {
                    return Err(StartError::InterpreterShape {
                        path: ie.path.clone(),
                        why: "staged interpreter mismatch",
                    });
                }
            }
        }
        interp_mapped.push(Mapped {
            name: name.clone(),
            va,
            len: *vmsize,
            perm: *initprot as u8,
        });
    }
    let interp_base = shape.base + req.interp_slide;
    let interp_entry = interp_base + shape.entry_off;

    // 4. Exit: `_exit` of libSystem when it is loaded, else the startup's raw exit.
    let exit_pc = if let Some(pc) = resolved_exit {
        pc
    } else if program.images.iter().any(|l| l.path == EXIT_IMAGE) {
        program
            .lookup(store, EXIT_IMAGE, EXIT_SYMBOL)
            .map_err(StartError::Load)?
    } else {
        0
    };

    // 5. Read-only store.
    let blob = store.blob();
    let store_len = align_up(blob.len() as u64, page).ok_or(StartError::Layout {
        why: "store too large".to_string(),
    })?;
    space
        .map_zeroed(frames, mem, hw, req.store_va, store_len, Perm::R, Perm::R)
        .map_err(mem_err("store map"))?;
    space
        .kernel_write(mem, hw, req.store_va, &blob)
        .map_err(mem_err("store copy"))?;

    // 6. Stack with a guard page below, and the argument block at its top.
    let stack_lo = req
        .stack_top
        .checked_sub(req.stack_size)
        .ok_or(StartError::Layout {
            why: "stack below zero".to_string(),
        })?;
    let guard = (
        stack_lo.checked_sub(page).ok_or(StartError::Layout {
            why: "no room for the stack guard".to_string(),
        })?,
        page,
    );
    space
        .map_guard(guard.0, guard.1)
        .map_err(mem_err("stack guard"))?;
    space
        .map_zeroed(
            frames,
            mem,
            hw,
            stack_lo,
            req.stack_size,
            Perm::RW,
            Perm::RW,
        )
        .map_err(mem_err("stack map"))?;
    let mut apple = alloc::vec![
        format!("executable_path={}", req.main),
        format!("tirol_store=0x{:x}", req.store_va),
    ];
    if verified_aliases {
        // pthread uses the guard-inclusive reservation to track the stack
        // allocation, but reports only the usable bytes as its stack size.
        apple.push(format!(
            "main_stack={:#x},{:#x},{:#x},{:#x}",
            req.stack_top,
            req.stack_size,
            guard.0,
            req.stack_top - guard.0
        ));
    }
    let apple_ref: Vec<&str> = apple.iter().map(|s| s.as_str()).collect();
    let block = stack::build(req.stack_top, req.args, req.env, &apple_ref)?;
    if block.sp < stack_lo + page {
        return Err(StartError::Args {
            why: "argument block leaves less than a page of stack",
            what: "block",
        });
    }
    space
        .kernel_write(mem, hw, block.sp, &block.bytes)
        .map_err(mem_err("stack copy"))?;

    // 7. Handoff page.
    let main = &program.images[0];
    let inits: Vec<u64> = program.init_order.iter().map(|&(_, pc)| pc).collect();
    let images: Vec<(u64, u64)> = program.images.iter().map(|l| (l.base, l.slide)).collect();
    let mut h = Handoff {
        page_size: page,
        main_header: main.base,
        main_entry: program.entry_pc,
        interp_header: interp_base,
        exit_pc,
        store_va: req.store_va,
        store_size: blob.len() as u64,
        stack_block: block.sp,
        inits: &inits,
        images: &images,
        main_path: req.main,
        interp_path: &ie.path,
    }
    .encode_with_tlv(
        &crate::tlv::registrations(&plan, &program, store, verified_aliases.then_some(&request))?,
        verified_aliases && store.wide_init,
    )
    .ok_or(StartError::Layout {
        why: "handoff does not fit one page".to_string(),
    })?;
    if verified_aliases {
        if let Some(lookup) =
            crate::dyld::extend(&mut h, &plan, store, page, &request, |va, width| {
                let mut bytes = [0; 8];
                space.copy_in(mem, va, &mut bytes[..width]).ok()?;
                Some(u64::from_le_bytes(bytes))
            })?
        {
            let mut current = [0; 8];
            space
                .copy_in(mem, lookup.slot, &mut current)
                .map_err(mem_err("libdyld lookup slot"))?;
            if current != [0; 8] {
                return Err(StartError::Layout {
                    why: "occupied libdyld lookup slot".into(),
                });
            }
            if let Some(cell) = lookup.header_cell {
                space
                    .kernel_write(mem, hw, cell, &main.base.to_le_bytes())
                    .map_err(mem_err("libdyld program header"))?;
            }
        }
    }
    space
        .map_zeroed(frames, mem, hw, req.handoff_va, page, Perm::R, Perm::R)
        .map_err(mem_err("handoff map"))?;
    space
        .kernel_write(mem, hw, req.handoff_va, &h)
        .map_err(mem_err("handoff copy"))?;

    Ok((
        Launched {
            program,
            interp_path: ie.path.clone(),
            interp_base,
            interp_mapped,
            exit_pc,
            store: (req.store_va, blob.len() as u64),
            handoff: (req.handoff_va, h.len() as u64),
            stack: (stack_lo, req.stack_top),
            guard,
            apple,
            entry: Entry {
                pc: interp_entry,
                sp: block.sp,
                x0: req.handoff_va,
                spsr: ENTRY_SPSR,
            },
        },
        pending,
    ))
}

/// Prepare a protected launch. Resolve the guard in the actual slid libSystem,
/// never from a caller-supplied address. On error the caller must destroy the
/// unpublished address space, just as for a failed ordinary launch.
pub fn launch_protected<const P: usize>(
    store: &GuestStore,
    req: &LaunchRequest<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    initialize: impl FnOnce(&mut u64) -> Result<(), StartError>,
) -> Result<Launched, StartError> {
    protected_inner(store, req, space, frames, mem, hw, initialize, None).map(|(task, _)| task)
}
pub fn launch_protected_enforced<'a, const P: usize>(
    store: &'a GuestStore,
    req: &LaunchRequest<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    initialize: impl FnOnce(&mut u64) -> Result<(), StartError>,
    report: &mut Report,
) -> Result<(Launched, Pending<'a>), StartError> {
    *report = Report::default();
    let (task, pending) =
        protected_inner(store, req, space, frames, mem, hw, initialize, Some(report))?;
    Ok((
        task,
        pending.ok_or(StartError::Layout {
            why: "missing enforcement state".to_string(),
        })?,
    ))
}
fn protected_inner<'a, const P: usize>(
    store: &'a GuestStore,
    req: &LaunchRequest<'_>,
    space: &mut AddressSpace<P>,
    frames: &mut impl FrameSource,
    mem: &mut impl PhysMem,
    hw: &mut impl HwSink,
    initialize: impl FnOnce(&mut u64) -> Result<(), StartError>,
    report: Option<&mut Report>,
) -> Result<(Launched, Option<Pending<'a>>), StartError> {
    let (task, pending) = launch_inner(
        LinkProfile::Strict,
        store,
        req,
        space,
        frames,
        mem,
        hw,
        report,
    )?;
    let va = task
        .program
        .lookup(store, EXIT_IMAGE, "___stack_chk_guard")
        .map_err(StartError::Load)?;
    let invalid = || StartError::Layout {
        why: "invalid stack guard slot".to_string(),
    };
    let end = va.checked_add(8).ok_or_else(invalid)?;
    if va % 8 != 0
        || !task.program.images.iter().any(|image| {
            image.path == EXIT_IMAGE
                && image.mapped.iter().any(|seg| {
                    seg.name == "__DATA"
                        && seg.perm == Perm::RW.bits()
                        && va >= seg.va
                        && seg
                            .va
                            .checked_add(seg.len)
                            .is_some_and(|limit| end <= limit)
                })
        })
    {
        return Err(invalid());
    }
    let mut bytes = [0; 8];
    space.copy_in(mem, va, &mut bytes).map_err(|_| invalid())?;
    if bytes != [0; 8] {
        return Err(invalid());
    }
    let mut guard = 0;
    initialize(&mut guard)?;
    if guard == 0 {
        return Err(invalid());
    }
    space
        .copy_out(mem, va, &guard.to_le_bytes())
        .map_err(|_| invalid())?;
    space.copy_in(mem, va, &mut bytes).map_err(|_| invalid())?;
    if bytes != guard.to_le_bytes() {
        return Err(invalid());
    }
    Ok((task, pending))
}
