mod common;
use common::*;
use tirol_memory::{Access, Action, FrameSource, Perm, Probe, SliceMemory};
use tirol_tasks::*;

type T = Task<SLOTS>;

fn go(
    img: &[u8],
    cfg: &Config,
    f: &mut impl FrameSource,
    mem: &mut impl tirol_memory::PhysMem,
    hw: &mut Rec,
) -> tirol_tasks::Result<T> {
    let p = plan(img);
    launch::<SLOTS>(
        img,
        &p,
        cfg,
        &CHALLENGE,
        7,
        3,
        &mut A06 { frames: f, mem, hw },
    )
}

#[test]
fn launches_with_kernel_owned_entry_state() {
    let img = image_three(false);
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let cfg = Config::V0;
    let t = go(&img, &cfg, &mut f, &mut mem, &mut hw).unwrap();
    let fr = t.frame();
    assert_eq!(fr.elr_el1, BASE + 0x400);
    assert_eq!(fr.sp_el0, cfg.stack_top);
    assert_eq!(fr.sp_el0 % 16, 0, "SP 16-byte aligned");
    assert_eq!(fr.x[0], cfg.challenge_va);
    assert_eq!(fr.x[1], 16);
    assert!(fr.x[2..].iter().all(|&r| r == 0), "x2..x30 zero");
    assert_eq!(fr.spsr_el1, 0, "EL0t, DAIF and NZCV clear");
    assert!(fr.targets_el0_a64());
    assert_eq!(t.pid(), 7);
    assert_eq!(f.live_frames(), THREE_FRAMES);
    assert_eq!(t.space().mapped_pages(), THREE_FRAMES);
    assert_eq!(t.space().guard_pages(), 1);
    assert_eq!(t.handles().live(), 3);
}

#[test]
fn file_thread_state_is_ignored() {
    let (mut f1, mut r1) = (frames(), ram());
    let (mut f2, mut r2) = (frames(), ram());
    let mut m1 = SliceMemory::new(RAM, &mut r1).unwrap();
    let mut m2 = SliceMemory::new(RAM, &mut r2).unwrap();
    let (mut h1, mut h2) = (Rec::default(), Rec::default());
    let clean = go(&image_three(false), &Config::V0, &mut f1, &mut m1, &mut h1).unwrap();
    let evil = go(&image_three(true), &Config::V0, &mut f2, &mut m2, &mut h2).unwrap();
    assert_eq!(clean.frame(), evil.frame());
    assert_eq!(evil.frame().spsr_el1, 0);
    assert_eq!(evil.frame().sp_el0, Config::V0.stack_top);
}

#[test]
fn memory_contents_and_permissions() {
    let img = image_three(false);
    let (segs, pc, _) = three();
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let cfg = Config::V0;
    let t = go(&img, &cfg, &mut f, &mut mem, &mut hw).unwrap();
    let s = t.space();
    let read = |va: u64, n: usize| {
        let (pa, _) = s.translate(va).unwrap();
        let mut b = vec![0; n];
        tirol_memory::PhysMem::read(&mem, pa, &mut b).unwrap();
        b
    };
    // Text: file bytes, then zeros to the end of the page; read-only and executable.
    let text = read(segs[0].va, PAGE as usize);
    assert_eq!(&text[..0x1000], &img[..0x1000]);
    assert!(text[0x1000..].iter().all(|&b| b == 0));
    assert_eq!(s.translate(segs[0].va).unwrap().1, Perm::RX);
    assert_eq!(
        s.probe(pc, Access::Exec),
        Probe::Mapped {
            pa: s.translate(pc).unwrap().0
        }
    );
    assert_eq!(s.probe(pc, Access::Write), Probe::Denied);
    // Data: 0x100 file bytes then zeroed BSS over both pages (RAM was 0xAA before).
    let d0 = read(segs[1].va, PAGE as usize);
    let d1 = read(segs[1].va + PAGE, PAGE as usize);
    assert_eq!(&d0[..0x100], &img[PAGE as usize..PAGE as usize + 0x100]);
    assert!(d0[0x100..].iter().all(|&b| b == 0), "BSS zeroed");
    assert!(d1.iter().all(|&b| b == 0), "BSS zeroed");
    assert_eq!(s.translate(segs[1].va + PAGE).unwrap().1, Perm::RW);
    assert_eq!(s.probe(segs[1].va, Access::Exec), Probe::Denied);
    // Read-only segment with no file bytes.
    assert!(read(segs[2].va, PAGE as usize).iter().all(|&b| b == 0));
    assert_eq!(s.translate(segs[2].va).unwrap().1, Perm::R);
    // Stack page RW and zero; guard below; the A04 probe address meets the guard.
    let stack = cfg.stack_top - PAGE;
    assert_eq!(s.translate(stack).unwrap().1, Perm::RW);
    assert!(read(stack, PAGE as usize).iter().all(|&b| b == 0));
    assert_eq!(
        s.probe(cfg.stack_top - 2 * PAGE, Access::Read),
        Probe::Guard
    );
    assert_eq!(
        s.probe(cfg.stack_top - PAGE - 1, Access::Read),
        Probe::Guard
    );
    assert_eq!(s.probe(cfg.stack_top, Access::Read), Probe::Unmapped);
    // Challenge: 16 bytes, read-only, rest of the page zero.
    let c = read(cfg.challenge_va, PAGE as usize);
    assert_eq!(&c[..16], &CHALLENGE);
    assert!(c[16..].iter().all(|&b| b == 0));
    assert_eq!(s.probe(cfg.challenge_va, Access::Write), Probe::Denied);
    assert_eq!(s.probe(cfg.challenge_va, Access::Exec), Probe::Denied);
}

