//! L02-3-1: the map entry bound. dyld leaves three entries per image (one RW mapping, then
//! `__TEXT` clipped to R-X and `__LINKEDIT` to R), so a dyld process needs far more than K02's
//! first 32. The bound is `MAX_ENTRIES` (256), one pool shared by every map of a `Vm`.
mod common;
use common::*;
use tirol_machvm::abi::*;
use tirol_machvm::vm::MAX_ENTRIES;
use tirol_machvm::{Fail, MapId};

const RW: u32 = VM_PROT_READ | VM_PROT_WRITE;
const RX: u32 = VM_PROT_READ | VM_PROT_EXECUTE;
const R: u32 = VM_PROT_READ;
const FIXED: u32 = VM_FLAGS_FIXED;
const ANY: u32 = VM_FLAGS_ANYWHERE;

/// Every entry of `map` as `(start, size, protection, max_protection)`, walked with `region`.
fn layout(w: &World, map: MapId) -> Vec<(u64, u64, u32, u32)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Ok(r) = w.vm.region(map, at) {
        out.push((r.start, r.size, r.protection, r.max_protection));
        at = r.start + r.size;
    }
    out
}

fn shortage<T: std::fmt::Debug>(r: Result<T, Fail>) {
    assert_eq!(
        r.map(|_| ()),
        Err(Fail::Kern(KERN_RESOURCE_SHORTAGE)),
        "expected KERN_RESOURCE_SHORTAGE"
    );
}

/// One dyld-shaped image at `base`: an RW mapping of three pages, then `__TEXT` to R-X and
/// `__LINKEDIT` to R. Three entries.
fn image(w: &mut World, map: MapId, base: u64) {
    call!(*w, allocate, map, base, 3 * PAGE, FIXED).unwrap();
    call!(*w, protect, map, base, PAGE, false, RX).unwrap();
    call!(*w, protect, map, base + 2 * PAGE, PAGE, false, R).unwrap();
}

fn image_layout(base: u64) -> [(u64, u64, u32, u32); 3] {
    [
        (base, PAGE, RX, VM_PROT_ALL),
        (base + PAGE, PAGE, RW, VM_PROT_ALL),
        (base + 2 * PAGE, PAGE, R, VM_PROT_ALL),
    ]
}

#[test]
fn positive_forty_images_plus_dyld_store_handoff_and_stack_fit_in_one_map() {
    const IMAGES: u64 = 40;
    let mut w = world();
    let m = w.map(1);
    let base = w.live();
    let mut want = Vec::new();

    // dyld itself, mapped like any image.
    let dyld = LO;
    image(&mut w, m, dyld);
    want.extend(image_layout(dyld));
    // The guest image store: written, then read-only.
    let store = LO + 4 * PAGE;
    call!(w, allocate, m, store, 2 * PAGE, FIXED).unwrap();
    w.user_write(m, store, b"store").unwrap();
    call!(w, protect, m, store, 2 * PAGE, false, R).unwrap();
    want.push((store, 2 * PAGE, R, VM_PROT_ALL));
    // The handoff block, by `mach_vm_map` with no object.
    let handoff = LO + 7 * PAGE;
    let got = call!(
        w,
        map_entry,
        m,
        handoff,
        PAGE,
        0,
        FIXED,
        None,
        0,
        false,
        R,
        R,
        VM_INHERIT_COPY
    )
    .unwrap();
    assert_eq!(got, handoff);
    want.push((handoff, PAGE, R, R));
    // 40 images, one guard page apart.
    let first = LO + 16 * PAGE;
    for i in 0..IMAGES {
        let b = first + i * 4 * PAGE;
        image(&mut w, m, b);
        want.extend(image_layout(b));
    }
    // The stack, anywhere, at the top of the window.
    let stack = call!(w, allocate, m, HI - 4 * PAGE, 4 * PAGE, ANY).unwrap();
    assert_eq!(stack, HI - 4 * PAGE);
    want.push((stack, 4 * PAGE, RW, VM_PROT_ALL));

    let got = layout(&w, m);
    assert_eq!(got.len(), 3 * IMAGES as usize + 6);
    assert_eq!(got, want, "every entry where dyld put it");
    // The entries are real: EL0 sees the store and can use the last image's data and the stack.
    assert_eq!(w.user_read(m, store, 5).unwrap(), b"store");
    let last = first + (IMAGES - 1) * 4 * PAGE;
    w.user_write(m, last + PAGE, b"d").unwrap();
    w.user_write(m, stack, b"s").unwrap();
    assert_eq!(w.user_read(m, last + PAGE, 1).unwrap(), b"d");
    // Teardown returns everything.
    call!(w, map_destroy, m).unwrap();
    assert_eq!(w.vm.live_objects(), 0);
    assert_eq!(w.vm.resident_frames(), 0);
    assert_eq!(w.live(), (base.0, base.1 - 1), "map's root table freed too");
}

