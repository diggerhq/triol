//! B07 over B05's A06 backend: static equivalence with B05 and every refusal before entry.
//! C05's dynamic program is in c05/ (needs runtime/start).
use tirol_launch::{check, from_prepared, Error, Reject};
use tirol_memory::{Action, AddressSpace, FrameAllocator, Granule, HwSink, Perm, SliceMemory};
use tirol_tasks::{launch as b05_launch, Backend, Config, A06};
use tirol_traps::TrapFrame;

const PAGE: u64 = 0x4000;
const RAM: u64 = 0x4800_0000;
const FRAMES: usize = 128;
const SLOTS: usize = 128;
const TEXT: u64 = 0x1_0000_0000;
const CHAL: [u8; 16] = *b"B07 challenge v0";

#[derive(Default)]
struct Rec(Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

struct World {
    ram: Vec<u8>,
    frames: Box<FrameAllocator<FRAMES>>,
    hw: Rec,
}
impl World {
    fn new() -> World {
        World {
            ram: vec![0xAA; FRAMES * PAGE as usize],
            frames: Box::new(
                FrameAllocator::new(Granule::K16, RAM, FRAMES as u64 * PAGE, &[]).unwrap(),
            ),
            hw: Rec::default(),
        }
    }
    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut A06<'_, FrameAllocator<FRAMES>, SliceMemory<'_>, Rec>) -> R,
    ) -> R {
        let mut mem = SliceMemory::new(RAM, &mut self.ram).unwrap();
        f(&mut A06 {
            frames: &mut *self.frames,
            mem: &mut mem,
            hw: &mut self.hw,
        })
    }
    /// Nothing held: every frame free, no ASID claimed.
    fn clean(&self) -> bool {
        self.frames.live_frames() == 0 && self.frames.live_asids() == 0
    }
}

/// Smallest static executable A05 takes: one r-x text page and LC_UNIXTHREAD at +0x800.
fn static_image() -> Vec<u8> {
    let mut b = vec![0u8; 0x1000];
    let w32 = |b: &mut Vec<u8>, o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    let w64 = |b: &mut Vec<u8>, o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    for (i, v) in [0xfeed_facf, 0x0100_000c, 0, 2, 2, 72 + 288, 1, 0]
        .into_iter()
        .enumerate()
    {
        w32(&mut b, 4 * i, v);
    }
    let (s, t) = (32, 32 + 72);
    for (o, v) in [(0, 0x19), (4, 72), (56, 5), (60, 5)] {
        w32(&mut b, s + o, v);
    }
    for (o, v) in [(24, TEXT), (32, PAGE), (40, 0), (48, 0x1000)] {
        w64(&mut b, s + o, v);
    }
    for (o, v) in [(0, 5), (4, 288), (8, 6), (12, 68)] {
        w32(&mut b, t + o, v);
    }
    w64(&mut b, t + 16 + 32 * 8, TEXT + 0x800);
    b
}

/// What B05's launch builds for `static_image`, prepared by hand through B05's backend.
fn prepare_static(w: &mut World, img: &[u8]) -> AddressSpace<SLOTS> {
    let cfg = Config::V0;
    w.with(|be| {
        let mut s: AddressSpace<SLOTS> = be.create(3, cfg.window).unwrap();
        be.map_zeroed(&mut s, TEXT, PAGE, Perm::R, Perm::RX)
            .unwrap();
        be.kernel_write(&s, TEXT, img).unwrap();
        be.protect(&mut s, TEXT, PAGE, Perm::RX).unwrap();
        be.map_zeroed(&mut s, cfg.stack_top - PAGE, PAGE, Perm::RW, Perm::RW)
            .unwrap();
        s.map_guard(cfg.stack_top - 2 * PAGE, PAGE).unwrap();
        be.map_zeroed(&mut s, cfg.challenge_va, PAGE, Perm::R, Perm::R)
            .unwrap();
        be.kernel_write(&s, cfg.challenge_va, &CHAL).unwrap();
        s
    })
}