#[test]
fn text_becomes_executable_only_after_its_bytes() {
    let img = image_three(false);
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    go(&img, &Config::V0, &mut f, &mut mem, &mut hw).unwrap();
    let t = &hw.0;
    assert!(
        t.iter()
            .all(|a| !matches!(a, Action::Map { perm, .. } if perm.exec())),
        "nothing is mapped executable"
    );
    let sync = t
        .iter()
        .position(|a| matches!(a, Action::SyncInstructions { va, .. } if *va == BASE))
        .expect("instruction sync for text");
    let prot = t
        .iter()
        .position(
            |a| matches!(a, Action::Protect { va, perm, .. } if *va == BASE && *perm == Perm::RX),
        )
        .expect("text protected RX");
    let last_map = t
        .iter()
        .rposition(|a| matches!(a, Action::Map { .. }))
        .unwrap();
    assert!(
        last_map < sync && sync < prot,
        "map, load, then sync and protect"
    );
}

#[test]
fn rollback_after_every_allocation() {
    let img = image_three(false);
    // Allocation index → the stage it lands in; index 1 is "after segment 0", 3 after
    // segment 1, 4 after segment 2 (stack), 5 after the stack (challenge).
    let expect = [
        Step::Map(0),
        Step::Map(1),
        Step::Map(1),
        Step::Map(2),
        Step::Stack,
        Step::Challenge,
    ];
    for (k, step) in expect.iter().enumerate() {
        let (mut base, mut ram) = (frames(), ram());
        let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
        let mut hw = Rec::default();
        let mut f = FailingFrames {
            inner: &mut base,
            calls: 0,
            fail_at: k,
        };
        let e = go(&img, &Config::V0, &mut f, &mut mem, &mut hw)
            .err()
            .unwrap();
        assert_eq!(
            e,
            Error::Memory {
                step: *step,
                err: tirol_memory::Error::OutOfMemory
            },
            "alloc {k}"
        );
        assert_eq!(base.live_frames(), 0, "alloc {k}: leaked frames");
        assert_eq!(base.live_asids(), 0, "alloc {k}: leaked ASID");
        if hw.0.iter().any(|a| matches!(a, Action::Map { .. })) {
            trace_released_all(&hw.0);
        }
        // The same ASID and frames launch cleanly afterwards.
        let t = go(&img, &Config::V0, &mut base, &mut mem, &mut hw).unwrap();
        assert_eq!(base.live_frames(), THREE_FRAMES);
        t.exit(&mut A06 {
            frames: &mut base,
            mem: &mut mem,
            hw: &mut hw,
        })
        .unwrap();
        assert_eq!(base.live_frames(), 0);
    }
}

