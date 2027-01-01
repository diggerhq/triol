mod common;
use common::*;
use tirol_memory::*;

type Space = AddressSpace<16>;
const VA: u64 = 0x10_0000;

fn rw(
    s: &mut Space,
    f: &mut impl FrameSource,
    m: &mut impl PhysMem,
    h: &mut Rec,
    va: u64,
    pages: u64,
) -> Result<()> {
    s.map_zeroed(f, m, h, va, pages * PAGE, Perm::RW, Perm::RW)
}

// ---- granule and spans ----

#[test]
fn granule_profiles() {
    assert_eq!(Granule::new(14).unwrap().size(), 16384);
    assert!(Granule::new(12).is_ok() && Granule::new(16).is_ok());
    for bad in [0, 13, 15, 21, 64] {
        assert_eq!(Granule::new(bad), Err(Error::Unsupported));
    }
    let g = Granule::K16;
    assert_eq!(g.align_up(1), Ok(PAGE));
    assert_eq!(g.align_up(PAGE), Ok(PAGE));
    assert_eq!(g.align_up(u64::MAX - 5), Err(Error::Range));
    assert_eq!(g.span(0, 0), Err(Error::Range));
    assert_eq!(g.span(PAGE, 1), Err(Error::Range));
    assert_eq!(g.span(u64::MAX - PAGE + 1, PAGE), Err(Error::Range));
}

#[test]
fn permissions() {
    assert_eq!(Perm::from_bits(0b110), Err(Error::Protection)); // W+X
    assert_eq!(Perm::from_bits(0b111), Err(Error::Protection));
    assert_eq!(Perm::from_bits(0b010), Err(Error::Unsupported)); // W without R
    assert_eq!(Perm::from_bits(0b100), Err(Error::Unsupported)); // X without R
    assert_eq!(Perm::from_bits(0b1000), Err(Error::Unsupported));
    assert_eq!(Perm::from_bits(5), Ok(Perm::RX));
}

// ---- reserved spans ----

#[test]
fn reserved_spans_are_never_allocated() {
    let reserved = [
        (BASE, 0x1000),               // DTB: small, rounds out to one frame
        (BASE + 3 * PAGE - 1, 2),     // straddles frames 2 and 3
        (0x0900_0000, 0x1000),        // device range below RAM: ignored
        (BASE + 31 * PAGE, 4 * PAGE), // runs past RAM end: clipped to frame 31
    ];
    let mut f =
        FrameAllocator::<FRAMES>::new(Granule::K16, BASE, FRAMES as u64 * PAGE, &reserved).unwrap();
    assert_eq!(f.reserved_frames(), 4);
    let mut got = vec![];
    while let Ok(pa) = f.alloc(1) {
        got.push(pa);
    }
    assert_eq!(got.len(), FRAMES - 4);
    for bad in [BASE, BASE + 2 * PAGE, BASE + 3 * PAGE, BASE + 31 * PAGE] {
        assert!(!got.contains(&bad), "{bad:#x} was reserved");
    }
    assert_eq!(f.alloc(1), Err(Error::OutOfMemory));
}

#[test]
fn reserved_span_errors() {
    let g = Granule::K16;
    let n = FRAMES as u64 * PAGE;
    assert_eq!(
        FrameAllocator::<FRAMES>::new(g, BASE, n, &[(u64::MAX - 10, 100)]).err(),
        Some(Error::Range)
    );
    assert_eq!(
        FrameAllocator::<FRAMES>::new(g, BASE, n, &[(BASE, 0)]).err(),
        Some(Error::Range)
    );
    assert_eq!(
        FrameAllocator::<FRAMES>::new(g, u64::MAX - PAGE + 1, PAGE * 2, &[]).err(),
        Some(Error::Range)
    );
    assert_eq!(
        FrameAllocator::<FRAMES>::new(g, BASE + 1, n, &[]).err(),
        Some(Error::Range)
    );
    assert_eq!(
        FrameAllocator::<4>::new(g, BASE, n, &[]).err(),
        Some(Error::Unsupported)
    );
    // Reserving an owned frame fails and changes nothing.
    let mut f = frames();
    let pa = f.alloc(1).unwrap();
    assert_eq!(f.reserve(pa, 3 * PAGE), Err(Error::Protection));
    assert_eq!(f.reserved_frames(), 0);
    assert_eq!(f.owner(pa), Some(1));
}

// ---- ownership and aliasing ----

