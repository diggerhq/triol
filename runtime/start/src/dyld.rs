//! Verified startup metadata for the legacy libdyld lookup interface.
use crate::{GuestStore, StartError};
use alloc::vec::Vec;
use tirol_link_plan::{macho, LinkPlan, Store};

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

pub(crate) struct Lookup {
    pub slot: u64,
    pub header_cell: Option<u64>,
}

pub(crate) fn extend(
    h: &mut Vec<u8>,
    plan: &LinkPlan,
    store: &GuestStore,
    page: u64,
    request: &tirol_link_plan::Request<'_>,
    mut read: impl FnMut(u64, usize) -> Option<u64>,
) -> Result<Option<Lookup>, StartError> {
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
    // Old providers without program variables retain the local startup block.
    // Resolve all four exports against the same immutable closure as the GOTs.
    let mut globals = Vec::new();
    for (name, width) in [
        ("_NXArgc", 4u64),
        ("_NXArgv", 8),
        ("_environ", 8),
        ("___progname", 8),
    ] {
        let (checked, result) =
            tirol_link_plan::plan_with_lookup(store, request, PROVIDER, name).map_err(|_| bad())?;
        if checked != *plan {
            return Err(bad());
        }
        let Some((owner, va)) = result else { continue };
        let addr = va.checked_sub(provider.slide).ok_or_else(bad)?;
        let end = addr.checked_add(width).ok_or_else(bad)?;
        let mut overlaps = image
            .sections
            .iter()
            .filter(|s| s.size != 0 && s.addr < end && addr < s.addr + s.size);
        let data = overlaps.next().ok_or_else(bad)?;
        let seg = &image.segments[data.segment];
        if owner != index
            || va % width != 0
            || overlaps.next().is_some()
            || addr < data.addr
            || end > data.addr + data.size
            || seg.name() != "__DATA"
            || seg.initprot != 3
            || !matches!(
                data.name().as_str(),
                "__DATA,__data" | "__DATA,__bss" | "__DATA,__common"
            )
            || !matches!(data.ty, 0 | 1)
            || plan
                .fixups
                .iter()
                .any(|f| f.image == index && f.addr < va + width && va < f.addr + 8)
            || globals.iter().any(|&(a, n)| a < va + width && va < a + n)
            || read(va, width as usize) != Some(0)
        {
            return Err(bad());
        }
        globals.push((va, width));
    }
    // The LP64 ProgramVars record follows the two legacy dyld words.
    // Compare relocated pointers, never follow addresses supplied by the record.
    let header_cell = match section.size {
        16 => None,
        56 => {
            let mh = slot + 8;
            if globals.len() != 4
                || read(mh, 8) != Some(0)
                || plan
                    .fixups
                    .iter()
                    .any(|f| f.image == index && f.addr.abs_diff(mh) < 8)
                || globals
                    .iter()
                    .enumerate()
                    .any(|(i, &(va, _))| read(mh + 8 * (i as u64 + 1), 8) != Some(va))
            {
                return Err(bad());
            }
            Some(mh)
        }
        _ => return Err(bad()),
    };
    if !globals.is_empty() {
        if globals.len() != 4 {
            return Err(bad());
        }
        h[12] |= 8;
        for (va, _) in globals {
            h.extend_from_slice(&va.to_le_bytes());
        }
    }
    let events = objc_events(plan, store)?;
    h.push((events.len() / 3) as u8);
    h.extend_from_slice(&events);
    for img in &plan.images {
        h.extend_from_slice(img.path.as_bytes());
        h.push(0);
    }
    finish(h, page, plan.init_order.len())?;
    Ok(Some(Lookup { slot, header_cell }))
}

// The expanded CPU handoff must leave the final word for TASK_DYLD_INFO.
// Check after appending all paths and events, before installing any globals.
fn finish(h: &mut [u8], page: u64, constructors: usize) -> Result<(), StartError> {
    let reserved = if constructors > crate::handoff::MAX_INIT {
        8
    } else {
        0
    };
    if h.len() as u64 > page.saturating_sub(reserved) {
        return Err(bad());
    }
    let len = h.len() as u32;
    h[8..12].copy_from_slice(&len.to_le_bytes());
    h[12] |= FLAG_LOOKUP;
    Ok(())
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
        let image = macho::parse_dependency(&entry.bytes, i != 0 && store.cpu_frames())
            .map_err(|_| bad())?;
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

#[test]
fn expanded_lookup_reserves_dyld_info_word() {
    let mut page = [0u8; 16384];
    finish(&mut page[..16376], 16384, 80).unwrap();
    assert_eq!(u32::from_le_bytes(page[8..12].try_into().unwrap()), 16376);
    assert!(finish(&mut page[..16377], 16384, 65).is_err());
    finish(&mut page, 16384, 64).unwrap();
}