#[test]
fn rollback_after_every_zero_fill_and_write() {
    let img = image_three(false);
    for zero_at in 0..=THREE_FRAMES {
        let (mut f, mut ram) = (frames(), ram());
        let mut inner = SliceMemory::new(RAM, &mut ram).unwrap();
        let mut mem = FailingMem::new(&mut inner, zero_at, usize::MAX);
        let mut hw = Rec::default();
        let r = go(&img, &Config::V0, &mut f, &mut mem, &mut hw);
        if zero_at == THREE_FRAMES {
            assert!(r.is_ok());
            continue;
        }
        assert!(
            matches!(r, Err(Error::Memory { .. })),
            "zero {zero_at}: {:?}",
            r.err()
        );
        assert_eq!((f.live_frames(), f.live_asids()), (0, 0), "zero {zero_at}");
    }
    let mut writes_ok = 0;
    for write_at in 0.. {
        let (mut f, mut ram) = (frames(), ram());
        let mut inner = SliceMemory::new(RAM, &mut ram).unwrap();
        let mut mem = FailingMem::new(&mut inner, usize::MAX, write_at);
        let mut hw = Rec::default();
        match go(&img, &Config::V0, &mut f, &mut mem, &mut hw) {
            Ok(_) => {
                writes_ok = write_at;
                break;
            }
            Err(e) => {
                assert!(
                    matches!(
                        e,
                        Error::Memory {
                            step: Step::Load(_) | Step::Challenge,
                            ..
                        }
                    ),
                    "write {write_at}: {e:?}"
                );
                assert_eq!(
                    (f.live_frames(), f.live_asids()),
                    (0, 0),
                    "write {write_at}"
                );
                trace_released_all(&hw.0);
            }
        }
    }
    // Text (one piece), data (one piece) and the challenge; the empty segment writes nothing.
    assert_eq!(writes_ok, 3);
}

#[test]
fn rejects_before_allocating() {
    let img = image_three(false);
    let p = plan(&img);
    let cases: Vec<(&str, Config, &[u8], i32, Reject)> = vec![
        ("pid 0", Config::V0, &img, 0, Reject::Pid),
        (
            "image shorter than the plan",
            Config::V0,
            &img[..PAGE as usize + 0x80],
            1,
            Reject::File(1),
        ),
        (
            "window below the text",
            Config {
                window: tirol_memory::Layout {
                    lo: 0x4000,
                    hi: BASE,
                },
                ..Config::V0
            },
            &img,
            1,
            Reject::Reserved,
        ),
        (
            "window ends inside the data segment",
            Config {
                window: tirol_memory::Layout {
                    lo: 0x4000,
                    hi: BASE + 2 * PAGE,
                },
                stack_top: 0x10000,
                challenge_va: 0x10000,
                max_pages: 64,
            },
            &img,
            1,
            Reject::Extent(1),
        ),
        (
            "stack over the text",
            Config {
                stack_top: BASE + PAGE,
                ..Config::V0
            },
            &img,
            1,
            Reject::Overlap(0),
        ),
        (
            "guard over the text",
            Config {
                stack_top: BASE + 2 * PAGE,
                ..Config::V0
            },
            &img,
            1,
            Reject::Overlap(0),
        ),
        (
            "challenge over the data",
            Config {
                challenge_va: BASE + 2 * PAGE,
                ..Config::V0
            },
            &img,
            1,
            Reject::Overlap(1),
        ),
        (
            "challenge on the stack",
            Config {
                challenge_va: Config::V0.stack_top - PAGE,
                ..Config::V0
            },
            &img,
            1,
            Reject::Reserved,
        ),
        (
            "challenge on the guard",
            Config {
                challenge_va: Config::V0.stack_top - 2 * PAGE,
                ..Config::V0
            },
            &img,
            1,
            Reject::Reserved,
        ),
        (
            "unaligned stack top",
            Config {
                stack_top: Config::V0.stack_top - 16,
                ..Config::V0
            },
            &img,
            1,
            Reject::Reserved,
        ),
        (
            "stack above the window",
            Config {
                stack_top: (1 << 47) + PAGE,
                ..Config::V0
            },
            &img,
            1,
            Reject::Reserved,
        ),
        (
            "budget one page short",
            Config {
                max_pages: THREE_FRAMES - 1,
                ..Config::V0
            },
            &img,
            1,
            Reject::Budget,
        ),
    ];
    for (name, cfg, bytes, pid, want) in cases {
        let (mut f, mut ram) = (frames(), ram());
        let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
        let mut hw = Rec::default();
        let r = launch::<SLOTS>(
            bytes,
            &p,
            &cfg,
            &CHALLENGE,
            pid,
            3,
            &mut A06 {
                frames: &mut f,
                mem: &mut mem,
                hw: &mut hw,
            },
        );
        assert_eq!(r.err(), Some(Error::Rejected(want)), "{name}");
        assert_eq!((f.live_frames(), f.live_asids()), (0, 0), "{name}");
        assert!(hw.0.is_empty(), "{name}");
    }
    // Exactly the budget passes.
    let (mut f, mut r) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut r).unwrap();
    let cfg = Config {
        max_pages: THREE_FRAMES,
        ..Config::V0
    };
    assert!(go(&img, &cfg, &mut f, &mut mem, &mut Rec::default()).is_ok());
    // Address-space table one slot short (6 pages + 1 guard).
    let (mut f, mut r) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut r).unwrap();
    let res = launch::<6>(
        &img,
        &p,
        &Config::V0,
        &CHALLENGE,
        1,
        3,
        &mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut Rec::default(),
        },
    );
    assert_eq!(res.err(), Some(Error::Rejected(Reject::Budget)));
    // A 4 KiB frame source cannot satisfy the v0 profile.
    let mut f4 = tirol_memory::FrameAllocator::<FRAMES>::new(
        tirol_memory::Granule::new(12).unwrap(),
        RAM,
        FRAMES as u64 * 4096,
        &[],
    )
    .unwrap();
    let mut r4 = ram();
    let mut mem = SliceMemory::new(RAM, &mut r4).unwrap();
    let r = launch::<SLOTS>(
        &img,
        &p,
        &Config::V0,
        &CHALLENGE,
        1,
        3,
        &mut A06 {
            frames: &mut f4,
            mem: &mut mem,
            hw: &mut Rec::default(),
        },
    );
    assert_eq!(r.err(), Some(Error::Rejected(Reject::Granule)));
}

