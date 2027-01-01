//! The launcher's own plan checks. A05 already validated the file; these checks repeat
//! what matters for mapping against facts A05 cannot know (window, granule, reserved
//! pages, budget, the bytes actually passed) and do not rely on A05 being right.
use crate::{Config, SegmentPlan};
use tirol_image::Segment;
use tirol_memory::{Granule, Perm};

/// Why a launch was refused before any allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    /// The frame source granule is not the v0 16 KiB page.
    Granule,
    /// Stack, guard or challenge page is unaligned, outside the window or overlapping.
    Reserved,
    /// No segments, or more than the A05 maximum.
    Segments,
    /// Segment `n` is unaligned, empty, wraps or leaves the window.
    Extent(u8),
    /// Segment `n` overlaps an earlier segment or a reserved page.
    Overlap(u8),
    /// Segment `n`'s file bytes are not inside the image actually passed, or exceed its memory size.
    File(u8),
    /// Segment `n`'s permissions are not a valid pair (unknown bits, initial above maximum, W+X,
    /// W or X without R).
    Perm(u8),
    /// The PC is not an aligned, initialized instruction in an initially executable segment.
    Entry,
    /// The launch needs more pages than the budget or the address-space table allows.
    Budget,
    /// The PID is not positive.
    Pid,
}

/// Check a plan from A05 against the image bytes it came from and the launch layout.
/// `slots` is the capacity `P` of the address space the launch will build.
pub fn check(
    plan: &SegmentPlan,
    image_len: u64,
    cfg: &Config,
    granule: Granule,
    slots: usize,
) -> Result<(), Reject> {
    check_segments(plan.pc(), plan.segments(), image_len, cfg, granule, slots)
}

/// [`check`] on raw parts, so hostile plans A05 would never produce can be tested.
pub fn check_segments(
    pc: u64,
    segs: &[Segment],
    image_len: u64,
    cfg: &Config,
    granule: Granule,
    slots: usize,
) -> Result<(), Reject> {
    if granule != Granule::K16 {
        return Err(Reject::Granule);
    }
    let page = granule.size();
    let reserved = reserved(cfg, granule)?;
    if segs.is_empty() || segs.len() > tirol_image::MAX_SEGMENTS {
        return Err(Reject::Segments);
    }
    let mut pages = 2u64; // stack page and challenge page; the guard takes a slot, not a frame
    for (i, s) in segs.iter().enumerate() {
        let n = i as u8;
        let end = granule
            .span(s.va, s.memory_size)
            .map_err(|_| Reject::Extent(n))?;
        if s.va < cfg.window.lo || end > cfg.window.hi {
            return Err(Reject::Extent(n));
        }
        let file_end = s
            .file_offset
            .checked_add(s.file_size)
            .ok_or(Reject::File(n))?;
        if file_end > image_len || s.file_size > s.memory_size {
            return Err(Reject::File(n));
        }
        perms(s).map_err(|_| Reject::Perm(n))?;
        let hit = segs[..i]
            .iter()
            .any(|o| s.va < o.va + o.memory_size && o.va < end)
            || reserved.iter().any(|&r| s.va < r + page && r < end);
        if hit {
            return Err(Reject::Overlap(n));
        }
        pages = pages
            .checked_add(s.memory_size >> granule.shift())
            .ok_or(Reject::Budget)?;
    }
    let entry_ok = pc % 4 == 0
        && segs.iter().any(|s| {
            s.initial & 4 != 0
                && pc >= s.va
                && pc - s.va < s.file_size
                && s.file_size - (pc - s.va) >= 4
        });
    if !entry_ok {
        return Err(Reject::Entry);
    }
    // One extra slot for the guard page.
    if pages > cfg.max_pages as u64 || pages + 1 > slots as u64 {
        return Err(Reject::Budget);
    }
    Ok(())
}

/// Initial and maximum protections as A06 permissions; initial must lie within maximum.
pub(crate) fn perms(s: &Segment) -> Result<(Perm, Perm), ()> {
    let bits = |b: u32| u8::try_from(b).ok().and_then(|b| Perm::from_bits(b).ok());
    let (init, max) = (bits(s.initial).ok_or(())?, bits(s.maximum).ok_or(())?);
    if !init.within(max) {
        return Err(());
    }
    Ok((init, max))
}

/// The stack, guard and challenge pages, in that order, checked against the window and
/// each other.
pub(crate) fn reserved(cfg: &Config, g: Granule) -> Result<[u64; 3], Reject> {
    let page = g.size();
    let w = cfg.window;
    if !g.is_aligned(cfg.stack_top) || !g.is_aligned(cfg.challenge_va) {
        return Err(Reject::Reserved);
    }
    let stack = cfg.stack_top.checked_sub(page).ok_or(Reject::Reserved)?;
    let guard = stack.checked_sub(page).ok_or(Reject::Reserved)?;
    let chal = cfg.challenge_va;
    let inside = |va: u64| va >= w.lo && va.checked_add(page).is_some_and(|e| e <= w.hi);
    if !(inside(stack) && inside(guard) && inside(chal)) || chal == stack || chal == guard {
        return Err(Reject::Reserved);
    }
    Ok([stack, guard, chal])
}
