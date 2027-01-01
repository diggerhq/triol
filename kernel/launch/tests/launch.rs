//! B07 over B05's A06 backend: static equivalence with B05, C05's dynamic program, and
//! every refusal before entry.
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use tirol_launch::{check, from_prepared, Error, Reject};
use tirol_memory::{
    Action, AddressSpace, FrameAllocator, Granule, HwSink, Layout, Perm, SliceMemory,
};
use tirol_start::{launch as c05_launch, GuestStore, Kind, LaunchRequest, Launched};
use tirol_tasks::{launch as b05_launch, Backend, Config, Handle, A06};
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

#[test]
fn static_launch_matches_b05() {
    let img = static_image();
    let plan = tirol_image::parse(&img).unwrap();
    let cfg = Config::V0;
    let mut w = World::new();

    // B05's own launch and exit: the reference.
    let t = w
        .with(|be| b05_launch::<SLOTS>(&img, &plan, &cfg, &CHAL, 7, 3, be))
        .unwrap();
    let b05_frame = *t.frame();
    let b05_pages = t.space().mapped_pages();
    let b05_handles = [0, 1, 2, 3].map(|fd| t.handles().get(fd));
    let b05_exit = w.with(|be| t.exit(be)).unwrap();
    assert!(w.clean());

    // The same space prepared by hand through B05's backend, then launched by B07.
    let space = w.with(|be| {
        let mut s: AddressSpace<SLOTS> = be.create(3, cfg.window).unwrap();
        be.map_zeroed(&mut s, TEXT, PAGE, Perm::R, Perm::RX)
            .unwrap();
        be.kernel_write(&s, TEXT, &img).unwrap();
        be.protect(&mut s, TEXT, PAGE, Perm::RX).unwrap();
        be.map_zeroed(&mut s, cfg.stack_top - PAGE, PAGE, Perm::RW, Perm::RW)
            .unwrap();
        be.map_zeroed(&mut s, cfg.challenge_va, PAGE, Perm::R, Perm::R)
            .unwrap();
        be.kernel_write(&s, cfg.challenge_va, &CHAL).unwrap();
        s
    });
    let t = w.with(|be| from_prepared(7, space, b05_frame, be)).unwrap();
    assert_eq!(*t.frame(), b05_frame);
    assert_eq!(t.space().mapped_pages(), b05_pages);
    assert_eq!([0, 1, 2, 3].map(|fd| t.handles().get(fd)), b05_handles);
    let b07_exit = w.with(|be| t.exit(be)).unwrap();
    assert_eq!(b07_exit, b05_exit, "same exit record as B05");
    assert!(w.clean(), "same teardown: no frame, no ASID left");
}

// ---- C05's dynamic program --------------------------------------------------------------

fn fixtures() -> &'static PathBuf {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let start = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/start");
        let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/b07-fixtures");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        for s in ["fixtures/build.sh", "guest/build.sh"] {
            assert!(
                Command::new("sh")
                    .arg(start.join(s))
                    .arg(&out)
                    .status()
                    .unwrap()
                    .success(),
                "{s}"
            );
        }
        out
    })
}

fn store() -> GuestStore {
    let d = fixtures();
    let mut s = GuestStore::new();
    for (p, f, k) in [
        ("/bin/c05prog", "c05prog", Kind::Executable),
        (
            "/usr/lib/libSystem.B.dylib",
            "libSystem.B.dylib",
            Kind::Dylib,
        ),
        ("/usr/lib/libc05fix.dylib", "libc05fix.dylib", Kind::Dylib),
        ("/usr/lib/dyld", "dyld", Kind::Interpreter),
    ] {
        s.add(p, k, std::fs::read(d.join(f)).unwrap()).unwrap();
    }
    s
}

/// C05 prepares the space with the frames B07's backend will later release.
fn prepare(w: &mut World, s: &GuestStore) -> (AddressSpace<SLOTS>, Launched) {
    let mut space = AddressSpace::<SLOTS>::new(
        &mut *w.frames,
        5,
        Layout {
            lo: 1 << 32,
            hi: 1 << 47,
        },
    )
    .unwrap();
    let slides = [
        ("/bin/c05prog", 0x1_0000_0000),
        ("/usr/lib/libSystem.B.dylib", 0x2_0000_0000),
        ("/usr/lib/libc05fix.dylib", 0x2_1000_0000),
    ];
    let req = LaunchRequest {
        main: "/bin/c05prog",
        slides: &slides,
        interp_slide: 0x3_0000_0000,
        store_va: 0x5_0000_0000,
        handoff_va: 0x5_8000_0000,
        stack_top: 0x6_0000_0000,
        stack_size: 0x4_0000,
        args: &["/bin/c05prog"],
        env: &[],
    };
    let mut mem = SliceMemory::new(RAM, &mut w.ram).unwrap();
    let l = c05_launch(s, &req, &mut space, &mut *w.frames, &mut mem, &mut w.hw).unwrap();
    (space, l)
}