fn seg(va: u64, mem: u64, off: u64, file: u64, max: u32, init: u32) -> Segment {
    Segment {
        va,
        memory_size: mem,
        file_offset: off,
        file_size: file,
        maximum: max,
        initial: init,
    }
}

#[test]
fn hostile_plans_a05_would_refuse() {
    let g = tirol_memory::Granule::K16;
    let text = seg(BASE, PAGE, 0, 0x1000, 5, 5);
    let pc = BASE + 0x400;
    let len = 0x1000;
    let c = |pc: u64, s: &[Segment]| check_segments(pc, s, len, &Config::V0, g, SLOTS);
    assert_eq!(c(pc, &[text]), Ok(()));
    assert_eq!(c(pc, &[]), Err(Reject::Segments));
    assert_eq!(c(pc, &[text; 9]), Err(Reject::Segments));
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, 0, 0x1000, 7, 5)]),
        Err(Reject::Perm(0)),
        "W+X maximum"
    );
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, 0, 0x1000, 7, 7)]),
        Err(Reject::Perm(0)),
        "W+X initial"
    );
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, 0, 0x1000, 1, 5)]),
        Err(Reject::Perm(0)),
        "initial above maximum"
    );
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, 0, 0x1000, 0x105, 5)]),
        Err(Reject::Perm(0)),
        "unknown bits"
    );
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, 0, 0x1000, 4, 4)]),
        Err(Reject::Perm(0)),
        "X without R"
    );
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, 0, 0x1000, 5, 1)]),
        Err(Reject::Entry),
        "PC not executable"
    );
    assert_eq!(
        c(BASE + 0x1000, &[text]),
        Err(Reject::Entry),
        "PC in zero fill"
    );
    assert_eq!(c(BASE + 0xffe, &[text]), Err(Reject::Entry), "PC unaligned");
    assert_eq!(
        c(BASE + 0x3ffc, &[seg(BASE, PAGE, 0, 0x1000, 5, 5)]),
        Err(Reject::Entry)
    );
    assert_eq!(
        c(pc, &[text, seg(BASE, PAGE, 0, 0, 1, 1)]),
        Err(Reject::Overlap(1))
    );
    assert_eq!(
        c(pc, &[text, seg(BASE - PAGE, 2 * PAGE, 0, 0, 1, 1)]),
        Err(Reject::Overlap(1))
    );
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, 0x800, 0x1000, 5, 5)]),
        Err(Reject::File(0)),
        "file past image"
    );
    assert_eq!(
        c(pc, &[seg(BASE, PAGE, u64::MAX, 2, 5, 5)]),
        Err(Reject::File(0)),
        "file offset wraps"
    );
    assert_eq!(
        c(pc, &[seg(BASE, 0x400, 0, 0x400, 5, 5)]),
        Err(Reject::Extent(0)),
        "short page"
    );
    assert_eq!(
        c(pc, &[seg(BASE, 0, 0, 0, 5, 5)]),
        Err(Reject::Extent(0)),
        "empty"
    );
    assert_eq!(
        c(pc, &[seg(BASE + 8, PAGE, 0, 0x1000, 5, 5)]),
        Err(Reject::Extent(0)),
        "unaligned VA"
    );
    assert_eq!(
        c(pc, &[text, seg(u64::MAX - PAGE + 1, PAGE, 0, 0, 1, 1)]),
        Err(Reject::Extent(1)),
        "wraps"
    );
    assert_eq!(
        c(pc, &[text, seg(0, PAGE, 0, 0, 1, 1)]),
        Err(Reject::Extent(1)),
        "null page"
    );
    assert_eq!(
        c(pc, &[text, seg(BASE + PAGE, PAGE, 0, 0x4001, 1, 1)]),
        Err(Reject::File(1)),
        "file > memory"
    );
    assert_eq!(
        c(pc, &[text, seg(BASE + PAGE, 64 * PAGE, 0, 0, 1, 1)]),
        Err(Reject::Budget),
        "more pages than the budget"
    );
}

