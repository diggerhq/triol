//! Pre-integration adapter: feeds C05's argument block and handoff into a task that B05
//! launched with its fixed v0 layout (one static image, one stack page, one read-only
//! challenge page, x0 = challenge, x1 = 16). Test-only, not part of C05's runtime.
//!
//! B05 gives no mutable access to the task's address space, so the adapter adds no
//! mappings. It writes into the two pages B05 already owns: the argument block at the top
//! of the stack page and the handoff in the challenge page, which stays read-only to EL0.
//! It then sets the frame through C05's [`tirol_start::Entry::frame`]. Anything that
//! needs more (interpreter, dylibs, store, a larger stack) needs the B05 extension
//! proposed in PR 41.
#![no_std]
#![forbid(unsafe_code)]
use tirol_memory::PhysMem;
use tirol_start::{stack, Entry};
use tirol_tasks::{Config, Task};

#[derive(Debug, PartialEq, Eq)]
pub enum AdaptError {
    /// The argument block does not fit B05's single stack page.
    StackTooSmall {
        need: u64,
        have: u64,
    },
    /// The handoff does not fit B05's challenge page.
    HandoffTooLarge {
        need: u64,
        have: u64,
    },
    /// C05's own bounds refused the arguments.
    Args(&'static str),
    /// A B05 page was not where `cfg` says.
    Unmapped(u64),
    Memory,
}

/// Rewrites B05's v0 entry into C05's: sp = argument block, x0 = handoff, every other
/// register zero. Checks everything before writing anything.
pub fn seed<const P: usize>(
    task: &mut Task<P>,
    mem: &mut impl PhysMem,
    cfg: &Config,
    page: u64,
    args: &[&str],
    env: &[&str],
    apple: &[&str],
    handoff: &[u8],
) -> Result<Entry, AdaptError> {
    let blk =
        stack::build(cfg.stack_top, args, env, apple).map_err(|e| AdaptError::Args(e.reason()))?;
    let need = cfg.stack_top - blk.sp;
    if need > page {
        return Err(AdaptError::StackTooSmall { need, have: page });
    }
    if handoff.len() as u64 > page {
        return Err(AdaptError::HandoffTooLarge {
            need: handoff.len() as u64,
            have: page,
        });
    }
    let stack_page = cfg.stack_top - page;
    let (stack_pa, _) = task
        .space()
        .translate(stack_page)
        .ok_or(AdaptError::Unmapped(stack_page))?;
    let (chal_pa, _) = task
        .space()
        .translate(cfg.challenge_va)
        .ok_or(AdaptError::Unmapped(cfg.challenge_va))?;
    // A handoff header alone (128 bytes) covers B05's 16 challenge bytes.
    mem.write(chal_pa, handoff)
        .map_err(|_| AdaptError::Memory)?;
    mem.write(stack_pa + (blk.sp - stack_page), &blk.bytes)
        .map_err(|_| AdaptError::Memory)?;
    let entry = Entry {
        pc: task.frame().elr_el1,
        sp: blk.sp,
        x0: cfg.challenge_va,
        spsr: tirol_start::launch::ENTRY_SPSR,
    };
    *task.frame_mut() = entry.frame();
    Ok(entry)
}
