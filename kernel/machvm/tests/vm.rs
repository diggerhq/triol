mod common;
use common::*;
use tirol_machvm::abi::*;
use tirol_machvm::{valid_tag, Access, Fail, Fault, MapId};
use tirol_mmu::desc::Prot;

fn kr<T: std::fmt::Debug>(r: Result<T, Fail>) -> u32 {
    match r {
        Err(Fail::Kern(k)) => k,
        other => panic!("expected kern_return, got {other:?}"),
    }
}
fn unsup<T: std::fmt::Debug>(r: Result<T, Fail>) -> &'static str {
    match r {
        Err(Fail::Unsupported(w)) => {
            assert!(valid_tag(w), "{w}");
            w
        }
        other => panic!("expected unsupported, got {other:?}"),
    }
}
fn bad_access(code: u32, va: u64) -> Fault {
    Fault::Exception {
        exception: EXC_BAD_ACCESS,
        code,
        subcode: va,
    }
}

const ANY: u32 = VM_FLAGS_ANYWHERE;

fn two() -> (World, MapId, MapId) {
    let mut w = world();
    let a = w.map(1);
    let b = w.map(2);
    (w, a, b)
}

#[test]
fn positive_two_tasks_share_a_memory_entry_and_see_each_others_writes() {
    let (mut w, a, b) = two();
    let va = call!(w, allocate, a, 0, 2 * PAGE, ANY).unwrap();
    assert_eq!(va, LO, "first fit from the bottom of the window");
    // Lazy: nothing is resident before the first touch.
    assert_eq!(w.leaf(1, va), None);
    w.user_write(a, va + 8, b"from A").unwrap();
    let (h, size) = call!(w, make_memory_entry, a, 2 * PAGE, va, VM_PROT_DEFAULT).unwrap();
    assert_eq!(size, 2 * PAGE);
    let vb = call!(
        w,
        map_entry,
        b,
        0,
        2 * PAGE,
        0,
        ANY,
        Some(h),
        0,
        false,
        VM_PROT_DEFAULT,
        VM_PROT_DEFAULT,
        VM_INHERIT_SHARE
    )
    .unwrap();
    assert_eq!(w.user_read(b, vb + 8, 6).unwrap(), b"from A");
    w.user_write(b, vb + PAGE + 3, b"from B").unwrap();
    assert_eq!(w.user_read(a, va + PAGE + 3, 6).unwrap(), b"from B");
    // One frame, mapped writable in both tables.
    for p in [0, PAGE] {
        let (pa_a, pr_a) = w.leaf(1, va + p).unwrap();
        let (pa_b, pr_b) = w.leaf(2, vb + p).unwrap();
        assert_eq!(pa_a, pa_b);
        assert_eq!((pr_a, pr_b), (Prot::U_RW, Prot::U_RW));
    }
    let r = w.vm.region(a, va).unwrap();
    assert_eq!((r.share_mode, r.shared, r.ref_count), (SM_SHARED, true, 3));
    // Dropping the entry keeps the pages while both maps hold them.
    call!(w, entry_release, h).unwrap();
    call!(w, deallocate, a, va, 2 * PAGE).unwrap();
    assert_eq!(w.user_read(b, vb + 8, 6).unwrap(), b"from A");
    assert_eq!(w.vm.resident_frames(), 2);
    call!(w, deallocate, b, vb, 2 * PAGE).unwrap();
    assert_eq!(w.vm.resident_frames(), 0);
    assert_eq!(w.vm.live_objects(), 0);
}