#[test]
fn c05_dynamic_program_launches_and_tears_down() {
    let s = store();
    let mut w = World::new();
    let (space, l) = prepare(&mut w, &s);
    let pages = space.mapped_pages();
    let frame = l.entry.frame();
    let t = w.with(|be| from_prepared(0x4b0, space, frame, be)).unwrap();
    assert_eq!(*t.frame(), frame);
    assert_eq!(
        (t.frame().elr_el1, t.frame().sp_el0, t.frame().x[0]),
        (l.entry.pc, l.entry.sp, l.entry.x0)
    );
    assert!(t.frame().x[1..].iter().all(|&r| r == 0));
    assert_eq!(t.handles().get(1), Handle::Stdout);
    let x = w.with(|be| t.exit(be)).unwrap();
    assert_eq!(
        (x.pid, x.closed_count, x.handles_left, x.frames_released),
        (0x4b0, 3, 0, pages)
    );
    assert!(w.clean(), "every frame and the ASID returned");
}

#[test]
fn refused_before_entry_and_torn_down() {
    let s = store();
    type Mut = fn(&mut TrapFrame, &Launched) -> i32;
    let cases: &[(&str, Mut, fn(&Launched) -> Reject)] = &[
        (
            "pc unmapped",
            |f, _| {
                f.elr_el1 = 0x4_0000_0000;
                1
            },
            |_| Reject::PcNotExecutable(0x4_0000_0000),
        ),
        (
            "pc on stack",
            |f, l| {
                f.elr_el1 = l.stack.1 - PAGE;
                1
            },
            |l| Reject::PcNotExecutable(l.stack.1 - PAGE),
        ),
        (
            "pc in handoff",
            |f, l| {
                f.elr_el1 = l.handoff.0;
                1
            },
            |l| Reject::PcNotExecutable(l.handoff.0),
        ),
        (
            "pc misaligned",
            |f, _| {
                f.elr_el1 += 2;
                1
            },
            |l| Reject::PcAlign(l.entry.pc + 2),
        ),
        (
            "pc past 2^47",
            |f, _| {
                f.elr_el1 = 1 << 47;
                1
            },
            |_| Reject::PcNotExecutable(1 << 47),
        ),
        (
            "sp unmapped",
            |f, _| {
                f.sp_el0 = 0x7_0000_0000;
                1
            },
            |_| Reject::SpNotWritable(0x7_0000_0000),
        ),
        (
            "sp on guard",
            |f, l| {
                f.sp_el0 = l.guard.0 + 16;
                1
            },
            |l| Reject::SpNotWritable(l.guard.0 + 16),
        ),
        (
            "sp in handoff",
            |f, l| {
                f.sp_el0 = l.handoff.0 + 0x100;
                1
            },
            |l| Reject::SpNotWritable(l.handoff.0 + 0x100),
        ),
        (
            "sp in text",
            |f, l| {
                f.sp_el0 = l.entry.pc & !0xf;
                1
            },
            |l| Reject::SpNotWritable(l.entry.pc & !0xf),
        ),
        (
            "sp zero",
            |f, _| {
                f.sp_el0 = 0;
                1
            },
            |_| Reject::SpNotWritable(0),
        ),
        (
            "sp misaligned",
            |f, _| {
                f.sp_el0 -= 8;
                1
            },
            |l| Reject::SpAlign(l.entry.sp - 8),
        ),
        (
            "spsr EL1h",
            |f, _| {
                f.spsr_el1 = 0x3c5;
                1
            },
            |_| Reject::Spsr(0x3c5),
        ),
        (
            "spsr DAIF masked",
            |f, _| {
                f.spsr_el1 = 0x3c0;
                1
            },
            |_| Reject::Spsr(0x3c0),
        ),
        ("pid zero", |_, _| 0, |_| Reject::Pid),
        ("pid negative", |_, _| -1, |_| Reject::Pid),
    ];
    for (name, m, want) in cases {
        let mut w = World::new();
        let (space, l) = prepare(&mut w, &s);
        let mut f = l.entry.frame();
        let pid = m(&mut f, &l);
        assert_eq!(check(&space, pid, &f), Err(want(&l)), "{name}");
        let r = w.with(|be| from_prepared(pid, space, f, be));
        assert_eq!(r.err(), Some(Error::Rejected(want(&l))), "{name}");
        assert!(w.clean(), "{name}: refused space torn down");
    }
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
