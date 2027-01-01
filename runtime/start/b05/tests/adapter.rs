//! C05 -> B05 adapter over B05's real `launch` (A06 backend, host memory).
use tirol_memory::{Access, Action, FrameAllocator, Granule, HwSink, Perm, Probe, SliceMemory};
use tirol_start::handoff::Handoff;
use tirol_start_b05::{seed, AdaptError};
use tirol_tasks::{launch, Config, Task, A06};

const PAGE: u64 = 0x4000;
const RAM: u64 = 0x4000_0000;
const FRAMES: usize = 16;
const TEXT: u64 = 0x1_0000_0000;
const CHAL: [u8; 16] = *b"B05 challenge v0";

#[derive(Default)]
struct Rec(Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

/// Smallest static executable A05 takes: one r-x text page and LC_UNIXTHREAD.
fn static_image(flags: u32) -> Vec<u8> {
    let mut b = vec![0u8; 0x1000];
    let w32 = |b: &mut Vec<u8>, o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    let w64 = |b: &mut Vec<u8>, o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    for (i, v) in [0xfeed_facf, 0x0100_000c, 0, 2, 2, 72 + 288, flags, 0]
        .into_iter()
        .enumerate()
    {
        w32(&mut b, 4 * i, v);
    }
    let s = 32;
    w32(&mut b, s, 0x19);
    w32(&mut b, s + 4, 72);
    w64(&mut b, s + 24, TEXT);
    w64(&mut b, s + 32, PAGE);
    w64(&mut b, s + 40, 0);
    w64(&mut b, s + 48, 0x1000);
    w32(&mut b, s + 56, 5);
    w32(&mut b, s + 60, 5);
    let t = s + 72;
    w32(&mut b, t, 5);
    w32(&mut b, t + 4, 288);
    w32(&mut b, t + 8, 6);
    w32(&mut b, t + 12, 68);
    w64(&mut b, t + 16 + 32 * 8, TEXT + 0x800);
    b
}

fn handoff(stack_block: u64) -> Vec<u8> {
    Handoff {
        page_size: PAGE,
        main_header: TEXT,
        main_entry: TEXT + 0x800,
        interp_header: 0,
        exit_pc: 0,
        store_va: 0,
        store_size: 0,
        stack_block,
        inits: &[],
        images: &[(TEXT, 0)],
        main_path: "/bin/static",
        interp_path: "",
    }
    .encode()
    .unwrap()
}

struct World {
    ram: Vec<u8>,
    frames: Box<FrameAllocator<FRAMES>>,
    hw: Rec,
}

fn world() -> World {
    World {
        ram: vec![0xAA; FRAMES * PAGE as usize],
        frames: Box::new(
            FrameAllocator::new(Granule::K16, RAM, FRAMES as u64 * PAGE, &[]).unwrap(),
        ),
        hw: Rec::default(),
    }
}

fn b05_launch(w: &mut World, img: &[u8]) -> Task<32> {
    let plan = tirol_image::parse(img).expect("A05 plan");
    let mut mem = SliceMemory::new(RAM, &mut w.ram).unwrap();
    launch::<32>(
        img,
        &plan,
        &Config::V0,
        &CHAL,
        7,
        3,
        &mut A06 {
            frames: &mut *w.frames,
            mem: &mut mem,
            hw: &mut w.hw,
        },
    )
    .unwrap()
}

fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

const ARGS: [&str; 4] = ["/bin/static", "hello world", "", "tab\there"];
const ENV: [&str; 2] = ["A=1", "EMPTY="];
const APPLE: [&str; 1] = ["executable_path=/bin/static"];

#[test]
fn c05_layout_through_b05_task() {
    let cfg = Config::V0;
    let mut w = world();
    let img = static_image(1);
    let mut t = b05_launch(&mut w, &img);
    let b05_pc = t.frame().elr_el1;
    let sp_guess = cfg.stack_top - 0x200;
    let h = handoff(sp_guess);
    let e = {
        let mut mem = SliceMemory::new(RAM, &mut w.ram).unwrap();
        let e = seed(&mut t, &mut mem, &cfg, PAGE, &ARGS, &ENV, &APPLE, &h).unwrap();
        // Frame: B05's pc, C05's sp/x0, everything else zero, EL0t.
        let f = t.frame();
        assert_eq!(f.elr_el1, b05_pc);
        assert_eq!((f.sp_el0, f.x[0], f.spsr_el1), (e.sp, cfg.challenge_va, 0));
        assert!(
            f.x[1..].iter().all(|&r| r == 0),
            "x1 (B05's challenge length) .. x30 zero"
        );
        assert_eq!(e.sp % 16, 0);
        // Argument block read back through the task's own translation.
        let mut b = vec![0u8; (cfg.stack_top - e.sp) as usize];
        t.space().copy_in(&mem, e.sp, &mut b).unwrap();
        assert_eq!(u64_at(&b, 0), 4);
        let cstr = |p: u64| {
            let o = (p - e.sp) as usize;
            let n = b[o..].iter().position(|&c| c == 0).unwrap();
            std::str::from_utf8(&b[o..o + n]).unwrap().to_string()
        };
        let mut w8 = 8;
        let mut group = || {
            let mut g = vec![];
            loop {
                let p = u64_at(&b, w8);
                w8 += 8;
                if p == 0 {
                    return g;
                }
                assert!(p > e.sp && p < cfg.stack_top);
                g.push(cstr(p));
            }
        };
        assert_eq!(group(), ARGS);
        assert_eq!(group(), ENV);
        assert_eq!(group(), APPLE);
        // Handoff: readable at x0, read-only to EL0, B05's challenge bytes gone.
        let mut hb = vec![0u8; PAGE as usize];
        t.space().copy_in(&mem, cfg.challenge_va, &mut hb).unwrap();
        assert_eq!(&hb[..h.len()], &h[..]);
        assert!(hb[h.len()..].iter().all(|&c| c == 0));
        assert_eq!(t.space().translate(cfg.challenge_va).unwrap().1, Perm::R);
        assert_eq!(
            t.space().probe(cfg.challenge_va, Access::Write),
            Probe::Denied
        );
        assert_eq!(
            t.space().probe(cfg.stack_top - 2 * PAGE, Access::Read),
            Probe::Guard
        );
        e
    };
    // B05's exit still releases everything.
    let mut mem = SliceMemory::new(RAM, &mut w.ram).unwrap();
    let x = t
        .exit(&mut A06 {
            frames: &mut *w.frames,
            mem: &mut mem,
            hw: &mut w.hw,
        })
        .unwrap();
    assert!(x.frames_released >= 3 && e.pc == b05_pc);
}

#[test]
fn refusals_write_nothing() {
    let cfg = Config::V0;
    let mut w = world();
    let img = static_image(1);
    let mut t = b05_launch(&mut w, &img);
    let before = (*t.frame(), w.ram.clone());
    let big = "x".repeat(PAGE as usize);
    let h = handoff(0);
    let mut mem = SliceMemory::new(RAM, &mut w.ram).unwrap();
    // Block larger than B05's single stack page (C05 allows 64 KiB of strings).
    let r = seed(
        &mut t,
        &mut mem,
        &cfg,
        PAGE,
        &["/bin/static", &big],
        &[],
        &[],
        &h,
    );
    assert!(matches!(r, Err(AdaptError::StackTooSmall { .. })), "{r:?}");
    // Handoff larger than the challenge page.
    let r = seed(
        &mut t,
        &mut mem,
        &cfg,
        PAGE,
        &ARGS,
        &[],
        &[],
        &vec![0; PAGE as usize + 1],
    );
    assert!(
        matches!(r, Err(AdaptError::HandoffTooLarge { .. })),
        "{r:?}"
    );
    // C05's own bounds still apply.
    let r = seed(&mut t, &mut mem, &cfg, PAGE, &[], &[], &[], &h);
    assert!(matches!(r, Err(AdaptError::Args(_))), "{r:?}");
    drop(mem);
    assert_eq!(*t.frame(), before.0, "frame untouched");
    assert!(w.ram == before.1, "memory untouched");
    assert_eq!(t.frame().x[1], 16, "still B05's v0 entry");
}

#[test]
fn b05_refuses_dynamic_executables() {
    // The gap behind the proposed B05 extension: any dyld-linked executable carries
    // MH_DYLDLINK (0x4) and MH_PIE (0x200000); A05, and therefore B05, refuses it.
    assert!(tirol_image::parse(&static_image(1)).is_ok());
    for flags in [0x4, 0x20_0000, 0x20_0085] {
        assert_eq!(
            tirol_image::parse(&static_image(flags)).unwrap_err(),
            tirol_image::Error::Header,
            "{flags:#x}"
        );
    }
}