#[test]
fn negative_write_through_read_only_mapping_is_exc_bad_access_protection_failure() {
    let (mut w, a, _) = two();
    let va = call!(w, allocate, a, 0, PAGE, ANY).unwrap();
    w.user_write(a, va, b"x").unwrap();
    call!(w, protect, a, va, PAGE, false, VM_PROT_READ).unwrap();
    // The hardware leaf is read-only now; the store faults and the VM refuses it.
    assert_eq!(w.leaf(1, va).unwrap().1, Prot::U_R);
    let far = va + 0x123;
    assert_eq!(
        w.user_write(a, far, b"y"),
        Err(bad_access(KERN_PROTECTION_FAILURE, far))
    );
    assert_eq!(w.user_read(a, va, 1).unwrap(), b"x", "nothing was written");
    // Control: an unmapped address is KERN_INVALID_ADDRESS, not a protection failure.
    assert_eq!(
        w.user_write(a, va + PAGE, b"y"),
        Err(bad_access(KERN_INVALID_ADDRESS, va + PAGE))
    );
    // And the kernel path refuses the same write with the same kern_return.
    assert_eq!(kr(call!(w, copy_out, a, va, b"k")), KERN_PROTECTION_FAILURE);
    // Control: restoring write makes the same store succeed.
    call!(w, protect, a, va, PAGE, false, VM_PROT_DEFAULT).unwrap();
    w.user_write(a, far, b"y").unwrap();
}

