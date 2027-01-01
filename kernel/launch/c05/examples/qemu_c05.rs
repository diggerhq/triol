//! QEMU input for C05's dynamic test program, launched through B07.
//!
//! C05 prepares the space; B07 checks it and builds the task; the descriptor for C05's
//! EL1 test harness (`runtime/start/harness`, format in `runtime/start/src/bin/tstart.rs`)
//! takes pc/sp/x0/spsr from the B07 task's frame. After writing it, the task exits through
//! B07 and the example checks that nothing is left.
//!
//!   qemu_c05 FIXTURES OUT SET [bad-sp|bad-pc]      SET: s1 | s2 (same as runtime/start/tools/run.py)
//! Refusal: prints `REFUSED <reject>`, writes nothing, exit 3.
use std::collections::BTreeMap;
use tirol_launch::from_prepared;
use tirol_memory::{Action, AddressSpace, FrameAllocator, Granule, HwSink, Layout, SliceMemory};
use tirol_start::{launch, GuestStore, Kind, LaunchRequest};
use tirol_tasks::A06;

const PAGE: u64 = 0x4000;
const FRAMES: usize = 512;
const SLOTS: usize = 512;
const RAM_BASE: u64 = 0x4800_0000;
const DESC_MAGIC: u64 = 0x3048_434e_5541_4c54; // "TLAUNCH0"
const PID: i32 = 0x4b0;
const ARGS: [&str; 4] = ["/bin/c05prog", "hello world", "tab\there", ""];
const ENV: [&str; 3] = ["A=1", "EMPTY=", "PATH=/usr/bin"];

#[derive(Default)]
struct Rec(Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (fx, out, set) = (&a[1], &a[2], a[3].as_str());
    let breakage = a.get(4).map(|s| s.as_str());
    // exe, libSystem, fix, interp, store, handoff, stack_top
    let s: [u64; 7] = match set {
        "s1" => [
            0x1_0000_0000,
            0x2_0000_0000,
            0x2_1000_0000,
            0x3_0000_0000,
            0x5_0000_0000,
            0x5_8000_0000,
            0x6_0000_0000,
        ],
        "s2" => [
            0x7_2340_0000,
            0x9_8760_4000,
            0x8_0000_8000,
            0xA_BCD0_0000,
            0xB_0000_4000,
            0xC_0000_0000,
            0x7FFF_FFFF_C000,
        ],
        _ => panic!("set"),
    };
    let mut store = GuestStore::new();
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
        store
            .add(p, k, std::fs::read(format!("{fx}/{f}")).unwrap())
            .unwrap();
    }

    let mut ram = vec![0u8; FRAMES * PAGE as usize];
    let mut frames = Box::new(
        FrameAllocator::<FRAMES>::new(Granule::K16, RAM_BASE, ram.len() as u64, &[]).unwrap(),
    );
    let mut hw = Rec::default();
    let mut space = Box::new(
        AddressSpace::<SLOTS>::new(
            &mut *frames,
            1,
            Layout {
                lo: 1 << 32,
                hi: 1 << 47,
            },
        )
        .unwrap(),
    );
    let slides = [
        ("/bin/c05prog", s[0]),
        ("/usr/lib/libSystem.B.dylib", s[1]),
        ("/usr/lib/libc05fix.dylib", s[2]),
    ];
    let req = LaunchRequest {
        main: "/bin/c05prog",
        slides: &slides,
        interp_slide: s[3],
        store_va: s[4],
        handoff_va: s[5],
        stack_top: s[6],
        stack_size: 0x4_0000,
        args: &ARGS,
        env: &ENV,
    };
    let mut mem = SliceMemory::new(RAM_BASE, &mut ram).unwrap();
    let l = launch(&store, &req, &mut space, &mut *frames, &mut mem, &mut hw).unwrap();

    // Page list from the ordered hardware actions of the preparation.
    let mut pages: BTreeMap<u64, (u64, u8)> = BTreeMap::new();
    for act in &hw.0 {
        match *act {
            Action::Map { va, pa, perm, .. } => {
                pages.insert(va, (pa, perm.bits()));
            }
            Action::Protect { va, perm, .. } => pages.get_mut(&va).unwrap().1 = perm.bits(),
            Action::Unmap { va, .. } => {
                pages.remove(&va);
            }
            _ => {}
        }
    }

    let mut frame = l.entry.frame();
    match breakage {
        Some("bad-sp") => frame.sp_el0 = l.guard.0 + 16,
        Some("bad-pc") => frame.elr_el1 = l.store.0,
        None => {}
        Some(x) => panic!("{x}"),
    }
    let task = match from_prepared(
        PID,
        *space,
        frame,
        &mut A06 {
            frames: &mut *frames,
            mem: &mut mem,
            hw: &mut hw,
        },
    ) {
        Ok(t) => t,
        Err(e) => {
            assert_eq!(frames.live_frames(), 0, "refused space torn down");
            println!("REFUSED {e:?}");
            std::process::exit(3);
        }
    };
    let f = *task.frame();
    assert!(
        f.x[1..].iter().all(|&r| r == 0),
        "harness entry zeroes x1..x30; B07 frame must agree"
    );
    let exit_text = l
        .program
        .images
        .iter()
        .find(|i| i.path == tirol_start::launch::EXIT_IMAGE)
        .and_then(|i| i.mapped.iter().find(|m| m.perm == 5))
        .map(|m| (m.va, m.va + m.len))
        .unwrap();
    let mut d: Vec<u64> = vec![
        DESC_MAGIC,
        f.elr_el1,
        f.sp_el0,
        f.x[0],
        f.spsr_el1,
        pages.len() as u64,
        0, // FP on: the harness enables it (C05's stub until B08)
        exit_text.0,
        exit_text.1,
        l.store.0,
        l.store.0 + l.store.1,
        task.pid() as u64,
        RAM_BASE,
        ram_len(),
        0,
        0,
    ];
    for (va, (pa, perm)) in &pages {
        d.extend_from_slice(&[*va, *pa, *perm as u64]);
    }
    // RAM as prepared, written before the host-side exit releases the frames.
    drop(mem);
    std::fs::create_dir_all(out).unwrap();
    std::fs::write(format!("{out}/ram.bin"), &ram).unwrap();
    std::fs::write(
        format!("{out}/launch.bin"),
        d.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>(),
    )
    .unwrap();

    let mut mem = SliceMemory::new(RAM_BASE, &mut ram).unwrap();
    let x = task
        .exit(&mut A06 {
            frames: &mut *frames,
            mem: &mut mem,
            hw: &mut hw,
        })
        .unwrap();
    assert_eq!(frames.live_frames(), 0);
    println!(
        "B07 LAUNCH pid={} pc=0x{:x} sp=0x{:x} x0=0x{:x} spsr=0x{:x} pages={} exit: closed={} frames_released={}",
        x.pid, f.elr_el1, f.sp_el0, f.x[0], f.spsr_el1, pages.len(), x.closed_count, x.frames_released
    );
}

fn ram_len() -> u64 {
    FRAMES as u64 * PAGE
}