#[test]
fn frame_ownership_is_exclusive() {
    let mut f = frames();
    let pa = f.alloc(1).unwrap();
    assert_eq!(f.free(2, pa), Err(Error::Protection));
    assert_eq!(f.free(1, pa + 8), Err(Error::Range));
    assert_eq!(f.free(1, BASE + 100 * PAGE), Err(Error::Range));
    assert_eq!(f.alloc(0), Err(Error::Protection)); // kernel ASID owns no user frames
    f.free(1, pa).unwrap();
    assert_eq!(f.free(1, pa), Err(Error::Protection)); // double free
}

#[test]
fn asids_are_unique() {
    let mut f = frames();
    let a = Space::new(&mut f, 7, LAYOUT).unwrap();
    assert_eq!(Space::new(&mut f, 7, LAYOUT).err(), Some(Error::Protection));
    assert_eq!(Space::new(&mut f, 0, LAYOUT).err(), Some(Error::Range));
    assert_eq!(Space::new(&mut f, 256, LAYOUT).err(), Some(Error::Range));
    a.destroy(&mut f, &mut Rec::default()).unwrap();
    Space::new(&mut f, 7, LAYOUT).unwrap();
}

#[test]
fn spaces_do_not_alias() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut a = Space::new(&mut f, 1, LAYOUT).unwrap();
    let mut b = Space::new(&mut f, 2, LAYOUT).unwrap();
    rw(&mut a, &mut f, &mut m, &mut h, VA, 2).unwrap();
    rw(&mut b, &mut f, &mut m, &mut h, VA, 2).unwrap();
    let pa: Vec<u64> = [&a, &b]
        .iter()
        .flat_map(|s| {
            [
                s.translate(VA).unwrap().0,
                s.translate(VA + PAGE).unwrap().0,
            ]
        })
        .collect();
    for (i, x) in pa.iter().enumerate() {
        assert!(!pa[i + 1..].contains(x), "frame {x:#x} mapped twice");
    }
    a.copy_out(&mut m, VA, b"only-a").unwrap();
    let mut buf = [0xffu8; 6];
    b.copy_in(&m, VA, &mut buf).unwrap();
    assert_eq!(buf, [0; 6]);
    assert_eq!(f.owned_by(1), 2);
    assert_eq!(f.owned_by(2), 2);
    // A space cannot map the same VA twice, or over part of itself.
    assert_eq!(
        rw(&mut a, &mut f, &mut m, &mut h, VA + PAGE, 2),
        Err(Error::Range)
    );
    assert_eq!(f.owned_by(1), 2);
}

#[test]
fn write_execute_and_max_protection() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    let wx = Perm::from_bits(6);
    assert!(wx.is_err());
    assert_eq!(
        s.map_zeroed(&mut f, &mut m, &mut h, VA, PAGE, Perm::RW, Perm::R),
        Err(Error::Protection)
    );
    s.map_zeroed(&mut f, &mut m, &mut h, VA, PAGE, Perm::RW, Perm::RW)
        .unwrap();
    assert_eq!(
        s.protect(&mut h, VA, PAGE, Perm::RX),
        Err(Error::Protection)
    ); // above max
    assert_eq!(s.translate(VA).unwrap().1, Perm::RW);
    assert_eq!(f.live_frames(), 1);
}

// ---- wraparound and window ----

#[test]
fn wraparound_and_window() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    let top = u64::MAX - PAGE + 1;
    assert_eq!(
        rw(&mut s, &mut f, &mut m, &mut h, top, 2),
        Err(Error::Range)
    );
    assert_eq!(rw(&mut s, &mut f, &mut m, &mut h, 0, 1), Err(Error::Range)); // null page
    assert_eq!(
        rw(&mut s, &mut f, &mut m, &mut h, (1 << 47) - PAGE, 2),
        Err(Error::Range)
    );
    assert_eq!(
        rw(&mut s, &mut f, &mut m, &mut h, VA + 1, 1),
        Err(Error::Range)
    );
    assert_eq!(
        s.map_zeroed(&mut f, &mut m, &mut h, VA, PAGE + 1, Perm::RW, Perm::RW),
        Err(Error::Range)
    );
    rw(&mut s, &mut f, &mut m, &mut h, VA, 1).unwrap();
    let mut b = [0u8; 16];
    assert_eq!(s.copy_in(&m, u64::MAX - 3, &mut b), Err(Error::Range));
    assert_eq!(s.copy_out(&mut m, u64::MAX, &b), Err(Error::Range));
    assert_eq!(s.protect(&mut h, top, 2 * PAGE, Perm::R), Err(Error::Range));
    assert_eq!(s.unmap(&mut f, &mut h, top, 2 * PAGE), Err(Error::Range));
    assert!(Space::new(&mut f, 2, Layout { lo: 0, hi: 1 << 47 }).is_err());
    assert!(Space::new(&mut f, 2, Layout { lo: PAGE, hi: PAGE }).is_err());
    assert_eq!(f.live_frames(), 1);
}