#[test]
fn negative_past_the_entry_bound_vm_map_is_resource_shortage_and_the_map_is_unchanged() {
    const { assert!(MAX_ENTRIES >= 256) };
    let mut w = world();
    let a = w.map(1);
    let b = w.map(2);
    // One region, then R on every other page: each protect adds two entries.
    let pages = MAX_ENTRIES as u64 + 64;
    let va = call!(w, allocate, a, 0, pages * PAGE, ANY).unwrap();
    let mut k = 1;
    while layout(&w, a).len() + 2 <= MAX_ENTRIES {
        call!(w, protect, a, va + k * PAGE, PAGE, false, R).unwrap();
        k += 2;
    }
    assert_eq!(layout(&w, a).len(), MAX_ENTRIES - 1);
    // A protect that needs two more clips does not fit; one that needs one does.
    let before = layout(&w, a);
    shortage(call!(w, protect, a, va + k * PAGE, PAGE, false, R));
    assert_eq!(
        layout(&w, a),
        before,
        "refused protect left the map unchanged"
    );
    call!(w, protect, a, va + k * PAGE, (pages - k) * PAGE, false, R).unwrap();
    let full = layout(&w, a);
    assert_eq!(full.len(), MAX_ENTRIES, "the map holds exactly the bound");

    // Full: vm_allocate, vm_map (anonymous and from a memory entry) are refused in this map
    // and in the other map, which shares the pool, and nothing changes.
    let objects = w.vm.live_objects();
    shortage(call!(w, allocate, a, 0, PAGE, ANY));
    shortage(call!(
        w,
        map_entry,
        a,
        0,
        PAGE,
        0,
        ANY,
        None,
        0,
        false,
        RW,
        VM_PROT_ALL,
        VM_INHERIT_COPY
    ));
    let (h, _) = call!(w, make_memory_entry, a, PAGE, va, VM_PROT_DEFAULT).unwrap();
    shortage(call!(
        w,
        map_entry,
        a,
        0,
        PAGE,
        0,
        ANY,
        Some(h),
        0,
        false,
        RW,
        RW,
        VM_INHERIT_SHARE
    ));
    shortage(call!(w, allocate, b, 0, PAGE, ANY));
    // An overwrite inside one entry would need two clips plus the new entry.
    shortage(call!(
        w,
        allocate,
        a,
        va + PAGE,
        PAGE,
        FIXED | VM_FLAGS_OVERWRITE
    ));
    assert_eq!(layout(&w, a), full, "refused calls left the map unchanged");
    assert_eq!(layout(&w, b), vec![]);
    assert_eq!(w.vm.live_objects(), objects, "no object leaked");
    // A call that needs no new entry still works.
    call!(w, protect, a, va, PAGE, false, R).unwrap();
    call!(w, entry_release, h).unwrap();

    // Freeing one entry makes room for exactly one.
    call!(w, deallocate, a, va + 2 * PAGE, PAGE).unwrap();
    let x = call!(w, allocate, b, 0, PAGE, ANY).unwrap();
    shortage(call!(w, allocate, b, 0, PAGE, ANY));
    w.user_write(b, x, b"b").unwrap();
    call!(w, map_destroy, a).unwrap();
    call!(w, map_destroy, b).unwrap();
    assert_eq!(w.vm.live_objects(), 0);
    assert_eq!(w.vm.resident_frames(), 0);
}
