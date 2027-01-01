//! Minimal failing example for K02 (`kernel/machvm`), owner K02.
//!
//! dyld maps each image with one anonymous RW `mmap`, then `mprotect`s its `__TEXT` to R-X and its
//! `__LINKEDIT` to R. Each image therefore leaves three map entries. K02 caps a map at
//! `MAX_ENTRIES` (32), so the clip for the 11th image in an otherwise empty map is refused with
//! `KERN_RESOURCE_SHORTAGE`. On the real kernel the map also holds dyld itself, its store,
//! handoff and stack, so L02's positive fixtures hit the cap at their 8th image.
#[path = "../../../../kernel/machvm/tests/common/mod.rs"]
mod common;
use common::*;
use tirol_machvm::abi::*;
use tirol_machvm::vm::MAX_ENTRIES;
use tirol_machvm::{Fail, MapId};

/// One dyld-shaped image: __TEXT, __DATA, __LINKEDIT, one page each.
fn load_image(w: &mut World, map: MapId, i: u64) -> Result<(), Fail> {
    let base = LO + i * 4 * PAGE;
    call!(*w, allocate, map, base, 3 * PAGE, VM_FLAGS_FIXED)?;
    call!(
        *w,
        protect,
        map,
        base,
        PAGE,
        false,
        VM_PROT_READ | VM_PROT_EXECUTE
    )?;
    call!(*w, protect, map, base + 2 * PAGE, PAGE, false, VM_PROT_READ)
}

fn images_until_refusal(n: u64) -> Result<(), (u64, Fail)> {
    let mut w = world();
    let map = w.map(1);
    (0..n).try_for_each(|i| load_image(&mut w, map, i).map_err(|e| (i, e)))
}

#[test]
fn control_ten_images_fit() {
    assert_eq!(MAX_ENTRIES, 32);
    assert_eq!(images_until_refusal(10), Ok(()));
}

/// Fails today. Passes once K02 lifts the cap (or makes entries dynamic).
#[test]
#[ignore = "blocked on K02 MAX_ENTRIES; `cargo test -- --ignored` shows the failure"]
fn twelve_images_fit() {
    assert_eq!(images_until_refusal(12), Ok(()));
}

/// Pins the current refusal so the report stays true: the 11th image (index 10) fails its
/// __TEXT clip with KERN_RESOURCE_SHORTAGE.
#[test]
fn eleventh_image_is_refused_today() {
    assert_eq!(
        images_until_refusal(12),
        Err((10, Fail::Kern(KERN_RESOURCE_SHORTAGE)))
    );
}