// ---- full-page boundaries ----

#[test]
fn full_page_boundaries() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    rw(&mut s, &mut f, &mut m, &mut h, VA, 2).unwrap();
    let p = PAGE as usize;
    // Exactly one full page, then exactly two, then a copy straddling the boundary.
    let one: Vec<u8> = (0..p).map(|i| i as u8).collect();
    s.copy_out(&mut m, VA, &one).unwrap();
    let two: Vec<u8> = (0..2 * p).map(|i| (i * 7) as u8).collect();
    s.copy_out(&mut m, VA, &two).unwrap();
    let mut back = vec![0u8; 2 * p];
    s.copy_in(&m, VA, &mut back).unwrap();
    assert_eq!(back, two);
    let mut mid = [0u8; 8];
    s.copy_in(&m, VA + PAGE - 4, &mut mid).unwrap();
    assert_eq!(&mid, &two[p - 4..p + 4]);
    // Last byte of the mapping is fine, one past it fails, and fails before writing anything.
    s.copy_out(&mut m, VA + 2 * PAGE - 1, &[9]).unwrap();
    let before = back.clone();
    assert_eq!(
        s.copy_out(&mut m, VA + 2 * PAGE - 1, &[1, 2]),
        Err(Error::Range)
    );
    assert_eq!(
        s.copy_out(&mut m, VA + PAGE, &vec![0x55; p + 1]),
        Err(Error::Range)
    );
    s.copy_in(&m, VA, &mut back).unwrap();
    let mut expect = before;
    expect[2 * p - 1] = 9;
    assert_eq!(back, expect, "a failed copy wrote bytes");
    // Zero-length copies need only an in-window address.
    s.copy_out(&mut m, VA, &[]).unwrap();
    s.copy_in(&m, 0x5000_0000_0000, &mut []).unwrap(); // unmapped but in the window
    assert_eq!(s.copy_in(&m, (1 << 47) + 1, &mut []), Err(Error::Range));
}

#[test]
fn copy_checks_permissions_first() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    rw(&mut s, &mut f, &mut m, &mut h, VA, 2).unwrap();
    s.protect(&mut h, VA + PAGE, PAGE, Perm::R).unwrap();
    assert_eq!(
        s.copy_out(&mut m, VA + PAGE - 2, &[1, 2, 3, 4]),
        Err(Error::Protection)
    );
    let mut b = [0xffu8; 2];
    s.copy_in(&m, VA + PAGE - 2, &mut b).unwrap();
    assert_eq!(b, [0, 0], "partial write before the protection check");
    s.protect(&mut h, VA, PAGE, Perm::NONE).unwrap();
    assert_eq!(s.copy_in(&m, VA, &mut b), Err(Error::Protection));
    assert_eq!(s.probe(VA, Access::Read), Probe::Denied);
}

// ---- partial failures at each allocation ----

#[test]
fn rollback_at_each_frame_allocation() {
    const N: u64 = 5;
    for k in 0..N as usize {
        let (mut r, mut h) = (ram(), Rec::default());
        let mut m = SliceMemory::new(BASE, &mut r).unwrap();
        let mut f = FailingFrames {
            inner: frames(),
            calls: 0,
            fail_at: usize::MAX,
        };
        let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
        rw(&mut s, &mut f, &mut m, &mut h, VA, 1).unwrap();
        let before = h.0.len();
        f.fail_at = f.calls + k;
        assert_eq!(
            rw(&mut s, &mut f, &mut m, &mut h, VA + PAGE, N),
            Err(Error::OutOfMemory),
            "k={k}"
        );
        assert_eq!(
            f.inner.live_frames(),
            1,
            "leak after failure at allocation {k}"
        );
        assert_eq!(s.mapped_pages(), 1);
        assert_eq!(h.0.len(), before, "hardware saw a rolled-back mapping");
        assert!(s.translate(VA + PAGE).is_none());
        // The space still works afterwards.
        rw(&mut s, &mut f, &mut m, &mut h, VA + PAGE, N).unwrap();
        s.destroy(&mut f, &mut h).unwrap();
        assert_eq!(f.inner.live_frames(), 0);
    }
}

