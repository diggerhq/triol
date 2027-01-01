//! Verified startup metadata for the legacy libdyld lookup interface.
use crate::{GuestStore, StartError};
use alloc::vec::Vec;
use tirol_link_plan::{macho, LinkPlan};

const PROVIDER: &str = "/usr/lib/system/libdyld.dylib";
const FLAG_LOOKUP: u8 = 4;

fn bad() -> StartError {
    StartError::Layout {
        why: "invalid libdyld lookup metadata".into(),
    }
}

// The planner has already parsed the main Mach header and command bounds.
fn platform(bytes: &[u8]) -> Option<u32> {
    let word = |p: usize| Some(u32::from_le_bytes(bytes.get(p..p + 4)?.try_into().ok()?));
    let mut at = 32;
    let mut found = None;
    for _ in 0..word(16)? {
        let size = word(at + 4)? as usize;
        let value = match word(at)? {
            macho::LC_BUILD_VERSION if size >= 24 => Some(word(at + 8)?),
            macho::LC_VERSION_MIN_MACOSX if size >= 16 => Some(1),
            _ => None,
        };
        if let Some(v) = value {
            if v == 0 || found.replace(v).is_some() {
                return None;
            }
        }
        at = at.checked_add(size)?;
    }
    found
}

pub(crate) fn extend(
    h: &mut Vec<u8>,
    plan: &LinkPlan,
    store: &GuestStore,
    page: u64,
) -> Result<Option<u64>, StartError> {
    let Some((index, provider)) = plan
        .images
        .iter()
        .enumerate()
        .find(|(_, img)| img.path == PROVIDER)
    else {
        return Ok(None);
    };
    let entry = store.entry(PROVIDER).ok_or_else(bad)?;
    let image = macho::parse(&entry.bytes).map_err(|_| bad())?;
    let mut sections = image
        .sections
        .iter()
        .filter(|s| s.name() == "__DATA,__dyld");
    let Some(section) = sections.next() else {
        return Ok(None);
    };
    let segment = &image.segments[section.segment];
    let slot = section
        .addr
        .checked_add(provider.slide)
        .and_then(|a| a.checked_add(8))
        .ok_or_else(bad)?;
    if sections.next().is_some()
        || image.id != Some(PROVIDER)
        || segment.name() != "__DATA"
        || segment.initprot != 3
        || section.ty != 0
        || section.size < 16
        || slot % 8 != 0
        || section.addr - segment.vmaddr + section.size > segment.filesize
        || image.sections.iter().any(|s| {
            !core::ptr::eq(s, section)
                && s.size > 0
                && s.addr < section.addr + section.size
                && section.addr < s.addr + s.size
        })
        || plan
            .fixups
            .iter()
            .any(|f| f.image == index && f.addr.abs_diff(slot) < 8)
    {
        return Err(bad());
    }
    let main = store.entry(&plan.images[0].path).ok_or_else(bad)?;
    let platform = platform(&main.bytes).ok_or_else(bad)?;
    h.extend_from_slice(&slot.to_le_bytes());
    h.extend_from_slice(&platform.to_le_bytes());
    for img in &plan.images {
        h.extend_from_slice(img.path.as_bytes());
        h.push(0);
    }
    if h.len() as u64 > page {
        return Err(bad());
    }
    let len = h.len() as u32;
    h[8..12].copy_from_slice(&len.to_le_bytes());
    h[12] |= FLAG_LOOKUP;
    Ok(Some(slot))
}