#[test]
fn region_reports_malloc_tags_and_share_modes() {
    let (mut w, a, _) = two();
    let tags = [
        VM_MEMORY_MALLOC,
        VM_MEMORY_MALLOC_TINY,
        VM_MEMORY_MALLOC_SMALL,
        VM_MEMORY_MALLOC_LARGE,
        VM_MEMORY_MALLOC_NANO,
        VM_MEMORY_MALLOC_MEDIUM,
    ];
    let mut at = Vec::new();
    for t in tags {
        at.push(call!(w, allocate, a, 0, PAGE, ANY | vm_make_tag(t)).unwrap());
    }
    for (t, &va) in tags.iter().zip(&at) {
        let r = w.vm.region(a, va).unwrap();
        assert_eq!((r.start, r.size, r.user_tag), (va, PAGE, *t));
        assert_eq!(r.share_mode, SM_EMPTY, "untouched");
        assert_eq!(
            (r.protection, r.max_protection),
            (VM_PROT_DEFAULT, VM_PROT_ALL)
        );
        assert_eq!(r.inheritance, VM_INHERIT_COPY);
        let ext = r.extended_info();
        assert_eq!(
            u32::from_le_bytes(ext[4..8].try_into().unwrap()),
            u32::from(*t)
        );
        assert_eq!(ext[31], SM_EMPTY);
        let basic = r.basic_info_64();
        assert_eq!(u32::from_le_bytes(basic[0..4].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(basic[4..8].try_into().unwrap()), 7);
    }
    w.user_write(a, at[1], b"t").unwrap();
    let r = w.vm.region(a, at[1]).unwrap();
    assert_eq!((r.share_mode, r.pages_resident), (SM_PRIVATE, 1));
    // An address in a gap reports the next region; past the last one it fails.
    let gap = call!(w, allocate, a, at[5] + 4 * PAGE, PAGE, VM_FLAGS_FIXED).unwrap();
    assert_eq!(w.vm.region(a, at[5] + PAGE).unwrap().start, gap);
    assert_eq!(kr(w.vm.region(a, gap + PAGE)), KERN_INVALID_ADDRESS);
}

#[test]
fn copy_on_write_read_and_copy_entries() {
    let (mut w, a, b) = two();
    let src = call!(w, allocate, a, 0, PAGE, ANY).unwrap();
    w.user_write(a, src, b"orig").unwrap();
    let (pa0, _) = w.leaf(1, src).unwrap();
    // mach_vm_read into B: same frame, read-only on both sides.
    let dst = call!(w, read, a, src, PAGE, b).unwrap();
    assert_eq!(w.user_read(b, dst, 4).unwrap(), b"orig");
    assert_eq!(w.leaf(2, dst).unwrap(), (pa0, Prot::U_R));
    assert_eq!(
        w.leaf(1, src).unwrap(),
        (pa0, Prot::U_R),
        "source downgraded"
    );
    assert_eq!(w.vm.region(b, dst).unwrap().share_mode, SM_COW);
    // B writes: B gets a private copy, A keeps its bytes.
    w.user_write(b, dst, b"BBBB").unwrap();
    let (pb, prb) = w.leaf(2, dst).unwrap();
    assert_ne!(pb, pa0);
    assert_eq!(prb, Prot::U_RW);
    assert_eq!(w.user_read(a, src, 4).unwrap(), b"orig");
    // A is the only holder again: its next write upgrades in place.
    w.user_write(a, src, b"AAAA").unwrap();
    assert_eq!(w.leaf(1, src).unwrap(), (pa0, Prot::U_RW));
    assert_eq!(w.user_read(b, dst, 4).unwrap(), b"BBBB");

    // A page both shared (memory entry, mapped in A and B) and copy-on-write (vm_read):
    // when A breaks the COW, B's mapping of the old frame must go, or B reads stale bytes.
    let sh = call!(w, allocate, a, 0, PAGE, ANY).unwrap();
    w.user_write(a, sh, b"one").unwrap();
    let (e, _) = call!(w, make_memory_entry, a, PAGE, sh, VM_PROT_DEFAULT).unwrap();
    let bs = call!(
        w,
        map_entry,
        b,
        0,
        PAGE,
        0,
        ANY,
        Some(e),
        0,
        false,
        VM_PROT_DEFAULT,
        VM_PROT_DEFAULT,
        VM_INHERIT_SHARE
    )
    .unwrap();
    assert_eq!(w.user_read(b, bs, 3).unwrap(), b"one");
    let snap = call!(w, read, a, sh, PAGE, b).unwrap();
    w.user_write(a, sh, b"two").unwrap();
    assert_eq!(w.user_read(b, bs, 3).unwrap(), b"two", "B sees A's write");
    assert_eq!(
        w.user_read(b, snap, 3).unwrap(),
        b"one",
        "the copy keeps the old bytes"
    );
    call!(w, entry_release, e).unwrap();

    // MAP_MEM_VM_COPY entry: a snapshot, not a share.
    let (h, _) = call!(
        w,
        make_memory_entry,
        a,
        PAGE,
        src,
        VM_PROT_DEFAULT | MAP_MEM_VM_COPY
    )
    .unwrap();
    w.user_write(a, src, b"late").unwrap();
    let c = call!(
        w,
        map_entry,
        b,
        0,
        PAGE,
        0,
        ANY,
        Some(h),
        0,
        false,
        VM_PROT_DEFAULT,
        VM_PROT_DEFAULT,
        VM_INHERIT_COPY
    )
    .unwrap();
    assert_eq!(w.user_read(b, c, 4).unwrap(), b"AAAA");
    // copy=TRUE on a shared entry: a private snapshot of the entry.
    let (s, _) = call!(w, make_memory_entry, a, PAGE, src, VM_PROT_DEFAULT).unwrap();
    let d = call!(
        w,
        map_entry,
        b,
        0,
        PAGE,
        0,
        ANY,
        Some(s),
        0,
        true,
        VM_PROT_DEFAULT,
        VM_PROT_DEFAULT,
        VM_INHERIT_COPY
    )
    .unwrap();
    w.user_write(b, d, b"mine").unwrap();
    assert_eq!(w.user_read(a, src, 4).unwrap(), b"late");
    // Byte copies (mach_vm_write / copy / read_overwrite) respect both maps.
    call!(w, copy_between, a, src, 4, b, d + 100).unwrap();
    assert_eq!(w.user_read(b, d + 100, 4).unwrap(), b"late");
    call!(w, protect, b, d, PAGE, false, VM_PROT_READ).unwrap();
    assert_eq!(
        kr(call!(w, copy_between, a, src, 4, b, d)),
        KERN_PROTECTION_FAILURE
    );
    call!(w, entry_release, h).unwrap();
    call!(w, entry_release, s).unwrap();
}

#[test]
fn purgeable_volatile_purge_and_empty() {
    let (mut w, a, _) = two();
    let va = call!(
        w,
        allocate,
        a,
        0,
        PAGE,
        ANY | VM_FLAGS_PURGABLE | vm_make_tag(VM_MEMORY_MALLOC_LARGE)
    )
    .unwrap();
    w.user_write(a, va, b"data").unwrap();
    let ctl = |w: &mut World, c, s| call!(*w, purgable_control, a, va, c, s);
    assert_eq!(
        ctl(&mut w, VM_PURGABLE_GET_STATE, 0),
        Ok(VM_PURGABLE_NONVOLATILE)
    );
    assert_eq!(
        ctl(&mut w, VM_PURGABLE_SET_STATE, VM_PURGABLE_VOLATILE),
        Ok(VM_PURGABLE_NONVOLATILE)
    );
    assert_eq!(
        w.vm.resident_frames(),
        1,
        "volatile keeps pages until purged"
    );
    call!(w, purgable_control, a, 0, VM_PURGABLE_PURGE_ALL, 0).unwrap();
    assert_eq!(w.vm.resident_frames(), 0);
    assert_eq!(w.leaf(1, va), None);
    assert_eq!(ctl(&mut w, VM_PURGABLE_GET_STATE, 0), Ok(VM_PURGABLE_EMPTY));
    // Touching purged memory is not pinned against the reference yet: refused, not faked.
    let env = tirol_machvm::Env {
        mmu: &w.m,
        frames: &mut w.fr,
        tables: &mut w.tb,
    };
    assert_eq!(
        unsup(w.vm.fault(env, a, va, Access::Read)),
        "vm_purged_touch"
    );
    assert_eq!(
        ctl(&mut w, VM_PURGABLE_SET_STATE, VM_PURGABLE_NONVOLATILE),
        Ok(VM_PURGABLE_EMPTY)
    );
    assert_eq!(w.user_read(a, va, 4).unwrap(), [0; 4], "zero after purge");
    // Negative controls.
    let plain = call!(w, allocate, a, 0, PAGE, ANY).unwrap();
    assert_eq!(
        kr(call!(
            w,
            purgable_control,
            a,
            plain,
            VM_PURGABLE_GET_STATE,
            0
        )),
        KERN_INVALID_ARGUMENT
    );
    assert_eq!(kr(ctl(&mut w, 9, 0)), KERN_INVALID_ARGUMENT);
}

#[test]
fn allocate_protect_and_flag_errors() {
    let (mut w, a, b) = two();
    assert_eq!(
        call!(w, allocate, a, 0, 0, ANY),
        Ok(0),
        "size 0 succeeds with 0"
    );
    assert_eq!(
        kr(call!(w, allocate, a, 0, PAGE, 0x20)),
        KERN_INVALID_ARGUMENT
    );
    assert_eq!(
        kr(call!(w, allocate, a, 0, u64::MAX, ANY)),
        KERN_INVALID_ARGUMENT
    );
    for (f, tag) in [
        (VM_FLAGS_RANDOM_ADDR, "vm_flags_random_addr"),
        (VM_FLAGS_4GB_CHUNK, "vm_flags_4gb_chunk"),
        (VM_FLAGS_PERMANENT, "vm_flags_permanent"),
        (0x10000, "vm_flags_superpage"),
        (0x1000, "vm_flags_hw"),
    ] {
        assert_eq!(unsup(call!(w, allocate, a, 0, PAGE, ANY | f)), tag);
    }
    // Accepted no-op hints.
    call!(
        w,
        allocate,
        a,
        0,
        PAGE,
        ANY | VM_FLAGS_NO_CACHE | VM_FLAGS_GUARD_OBJECT_OPTOUT
    )
    .unwrap();
    // Fixed placement.
    let x = LO + 64 * PAGE;
    assert_eq!(call!(w, allocate, a, x, 2 * PAGE, VM_FLAGS_FIXED), Ok(x));
    assert_eq!(
        kr(call!(w, allocate, a, x + PAGE, PAGE, VM_FLAGS_FIXED)),
        KERN_NO_SPACE
    );
    assert_eq!(
        kr(call!(w, allocate, a, 0x4000, PAGE, VM_FLAGS_FIXED)),
        KERN_INVALID_ADDRESS
    );
    w.user_write(a, x + PAGE, b"old").unwrap();
    assert_eq!(
        call!(
            w,
            allocate,
            a,
            x + PAGE,
            PAGE,
            VM_FLAGS_FIXED | VM_FLAGS_OVERWRITE
        ),
        Ok(x + PAGE)
    );
    assert_eq!(
        w.user_read(a, x + PAGE, 3).unwrap(),
        [0; 3],
        "overwrite gives fresh memory"
    );
    // Protect: maximum, set_max, holes, W+X.
    call!(w, protect, a, x, 2 * PAGE, true, VM_PROT_READ).unwrap();
    let r = w.vm.region(a, x).unwrap();
    assert_eq!(
        (r.protection, r.max_protection),
        (VM_PROT_READ, VM_PROT_READ)
    );
    assert_eq!(
        kr(call!(w, protect, a, x, PAGE, false, VM_PROT_DEFAULT)),
        KERN_PROTECTION_FAILURE
    );
    assert_eq!(
        kr(call!(w, protect, a, x, PAGE, true, VM_PROT_DEFAULT)),
        KERN_PROTECTION_FAILURE,
        "max cannot be raised"
    );
    assert_eq!(
        kr(call!(w, protect, a, x, 3 * PAGE, false, VM_PROT_READ)),
        KERN_INVALID_ADDRESS,
        "hole after the range"
    );
    assert_eq!(
        kr(call!(w, protect, a, HI, PAGE, false, 0)),
        KERN_INVALID_ADDRESS
    );
    let y = call!(w, allocate, a, 0, PAGE, ANY).unwrap();
    assert_eq!(
        unsup(call!(w, protect, a, y, PAGE, false, VM_PROT_ALL)),
        "vm_prot_wx"
    );
    assert_eq!(
        unsup(call!(w, protect, a, y, PAGE, false, VM_PROT_COPY | 1)),
        "vm_prot_copy"
    );
    // Memory-entry rights.
    call!(w, protect, a, y, PAGE, false, VM_PROT_READ).unwrap();
    assert_eq!(
        kr(call!(w, make_memory_entry, a, PAGE, y, VM_PROT_DEFAULT)),
        KERN_PROTECTION_FAILURE
    );
    let (h, _) = call!(w, make_memory_entry, a, PAGE, y, VM_PROT_READ).unwrap();
    let map = |w: &mut World, cur, max| {
        call!(
            *w,
            map_entry,
            b,
            0,
            PAGE,
            0,
            ANY,
            Some(h),
            0,
            false,
            cur,
            max,
            VM_INHERIT_SHARE
        )
    };
    assert_eq!(
        kr(map(&mut w, VM_PROT_READ, VM_PROT_ALL)),
        KERN_INVALID_RIGHT
    );
    assert_eq!(
        kr(map(&mut w, VM_PROT_DEFAULT, VM_PROT_DEFAULT)),
        KERN_INVALID_RIGHT
    );
    let r = map(&mut w, VM_PROT_READ, VM_PROT_READ).unwrap();
    assert_eq!(
        w.user_write(b, r, b"z"),
        Err(bad_access(KERN_PROTECTION_FAILURE, r))
    );
    call!(w, entry_release, h).unwrap();
}

#[test]
fn deallocate_clips_and_teardown_returns_every_frame() {
    let (mut w, a, b) = two();
    let base = (w.fr.live_frames(), w.tb.live_frames());
    let va = call!(w, allocate, a, 0, 4 * PAGE, ANY).unwrap();
    for i in 0..4 {
        w.user_write(a, va + i * PAGE, &[i as u8 + 1]).unwrap();
    }
    call!(w, deallocate, a, va + PAGE, 2 * PAGE).unwrap();
    assert_eq!(w.vm.resident_frames(), 2, "middle pages freed");
    assert_eq!(w.leaf(1, va + PAGE), None);
    assert_eq!(
        w.user_read(a, va + PAGE, 1),
        Err(bad_access(KERN_INVALID_ADDRESS, va + PAGE))
    );
    assert_eq!(w.user_read(a, va + 3 * PAGE, 1).unwrap(), [4]);
    assert_eq!(w.vm.region(a, va).unwrap().size, PAGE);
    assert_eq!(w.vm.region(a, va + PAGE).unwrap().start, va + 3 * PAGE);
    call!(w, deallocate, a, va, 0).unwrap();
    call!(w, deallocate, a, va + 10 * PAGE, PAGE).unwrap();
    // An executable page: its kernel alias goes read-only, and comes back on release.
    let x = call!(w, allocate, a, 0, PAGE, ANY).unwrap();
    w.user_write(a, x, &[0xd6]).unwrap();
    call!(
        w,
        protect,
        a,
        x,
        PAGE,
        false,
        VM_PROT_READ | VM_PROT_EXECUTE
    )
    .unwrap();
    call!(w, fault, a, x, Access::Exec).unwrap();
    assert_eq!(
        w.m.borrow().exec_frames(),
        1,
        "alias read-only while executable"
    );
    call!(w, deallocate, a, x, PAGE).unwrap();
    assert_eq!(
        w.m.borrow().exec_frames(),
        0,
        "alias restored before the frame is freed"
    );
    // Leave live state in both maps, a shared entry and a COW copy, then tear down.
    let (h, _) = call!(w, make_memory_entry, a, PAGE, va, VM_PROT_DEFAULT).unwrap();
    let s = call!(
        w,
        map_entry,
        b,
        0,
        PAGE,
        0,
        ANY,
        Some(h),
        0,
        false,
        VM_PROT_DEFAULT,
        VM_PROT_DEFAULT,
        VM_INHERIT_SHARE
    )
    .unwrap();
    w.user_write(b, s, b"s").unwrap();
    let c = call!(w, read, a, va + 3 * PAGE, PAGE, b).unwrap();
    assert_eq!(w.user_read(b, c, 1).unwrap(), [4]);
    assert!(w.fr.live_frames() > base.0);
    call!(w, map_destroy, a).unwrap();
    assert_eq!(
        w.user_read(b, s, 1).unwrap(),
        b"s",
        "B still holds the shared page"
    );
    call!(w, map_destroy, b).unwrap();
    assert_eq!(w.vm.resident_frames(), 1, "the entry still holds its page");
    call!(w, entry_release, h).unwrap();
    assert_eq!(w.vm.resident_frames(), 0);
    assert_eq!(w.vm.live_objects(), 0);
    assert_eq!(w.live(), (0, 0), "every data and table frame returned");
    // The ASIDs are free again.
    let _ = w.map(1);
}

#[test]
fn tlb_maintenance_follows_every_leaf_change() {
    let (mut w, a, _) = two();
    let va = call!(w, allocate, a, 0, PAGE, ANY).unwrap();
    w.user_write(a, va, b"x").unwrap();
    w.log.take();
    call!(w, protect, a, va, PAGE, false, VM_PROT_READ).unwrap();
    let ev = w.log.take();
    assert!(ev.contains(&Ev::TlbiVa(1, va)), "{ev:?}");
    assert_eq!(ev.last(), Some(&Ev::Barrier));
    call!(w, deallocate, a, va, PAGE).unwrap();
    let ev = w.log.take();
    let t = ev.iter().position(|e| *e == Ev::TlbiVa(1, va)).unwrap();
    assert!(ev[t..].contains(&Ev::Barrier), "{ev:?}");
}