#[test]
fn rollback_at_each_zero_fill() {
    const N: u64 = 4;
    for k in 0..N as usize {
        let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
        let mut base = SliceMemory::new(BASE, &mut r).unwrap();
        let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
        let mut m = FailingZero {
            inner: &mut base,
            calls: 0,
            fail_at: k,
        };
        assert_eq!(
            rw(&mut s, &mut f, &mut m, &mut h, VA, N),
            Err(Error::Range),
            "k={k}"
        );
        assert_eq!(f.live_frames(), 0, "leak after zero failure {k}");
        assert_eq!(s.mapped_pages(), 0);
        assert!(h.0.is_empty());
        s.destroy(&mut f, &mut h).unwrap();
    }
}

#[test]
fn table_capacity_is_checked_before_allocating() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = AddressSpace::<3>::new(&mut f, 1, LAYOUT).unwrap();
    assert_eq!(
        s.map_zeroed(&mut f, &mut m, &mut h, VA, 4 * PAGE, Perm::RW, Perm::RW),
        Err(Error::OutOfMemory)
    );
    assert_eq!(f.live_frames(), 0);
    assert_eq!(s.map_guard(VA, 4 * PAGE), Err(Error::OutOfMemory));
    assert_eq!(s.guard_pages(), 0);
}

#[test]
fn out_of_frames_rolls_back() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = AddressSpace::<64>::new(&mut f, 1, LAYOUT).unwrap();
    assert_eq!(
        s.map_zeroed(&mut f, &mut m, &mut h, VA, 33 * PAGE, Perm::RW, Perm::RW),
        Err(Error::OutOfMemory)
    );
    assert_eq!(f.live_frames(), 0);
    assert_eq!(f.free_frames(), FRAMES);
}

// ---- zero fill ----

#[test]
fn frames_are_zeroed_on_reuse() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    let mut b = vec![0xffu8; 2 * PAGE as usize];
    rw(&mut s, &mut f, &mut m, &mut h, VA, 2).unwrap(); // RAM started as 0xAA
    s.copy_in(&m, VA, &mut b).unwrap();
    assert!(b.iter().all(|&x| x == 0));
    s.copy_out(&mut m, VA, &vec![0x5a; 2 * PAGE as usize])
        .unwrap();
    let old = s.translate(VA).unwrap().0;
    s.unmap(&mut f, &mut h, VA, 2 * PAGE).unwrap();
    let mut t = Space::new(&mut f, 2, LAYOUT).unwrap();
    rw(&mut t, &mut f, &mut m, &mut h, VA + 8 * PAGE, 2).unwrap();
    assert_eq!(
        t.translate(VA + 8 * PAGE).unwrap().0,
        old,
        "test expects the frame to be reused"
    );
    t.copy_in(&m, VA + 8 * PAGE, &mut b).unwrap();
    assert!(b.iter().all(|&x| x == 0), "stale data leaked across spaces");
}

// ---- guard page ----

#[test]
fn guard_page_below_stack() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    let top = 0x7000_0000u64;
    rw(&mut s, &mut f, &mut m, &mut h, top - PAGE, 1).unwrap();
    s.map_guard(top - 2 * PAGE, PAGE).unwrap();
    let sp = top;
    assert_eq!(s.probe(sp - 2 * PAGE, Access::Read), Probe::Guard); // A04 fault probe address
    assert_eq!(
        s.probe(sp - 1, Access::Write),
        Probe::Mapped {
            pa: s.translate(sp - 1).unwrap().0
        }
    );
    assert_eq!(s.probe(sp - 3 * PAGE, Access::Read), Probe::Unmapped);
    assert_eq!(
        s.copy_out(&mut m, sp - PAGE - 1, &[1, 2]),
        Err(Error::Range)
    );
    assert_eq!(
        rw(&mut s, &mut f, &mut m, &mut h, top - 2 * PAGE, 1),
        Err(Error::Range)
    );
    assert_eq!(
        s.protect(&mut h, top - 2 * PAGE, PAGE, Perm::R),
        Err(Error::Range)
    );
    assert_eq!(f.live_frames(), 1);
    assert_eq!(s.map_guard(top - PAGE, PAGE), Err(Error::Range));
}