#[test]
fn close_on_exit_is_ascending_and_frees_everything() {
    let img = image_three(false);
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let mut t = go(&img, &Config::V0, &mut f, &mut mem, &mut hw).unwrap();
    let h = t.handles_mut();
    assert!(h.close(1));
    assert!(!h.close(1), "double close");
    assert!(!h.close(-1) && !h.close(99));
    assert_eq!(h.open(Handle::Test(30)), Some(1), "lowest free");
    assert_eq!(h.open(Handle::Test(31)), Some(3));
    assert_eq!(h.open(Handle::Test(32)), Some(4));
    assert!(h.close(0));
    assert_eq!(h.open(Handle::Closed), None);
    for k in 0..4 {
        assert!(h.open(Handle::Test(40 + k)).is_some());
    }
    assert_eq!(h.open(Handle::Test(99)), None, "table full");
    assert_eq!(h.live(), HANDLES);
    assert_eq!(h.get(-3), Handle::Closed);
    assert_eq!(h.get(1000), Handle::Closed, "A04's invalid descriptor");
    hw.0.clear();
    let e = t
        .exit(&mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut hw,
        })
        .unwrap();
    assert_eq!(e.pid, 7);
    assert_eq!(&e.closed[..e.closed_count], &[0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(e.frames_released, THREE_FRAMES);
    assert_eq!(e.handles_left, 0);
    assert_eq!((f.live_frames(), f.live_asids()), (0, 0));
    let released =
        hw.0.iter()
            .filter(|a| matches!(a, Action::FrameReleased { .. }))
            .count();
    assert_eq!(released, THREE_FRAMES);
}

#[test]
fn close_all_leaves_nothing_open() {
    let mut h = Handles::v0();
    assert_eq!(h.open(Handle::Test(1)), Some(3));
    assert!(h.close(1));
    let (order, n) = h.close_all();
    assert_eq!(&order[..n], &[0, 2, 3]);
    assert_eq!(h.live(), 0);
    assert_eq!(h.get(0), Handle::Closed);
    assert_eq!(h.close_all().1, 0, "second close_all closes nothing");
}

#[test]
fn relaunch_after_exit_sees_fresh_memory() {
    let img = image_three(false);
    let (segs, _, _) = three();
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let t = go(&img, &Config::V0, &mut f, &mut mem, &mut hw).unwrap();
    // The task dirties its BSS and stack.
    t.space()
        .copy_out(&mut mem, segs[1].va + 0x200, &[0xee; 64])
        .unwrap();
    t.space()
        .copy_out(&mut mem, Config::V0.stack_top - 64, &[0xee; 64])
        .unwrap();
    t.exit(&mut A06 {
        frames: &mut f,
        mem: &mut mem,
        hw: &mut hw,
    })
    .unwrap();
    let t = go(&img, &Config::V0, &mut f, &mut mem, &mut hw).unwrap();
    let mut b = [0u8; 64];
    t.space().copy_in(&mem, segs[1].va + 0x200, &mut b).unwrap();
    assert_eq!(b, [0; 64]);
    t.space()
        .copy_in(&mem, Config::V0.stack_top - 64, &mut b)
        .unwrap();
    assert_eq!(b, [0; 64]);
    t.exit(&mut A06 {
        frames: &mut f,
        mem: &mut mem,
        hw: &mut hw,
    })
    .unwrap();
    assert_eq!(f.live_frames(), 0);
}

#[test]
fn two_live_tasks_do_not_share_frames() {
    let img = image_three(false);
    let p = plan(&img);
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let a = launch::<SLOTS>(
        &img,
        &p,
        &Config::V0,
        &CHALLENGE,
        1,
        1,
        &mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut hw,
        },
    )
    .unwrap();
    let dup = launch::<SLOTS>(
        &img,
        &p,
        &Config::V0,
        &CHALLENGE,
        2,
        1,
        &mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut hw,
        },
    );
    assert_eq!(
        dup.err(),
        Some(Error::Memory {
            step: Step::Space,
            err: tirol_memory::Error::Protection
        }),
        "live ASID reused"
    );
    let b = launch::<SLOTS>(
        &img,
        &p,
        &Config::V0,
        &CHALLENGE,
        2,
        2,
        &mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut hw,
        },
    )
    .unwrap();
    assert_eq!(f.live_frames(), 2 * THREE_FRAMES);
    assert_ne!(a.space().translate(BASE), b.space().translate(BASE));
    a.exit(&mut A06 {
        frames: &mut f,
        mem: &mut mem,
        hw: &mut hw,
    })
    .unwrap();
    assert_eq!(f.owned_by(2), THREE_FRAMES);
    b.exit(&mut A06 {
        frames: &mut f,
        mem: &mut mem,
        hw: &mut hw,
    })
    .unwrap();
    assert_eq!(f.live_frames(), 0);
}