#[test]
fn static_launch_matches_b05() {
    let img = static_image();
    let plan = tirol_image::parse(&img).unwrap();
    let cfg = Config::V0;
    let mut w = World::new();

    // B05's own launch and exit: the reference. Then the same space prepared by hand through
    // B05's backend, launched by B07.
    let t = w
        .with(|be| b05_launch::<SLOTS>(&img, &plan, &cfg, &CHAL, 7, 3, be))
        .unwrap();
    let b05_frame = *t.frame();
    let b05_pages = t.space().mapped_pages();
    let b05_handles = [0, 1, 2, 3].map(|fd| t.handles().get(fd));
    let b05_exit = w.with(|be| t.exit(be)).unwrap();
    assert!(w.clean());

    let space = prepare_static(&mut w, &img);
    let t = w.with(|be| from_prepared(7, space, b05_frame, be)).unwrap();
    assert_eq!(*t.frame(), b05_frame);
    assert_eq!(t.space().mapped_pages(), b05_pages);
    assert_eq!([0, 1, 2, 3].map(|fd| t.handles().get(fd)), b05_handles);
    let b07_exit = w.with(|be| t.exit(be)).unwrap();
    assert_eq!(b07_exit, b05_exit, "same exit record as B05");
    assert!(w.clean(), "same teardown: no frame, no ASID left");
}

#[test]
fn empty_space_refused() {
    let mut w = World::new();
    let space: AddressSpace<SLOTS> = w.with(|be| be.create(4, Config::V0.window)).unwrap();
    let f = TrapFrame::new_user(TEXT, 0x6_0000_0000);
    let r = w.with(|be| from_prepared(1, space, f, be));
    assert_eq!(r.err(), Some(Error::Rejected(Reject::Empty)));
    assert!(w.clean());
}

#[test]
fn refused_before_entry_and_torn_down() {
    let img = static_image();
    let cfg = Config::V0;
    let (top, chal, pc) = (cfg.stack_top, cfg.challenge_va, TEXT + 0x800);
    type Mut = fn(&mut TrapFrame) -> i32;
    let cases: &[(&str, Mut, Reject)] = &[
        (
            "pc unmapped",
            |f| {
                f.elr_el1 = 0x4_0000_0000;
                1
            },
            Reject::PcNotExecutable(0x4_0000_0000),
        ),
        (
            "pc on stack",
            |f| {
                f.elr_el1 = Config::V0.stack_top - PAGE;
                1
            },
            Reject::PcNotExecutable(top - PAGE),
        ),
        (
            "pc in challenge page",
            |f| {
                f.elr_el1 = Config::V0.challenge_va;
                1
            },
            Reject::PcNotExecutable(chal),
        ),
        (
            "pc past the window",
            |f| {
                f.elr_el1 = 1 << 47;
                1
            },
            Reject::PcNotExecutable(1 << 47),
        ),
        (
            "pc misaligned",
            |f| {
                f.elr_el1 += 2;
                1
            },
            Reject::PcAlign(pc + 2),
        ),
        (
            "sp unmapped",
            |f| {
                f.sp_el0 = 0x6_0000_0000;
                1
            },
            Reject::SpNotWritable(0x6_0000_0000),
        ),
        (
            "sp at stack floor",
            |f| {
                f.sp_el0 = Config::V0.stack_top - PAGE;
                1
            },
            Reject::SpNotWritable(top - PAGE),
        ),
        (
            "sp in text",
            |f| {
                f.sp_el0 = TEXT + PAGE;
                1
            },
            Reject::SpNotWritable(TEXT + PAGE),
        ),
        (
            "sp in challenge page",
            |f| {
                f.sp_el0 = Config::V0.challenge_va + PAGE;
                1
            },
            Reject::SpNotWritable(chal + PAGE),
        ),
        (
            "sp zero",
            |f| {
                f.sp_el0 = 0;
                1
            },
            Reject::SpNotWritable(0),
        ),
        (
            "sp misaligned",
            |f| {
                f.sp_el0 -= 8;
                1
            },
            Reject::SpAlign(top - 8),
        ),
        (
            "spsr EL1h",
            |f| {
                f.spsr_el1 = 0x5;
                1
            },
            Reject::Spsr(0x5),
        ),
        (
            "spsr DAIF masked",
            |f| {
                f.spsr_el1 = 0x3c0;
                1
            },
            Reject::Spsr(0x3c0),
        ),
        ("pid zero", |_| 0, Reject::Pid),
        ("pid negative", |_| -1, Reject::Pid),
    ];
    // The unmodified frame is accepted, so each case fails for its own reason.
    let mut w = World::new();
    let space = prepare_static(&mut w, &img);
    let good = TrapFrame::new_user(pc, top);
    assert_eq!(check(&space, 1, &good), Ok(()));
    w.with(|be| be.destroy(space)).unwrap();
    for (name, m, want) in cases {
        let mut w = World::new();
        let space = prepare_static(&mut w, &img);
        let mut f = good;
        let pid = m(&mut f);
        assert_eq!(check(&space, pid, &f), Err(*want), "{name}");
        let r = w.with(|be| from_prepared(pid, space, f, be));
        assert_eq!(r.err(), Some(Error::Rejected(*want)), "{name}");
        assert!(w.clean(), "{name}: refused space torn down");
    }
}