// ---- hardware action order ----

#[test]
fn map_then_barrier() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 3, LAYOUT).unwrap();
    rw(&mut s, &mut f, &mut m, &mut h, VA, 2).unwrap();
    assert_eq!(
        h.0,
        [
            Action::Map {
                asid: 3,
                va: VA,
                pa: BASE,
                perm: Perm::RW
            },
            Action::Map {
                asid: 3,
                va: VA + PAGE,
                pa: BASE + PAGE,
                perm: Perm::RW
            },
            Action::Barrier,
        ]
    );
}

#[test]
fn protect_syncs_instructions_before_exec() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    s.map_zeroed(&mut f, &mut m, &mut h, VA, PAGE, Perm::RW, Perm::RW)
        .unwrap();
    // W^X forbids an RWX maximum, so an RW page can never become executable.
    assert_eq!(
        s.protect(&mut h, VA, PAGE, Perm::RX),
        Err(Error::Protection)
    );
    let mut t = Space::new(&mut f, 2, LAYOUT).unwrap();
    t.map_zeroed(&mut f, &mut m, &mut h, VA, PAGE, Perm::R, Perm::RX)
        .unwrap();
    h.0.clear();
    t.protect(&mut h, VA, PAGE, Perm::RX).unwrap();
    assert_eq!(
        h.0,
        [
            Action::SyncInstructions {
                asid: 2,
                va: VA,
                len: PAGE
            },
            Action::Protect {
                asid: 2,
                va: VA,
                perm: Perm::RX
            },
            Action::InvalidateVa { asid: 2, va: VA },
            Action::Barrier,
        ]
    );
    h.0.clear();
    t.protect(&mut h, VA, PAGE, Perm::RX).unwrap();
    assert!(h.0.is_empty(), "no-op protect should not invalidate");
    // A hole makes the whole protect fail with no change.
    assert_eq!(t.protect(&mut h, VA, 2 * PAGE, Perm::R), Err(Error::Range));
    assert_eq!(t.translate(VA).unwrap().1, Perm::RX);
    assert!(h.0.is_empty());
}

#[test]
fn unmap_invalidates_before_release() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    rw(&mut s, &mut f, &mut m, &mut h, VA, 3).unwrap();
    assert_eq!(s.unmap(&mut f, &mut h, VA, 4 * PAGE), Err(Error::Range)); // hole at the end
    assert_eq!(s.mapped_pages(), 3);
    h.0.clear();
    s.unmap(&mut f, &mut h, VA, 2 * PAGE).unwrap();
    let a = |va| Action::Unmap { asid: 1, va };
    let i = |va| Action::InvalidateVa { asid: 1, va };
    let rel = |pa| Action::FrameReleased { pa };
    assert_eq!(
        h.0,
        [
            a(VA),
            a(VA + PAGE),
            i(VA),
            i(VA + PAGE),
            Action::Barrier,
            rel(BASE),
            rel(BASE + PAGE)
        ]
    );
    assert_eq!(f.live_frames(), 1);
    // No dangling access after unmap.
    assert_eq!(s.copy_in(&m, VA, &mut [0u8; 1]), Err(Error::Range));
    assert_eq!(s.probe(VA, Access::Read), Probe::Unmapped);
}

// ---- destruction ----

#[test]
fn destroy_leaks_nothing() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let baseline = (f.live_frames(), f.live_asids());
    for round in 0..3 {
        let mut s = Space::new(&mut f, 9, LAYOUT).unwrap();
        s.map_zeroed(&mut f, &mut m, &mut h, VA, 2 * PAGE, Perm::R, Perm::RX)
            .unwrap();
        rw(&mut s, &mut f, &mut m, &mut h, 0x7000_0000 - PAGE, 1).unwrap();
        s.map_guard(0x7000_0000 - 2 * PAGE, PAGE).unwrap();
        assert_eq!(f.owned_by(9), 3, "round {round}");
        h.0.clear();
        s.destroy(&mut f, &mut h).unwrap();
        assert_eq!((f.live_frames(), f.live_asids()), baseline, "round {round}");
        let first_release =
            h.0.iter()
                .position(|a| matches!(a, Action::FrameReleased { .. }))
                .unwrap();
        let inval =
            h.0.iter()
                .position(|a| *a == Action::InvalidateAsid { asid: 9 })
                .unwrap();
        assert!(inval < first_release && h.0[inval + 1] == Action::Barrier);
        assert_eq!(
            h.0.iter()
                .filter(|a| matches!(a, Action::FrameReleased { .. }))
                .count(),
            3
        );
    }
    assert_eq!(f.free_frames(), FRAMES);
}