/// B05-1 through the plain A06 backend: the stack frame is released only after its
/// translation is invalidated and a barrier completes.
#[test]
fn thread_stack_unmap_invalidates_then_releases() {
    let img = image_three(false);
    let (mut f, mut ram) = (frames(), ram());
    let mut mem = SliceMemory::new(RAM, &mut ram).unwrap();
    let mut hw = Rec::default();
    let mut t = go(&img, &Config::V0, &mut f, &mut mem, &mut hw).unwrap();
    let base = f.live_frames();
    let va = Config::V0.stack_top - 3 * PAGE;
    let mut be = A06 {
        frames: &mut f,
        mem: &mut mem,
        hw: &mut hw,
    };
    be.map_zeroed(t.space_mut(), va, PAGE, Perm::RW, Perm::RW)
        .unwrap();
    t.space_mut().map_guard(va - PAGE, PAGE).unwrap();
    let (pa, _) = t.space().translate(va).unwrap();
    be.hw.0.clear();
    be.unmap(t.space_mut(), va - PAGE, 2 * PAGE).unwrap();
    assert_eq!(
        hw.0,
        vec![
            Action::Unmap { asid: 3, va },
            Action::InvalidateVa { asid: 3, va },
            Action::Barrier,
            Action::FrameReleased { pa },
        ]
    );
    assert_eq!(f.live_frames(), base);
    assert_eq!(t.space().translate(va), None);
    let e = t
        .exit(&mut A06 {
            frames: &mut f,
            mem: &mut mem,
            hw: &mut hw,
        })
        .unwrap();
    assert_eq!(e.frames_released, THREE_FRAMES);
    assert_eq!((f.live_frames(), f.live_asids()), (0, 0));
}
