//! K08 on C05's launch path. C05 (`runtime/start`) plans, loads and maps the signed program;
//! then every executable page of the main image is read back from guest RAM as mapped and
//! checked by `CsProcess::on_map` in the chosen mode. On `Valid`/`Tolerated` the descriptor
//! for C05's EL1 test harness is written (format of `runtime/start/src/bin/tstart.rs`) and
//! the program runs at EL0 in QEMU. On `Kill` nothing is written: the task dies before its
//! first instruction.
//!
//!   qemu_k08 FIXTURES PROGRAM OUT SET MODE     SET: s1|s2   MODE: record|warn|enforce
//! Prints `K08 EXEC ...`, `K08 CSOPS ...`, then `K08 RUN` or `K08 KILLED ...` (exit 4) or
//! `K08 DENIED ...` (exit 5).
use std::collections::BTreeMap;
use tirol_codesign::flags::*;
use tirol_codesign::{csops, CsProcess, Mode, PageVerdict};
use tirol_memory::{Action, AddressSpace, FrameAllocator, Granule, HwSink, Layout, SliceMemory};
use tirol_start::{launch, GuestStore, Kind, LaunchRequest};

const PAGE: u64 = 0x4000;
const FRAMES: usize = 512;
const SLOTS: usize = 512;
const RAM_BASE: u64 = 0x4800_0000;
const DESC_MAGIC: u64 = 0x3048_434e_5541_4c54; // "TLAUNCH0"
const PID: i32 = 0x4b8;
const ARGS: [&str; 4] = ["/bin/c05prog", "hello world", "tab\there", ""];
const ENV: [&str; 3] = ["A=1", "EMPTY=", "PATH=/usr/bin"];

#[derive(Default)]
struct Rec(Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

/// (name, vmaddr, fileoff, filesize) of each LC_SEGMENT_64.
fn segments(f: &[u8]) -> Vec<(String, u64, u64, u64)> {
    let u32at = |o: usize| u32::from_le_bytes(f[o..o + 4].try_into().unwrap());
    let u64at = |o: usize| u64::from_le_bytes(f[o..o + 8].try_into().unwrap());
    let mut v = Vec::new();
    let mut off = 32;
    for _ in 0..u32at(16) {
        if u32at(off) == 0x19 {
            let name = String::from_utf8_lossy(&f[off + 8..off + 24])
                .trim_end_matches('\0')
                .to_string();
            v.push((name, u64at(off + 24), u64at(off + 40), u64at(off + 48)));
        }
        off += u32at(off + 4) as usize;
    }
    v
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (fx, prog, out, set, mode) = (&a[1], &a[2], &a[3], a[4].as_str(), a[5].as_str());
    let mode = match mode {
        "record" => Mode::Record,
        "warn" => Mode::Warn,
        "enforce" => Mode::Enforce,
        _ => panic!("mode"),
    };
    // exe, libSystem, fix, interp, store, handoff, stack_top (runtime/start/tools/run.py)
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
    let file = std::fs::read(prog).unwrap();

    // Exec: flags from the signature; enforce refuses an unsigned or malformed file here.
    let mut p = match CsProcess::exec(PID, 1, &file, mode) {
        Ok(p) => p,
        Err(e) => {
            println!("K08 DENIED {e:?}");
            std::process::exit(5);
        }
    };
    println!("K08 EXEC mode={mode:?} csflags={:#010x}", p.flags());

    let mut store = GuestStore::new();
    store
        .add("/bin/c05prog", Kind::Executable, file.clone())
        .unwrap();
    for (path, f, k) in [
        (
            "/usr/lib/libSystem.B.dylib",
            "libSystem.B.dylib",
            Kind::Dylib,
        ),
        ("/usr/lib/libc05fix.dylib", "libc05fix.dylib", Kind::Dylib),
        ("/usr/lib/dyld", "dyld", Kind::Interpreter),
    ] {
        store
            .add(path, k, std::fs::read(format!("{fx}/{f}")).unwrap())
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
    let l = match launch(&store, &req, &mut *space, &mut *frames, &mut mem, &mut hw) {
        Ok(l) => l,
        // C03 has not measured LC_CODE_SIGNATURE (0x1d) as ignorable and C05 does not drop
        // it: a signed program cannot be loaded yet. Reported, never counted as a pass.
        Err(e)
            if format!("{e:?}").contains("UnsupportedCommand")
                && format!("{e:?}").contains("cmd: 29") =>
        {
            println!("K08 BLOCKED loader refuses LC_CODE_SIGNATURE: {e:?}");
            std::process::exit(6);
        }
        Err(e) => panic!("launch: {e:?}"),
    };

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

    // On map: every EL0-executable page of the main image, as it sits in guest RAM.
    let img = l
        .program
        .images
        .iter()
        .find(|i| i.path == "/bin/c05prog")
        .unwrap();
    let segs = segments(&file);
    let mut checked = 0;
    let mut verdict = PageVerdict::Valid;
    'map: for m in img.mapped.iter().filter(|m| m.perm & 4 != 0) {
        let (_, vmaddr, fileoff, filesize) = segs.iter().find(|s| s.0 == m.name).unwrap();
        let seg_va = vmaddr + img.slide;
        let mut va = m.va;
        while va < m.va + m.len {
            let (pa, perm) = pages[&va];
            assert_ne!(perm & 4, 0, "executable page");
            let within = va - seg_va;
            if within >= *filesize {
                break;
            }
            let n = (filesize - within).min(PAGE) as usize;
            let at = (pa - RAM_BASE) as usize;
            let v = p.on_map(fileoff + within, &ram[at..at + n], true);
            checked += 1;
            if v != PageVerdict::Valid {
                verdict = v;
                if matches!(v, PageVerdict::Kill(_)) {
                    break 'map;
                }
            }
            va += PAGE;
        }
    }
    println!(
        "K08 MAP pages={checked} verdict={verdict:?} csflags={:#010x}",
        p.flags()
    );

    // csops as the process itself (pid 0 = caller).
    let mut procs = [p];
    let mut st = [0u8; 4];
    let r = csops(&mut procs, PID, 0, CS_OPS_STATUS, &mut st);
    let mut cd = [0u8; 20];
    let c = csops(&mut procs, PID, 0, CS_OPS_CDHASH, &mut cd);
    let hex: String = cd.iter().map(|b| format!("{b:02x}")).collect();
    println!(
        "K08 CSOPS status={:#010x} ({}) cdhash={hex} ({})",
        u32::from_ne_bytes(st),
        if r.is_ok() { "ok" } else { "err" },
        if c.is_ok() { "ok" } else { "err" }
    );

    if let PageVerdict::Kill(k) = verdict {
        println!(
            "K08 KILLED signal={} namespace={} code={} \"{}\"",
            k.signal, k.namespace, k.code, k.description
        );
        std::process::exit(4);
    }

    let e = l.entry;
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
        e.pc,
        e.sp,
        e.x0,
        e.spsr,
        pages.len() as u64,
        0,
        exit_text.0,
        exit_text.1,
        l.store.0,
        l.store.0 + l.store.1,
        PID as u64,
        RAM_BASE,
        ram.len() as u64,
        0,
        0,
    ];
    for (va, (pa, perm)) in &pages {
        d.extend_from_slice(&[*va, *pa, *perm as u64]);
    }
    std::fs::create_dir_all(out).unwrap();
    std::fs::write(format!("{out}/ram.bin"), &ram).unwrap();
    std::fs::write(
        format!("{out}/launch.bin"),
        d.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>(),
    )
    .unwrap();
    println!("K08 RUN pc={:#x} pages={}", e.pc, pages.len());
}