#[test]
fn granule_mismatch_is_unsupported() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    let mut f4 = FrameAllocator::<8>::new(Granule::new(12).unwrap(), BASE, 8 * 4096, &[]).unwrap();
    assert_eq!(
        rw(&mut s, &mut f4, &mut m, &mut h, VA, 1),
        Err(Error::Unsupported)
    );
}

#[test]
fn four_kib_profile_is_separate_but_works() {
    let g = Granule::new(12).unwrap();
    let mut r = vec![0xAAu8; 8 * 4096];
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut f = FrameAllocator::<8>::new(g, BASE, 8 * 4096, &[]).unwrap();
    let mut h = Rec::default();
    let mut s = AddressSpace::<8>::new(
        &mut f,
        1,
        Layout {
            lo: 4096,
            hi: 1 << 39,
        },
    )
    .unwrap();
    s.map_zeroed(&mut f, &mut m, &mut h, 0x1000, 2 * 4096, Perm::RW, Perm::RW)
        .unwrap();
    s.copy_out(&mut m, 0x1ffe, &[1, 2, 3, 4]).unwrap();
    s.destroy(&mut f, &mut h).unwrap();
    assert_eq!(f.live_frames(), 0);
}

#[test]
fn kernel_write_loads_text_and_syncs() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let mut s = Space::new(&mut f, 1, LAYOUT).unwrap();
    s.map_zeroed(&mut f, &mut m, &mut h, VA, 2 * PAGE, Perm::R, Perm::RX)
        .unwrap();
    s.protect(&mut h, VA + PAGE, PAGE, Perm::RX).unwrap();
    assert_eq!(s.copy_out(&mut m, VA, &[1]), Err(Error::Protection));
    h.0.clear();
    s.kernel_write(&mut m, &mut h, VA + PAGE - 2, &[1, 2, 3, 4])
        .unwrap();
    assert_eq!(
        h.0,
        [
            Action::SyncInstructions {
                asid: 1,
                va: VA + PAGE,
                len: PAGE
            },
            Action::Barrier
        ]
    );
    let mut b = [0u8; 4];
    s.copy_in(&m, VA + PAGE - 2, &mut b).unwrap();
    assert_eq!(b, [1, 2, 3, 4]);
    // Still refuses unmapped bytes, guards and wrap, and writes nothing then.
    s.map_guard(VA + 2 * PAGE, PAGE).unwrap();
    assert_eq!(
        s.kernel_write(&mut m, &mut h, VA + 2 * PAGE - 1, &[7, 7]),
        Err(Error::Range)
    );
    assert_eq!(
        s.kernel_write(&mut m, &mut h, u64::MAX, &[7, 7]),
        Err(Error::Range)
    );
    s.copy_in(&m, VA + 2 * PAGE - 1, &mut b[..1]).unwrap();
    assert_eq!(b[0], 0);
}

#[test]
fn wraparound_at_top_of_address_space() {
    let (mut f, mut r, mut h) = (frames(), ram(), Rec::default());
    let mut m = SliceMemory::new(BASE, &mut r).unwrap();
    let hi = u64::MAX - PAGE + 1;
    let mut s = Space::new(&mut f, 1, Layout { lo: PAGE, hi }).unwrap();
    let last = hi - PAGE;
    rw(&mut s, &mut f, &mut m, &mut h, last, 1).unwrap();
    // last + 2 pages == 2^64: a wrapping end would be 0 and skip the per-page check.
    let big = vec![0x77u8; 2 * PAGE as usize];
    assert_eq!(s.copy_out(&mut m, last, &big), Err(Error::Range));
    assert_eq!(
        s.kernel_write(&mut m, &mut h, last, &big),
        Err(Error::Range)
    );
    let mut b = [0xffu8; 4];
    s.copy_in(&m, last, &mut b).unwrap();
    assert_eq!(b, [0; 4], "bytes written before the wrap was detected");
    let mut out = vec![0u8; 2 * PAGE as usize];
    assert_eq!(s.copy_in(&m, last, &mut out), Err(Error::Range));
    s.copy_out(&mut m, hi - 4, &[1, 2, 3, 4]).unwrap(); // last byte of the window is usable
}