// ---------------------------------------------------------------- F08-4: TSD and counter

use tirol_launch::{launch, El0Regs, CNTKCTL_EL0VCTEN, TSD_WORDS};
use tirol_memory::{Access, Probe};

/// Below the challenge page, far from text and stack: unmapped in `prepare_static`.
const TSD: u64 = 0x7fff_ffe0_0000;

fn page_words(w: &World, space: &AddressSpace<SLOTS>, va: u64) -> Vec<u64> {
    let Probe::Mapped { pa } = space.probe(va, Access::Read) else {
        panic!("{va:#x} not mapped");
    };
    let o = (pa - RAM) as usize;
    w.ram[o..o + PAGE as usize]
        .chunks(8)
        .map(|c| u64::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

#[test]
fn launch_maps_zeroed_tsd_with_self_in_slot_0() {
    let img = static_image();
    let cfg = Config::V0;
    let mut w = World::new(); // RAM starts 0xAA, so zeroing is observable
    let space = prepare_static(&mut w, &img);
    let before = space.mapped_pages();
    let good = TrapFrame::new_user(TEXT + 0x800, cfg.stack_top);
    let t = w.with(|be| launch(7, space, good, TSD, be)).unwrap();
    assert_eq!(*t.frame(), good, "frame untouched");
    assert_eq!(t.space().mapped_pages(), before + 1, "exactly one TSD page");
    assert!(matches!(
        t.space().probe(TSD, Access::Write),
        Probe::Mapped { .. }
    ));
    assert!(
        !matches!(t.space().probe(TSD, Access::Exec), Probe::Mapped { .. }),
        "TSD not executable"
    );
    let words = page_words(&w, t.space(), TSD);
    assert!(words.len() >= TSD_WORDS);
    assert_eq!(words[0], TSD, "slot 0 is self");
    assert!(words[1..].iter().all(|&x| x == 0), "slots 1.. zeroed");
    assert_eq!(
        t.el0_regs(),
        El0Regs {
            tpidrro_el0: TSD,
            cntkctl_el1: CNTKCTL_EL0VCTEN
        }
    );
    assert_eq!(CNTKCTL_EL0VCTEN, 0b10);
    let x = w.with(|be| t.exit(be)).unwrap();
    assert_eq!(x.frames_released, before + 1);
    assert!(w.clean(), "TSD frame returned with the space");
}

#[test]
fn from_prepared_has_no_tsd() {
    let img = static_image();
    let mut w = World::new();
    let space = prepare_static(&mut w, &img);
    let f = TrapFrame::new_user(TEXT + 0x800, Config::V0.stack_top);
    let t = w.with(|be| from_prepared(7, space, f, be)).unwrap();
    assert_eq!(t.el0_regs().tpidrro_el0, 0);
    w.with(|be| t.exit(be)).unwrap();
    assert!(w.clean());
}

#[test]
fn tsd_refused_and_torn_down() {
    let img = static_image();
    let cfg = Config::V0;
    let good = TrapFrame::new_user(TEXT + 0x800, cfg.stack_top);
    let cases: &[(&str, u64)] = &[
        ("zero", 0),
        ("not page aligned", TSD + 0x1000),
        ("not 8-aligned", TSD + 4),
        ("on text", TEXT),
        ("on stack", cfg.stack_top - PAGE),
        ("on guard", cfg.stack_top - 2 * PAGE),
        ("on challenge", cfg.challenge_va),
    ];
    for &(name, va) in cases {
        let mut w = World::new();
        let space = prepare_static(&mut w, &img);
        let r = w.with(|be| launch(7, space, good, va, be));
        assert_eq!(r.err(), Some(Error::Rejected(Reject::Tsd(va))), "{name}");
        assert!(w.clean(), "{name}: torn down");
    }
    // Past the window: the page probes unmapped, A06 refuses the map, space destroyed.
    let mut w = World::new();
    let space = prepare_static(&mut w, &img);
    let r = w.with(|be| launch(7, space, good, 1 << 47, be)).err();
    assert!(matches!(r, Some(Error::TsdMemory(_, None))), "{r:?}");
    assert!(w.clean());
    // A bad frame is refused for its own reason before the TSD is looked at.
    let mut w = World::new();
    let space = prepare_static(&mut w, &img);
    let mut f = good;
    f.sp_el0 -= 8;
    let r = w.with(|be| launch(7, space, f, 0, be));
    assert_eq!(
        r.err(),
        Some(Error::Rejected(Reject::SpAlign(cfg.stack_top - 8)))
    );
    assert!(w.clean());
}
