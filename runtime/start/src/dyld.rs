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
    let events = objc_events(plan, store)?;
    h.push((events.len() / 3) as u8);
    h.extend_from_slice(&events);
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

// Include images without constructors. Rebuild the dependency walk from the
// checked plan, and require its constructor projection to agree with A12.
fn objc_events(plan: &LinkPlan, store: &GuestStore) -> Result<Vec<u8>, StartError> {
    fn visit(i: usize, deps: &[Vec<usize>], seen: &mut [bool], order: &mut Vec<usize>) {
        if core::mem::replace(&mut seen[i], true) {
            return;
        }
        for &j in &deps[i] {
            visit(j, deps, seen, order);
        }
        order.push(i);
    }
    let n = plan.images.len();
    let mut deps = alloc::vec![Vec::new(); n];
    for (i, image) in plan.images.iter().enumerate() {
        for dep in &image.deps {
            let Some(j) = dep.image else { continue };
            if dep.kind == "upward" {
                deps[j].push(i);
            } else {
                deps[i].push(j);
            }
        }
    }
    deps[0].extend(1..n);
    let mut order = Vec::new();
    visit(0, &deps, &mut alloc::vec![false; n], &mut order);
    let mut events = Vec::new();
    let mut cursor = 0;
    for i in order {
        let entry = store.entry(&plan.images[i].path).ok_or_else(bad)?;
        let image = macho::parse(&entry.bytes).map_err(|_| bad())?;
        let first = cursor;
        while plan.init_order.get(cursor).is_some_and(|v| v.0 == i) {
            cursor += 1;
        }
        if image
            .sections
            .iter()
            .any(|s| s.segname.starts_with(b"__DATA") && s.sectname == *b"__objc_imageinfo")
        {
            events.push(u8::try_from(i).map_err(|_| bad())?);
            events.push(u8::try_from(first).map_err(|_| bad())?);
            events.push(u8::try_from(cursor).map_err(|_| bad())?);
        }
    }
    if cursor != plan.init_order.len() {
        return Err(bad());
    }
    Ok(events)
}
