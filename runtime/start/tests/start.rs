//! Host tests for the C05 launch crate. The EL0 evidence is tools/run.py (QEMU).
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use tirol_memory::{
    Access, Action, AddressSpace, FrameAllocator, Granule, HwSink, Layout, Perm, Probe, SliceMemory,
};
use tirol_start::handoff::Handoff;
use tirol_start::stack::{self, MAX_APPLE, MAX_ARGS, MAX_ENV};
use tirol_start::store::{valid_path, MAX_STORE_BYTES, MAX_STORE_ENTRIES};
use tirol_start::{interp, launch, GuestStore, Kind, LaunchRequest, StartError};

const PAGE: u64 = 0x4000;

fn u64_at(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
}
fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}

/// Independent reader of the argument block: (argc, argv, envp, apple) as strings.
fn read_block(top: u64, sp: u64, b: &[u8]) -> (u64, Vec<String>, Vec<String>, Vec<String>) {
    assert_eq!(b.len() as u64, top - sp);
    let mut w = 0usize;
    let mut next = || {
        let v = u64_at(b, w);
        w += 8;
        v
    };
    let argc = next();
    let cstr = |p: u64| {
        let o = (p - sp) as usize;
        let n = b[o..].iter().position(|&c| c == 0).unwrap();
        String::from_utf8(b[o..o + n].to_vec()).unwrap()
    };
    let mut groups = vec![];
    for _ in 0..3 {
        let mut g = vec![];
        loop {
            let p = next();
            if p == 0 {
                break;
            }
            assert!(p >= sp && p < top, "pointer outside the block");
            g.push(cstr(p));
        }
        groups.push(g);
    }
    let apple = groups.pop().unwrap();
    let env = groups.pop().unwrap();
    let argv = groups.pop().unwrap();
    (argc, argv, env, apple)
}

#[test]
fn block_round_trip_alignment_and_termination() {
    for n in 0..40 {
        let s = "x".repeat(n);
        let args = ["/bin/p", s.as_str(), ""];
        let blk = stack::build(0x6_0000_0000, &args, &["A=1"], &["k=v"]).unwrap();
        assert_eq!(blk.sp % 16, 0, "sp alignment for n={n}");
        let (argc, argv, env, apple) = read_block(0x6_0000_0000, blk.sp, &blk.bytes);
        assert_eq!(argc, 3);
        assert_eq!(argv, args);
        assert_eq!(env, ["A=1"]);
        assert_eq!(apple, ["k=v"]);
        // argv[argc] is the NULL word right after the pointers.
        assert_eq!(u64_at(&blk.bytes, 8 + 8 * 3), 0);
    }
}

#[test]
fn block_limits() {
    let top = 0x6_0000_0000;
    let args = |n| vec!["a"; n];
    assert!(stack::build(top, &args(MAX_ARGS), &[], &[]).is_ok());
    assert!(matches!(
        stack::build(top, &args(MAX_ARGS + 1), &[], &[]),
        Err(StartError::Args { .. })
    ));
    assert!(matches!(
        stack::build(top, &["p"], &args(MAX_ENV + 1), &[]),
        Err(StartError::Args { .. })
    ));
    assert!(matches!(
        stack::build(top, &["p"], &[], &args(MAX_APPLE + 1)),
        Err(StartError::Args { .. })
    ));
    assert!(matches!(
        stack::build(top, &[], &[], &[]),
        Err(StartError::Args { .. })
    ));
    assert!(matches!(
        stack::build(top, &["p\0q"], &[], &[]),
        Err(StartError::Args { .. })
    ));
    let big = "y".repeat(70_000);
    assert!(matches!(
        stack::build(top, &["p", &big], &[], &[]),
        Err(StartError::Args { .. })
    ));
    assert!(matches!(
        stack::build(top + 8, &["p"], &[], &[]),
        Err(StartError::Layout { .. })
    ));
}

#[test]
fn store_paths_and_bounds() {
    for ok in ["/usr/lib/dyld", "/bin/x", "/a/b.c/d"] {
        assert!(valid_path(ok), "{ok}");
    }
    for bad in [
        "",
        "/",
        "usr/lib/dyld",
        "../dyld",
        "/usr/../etc/passwd",
        "/usr/./lib",
        "/usr//lib",
        "/usr/lib/",
        "/a\0b",
    ] {
        assert!(!valid_path(bad), "{bad:?}");
    }
    let long = format!("/{}", "a".repeat(1024));
    assert!(!valid_path(&long));
    let mut s = GuestStore::new();
    s.add("/bin/a", Kind::Executable, vec![1]).unwrap();
    assert!(matches!(
        s.add("/bin/a", Kind::Dylib, vec![]),
        Err(StartError::Store { .. })
    ));
    for i in 1..MAX_STORE_ENTRIES {
        s.add(&format!("/lib/{i}"), Kind::Dylib, vec![]).unwrap();
    }
    assert!(matches!(
        s.add("/lib/extra", Kind::Dylib, vec![]),
        Err(StartError::Store { .. })
    ));
    let mut t = GuestStore::new();
    assert!(matches!(
        t.add("/big", Kind::Dylib, vec![0; 17 << 20]),
        Err(StartError::Store { .. })
    ));
}

#[test]
fn large_store_retains_aggregate_bound() {
    use tirol_start::store::LARGE_STORE_BYTES;
    let mut s = GuestStore::large();
    s.add("/app", Kind::Executable, vec![1; 21 << 20]).unwrap();
    // Fill the remaining library slots so each path and payload needs its
    // own padding allowance. The interpreter occupies the final slot.
    for i in 0..159 {
        s.add(
            &format!("/image{i:03}"),
            Kind::Dylib,
            vec![0; (1 << 19) + 1],
        )
        .unwrap();
    }
    let used = (21 << 20) + 4 + 159 * ((1 << 19) + 1 + 9);
    let rest = (128 << 20) - used - 16 - 161 * (32 + 14) - "/dyld".len();
    assert!(matches!(
        s.add("/dyld", Kind::Interpreter, vec![0; rest + 1]),
        Err(StartError::Store {
            why: "store size bound exceeded",
            ..
        })
    ));
    assert_eq!(s.entries().len(), 160);
    s.add("/dyld", Kind::Interpreter, vec![0; rest]).unwrap();
    assert!(s.blob().len() <= LARGE_STORE_BYTES);
}

#[test]
fn store_padding_counts_toward_byte_limit() {
    let mut s = GuestStore::new();
    // Nine-byte paths and one-byte payloads each need seven padding bytes.
    for i in 0..63 {
        s.add(&format!("/image{i:03}"), Kind::Dylib, vec![0])
            .unwrap();
    }
    let remaining = MAX_STORE_BYTES - (16 + 64 * 32 + 64 * 16 + 63 * 8);
    assert!(matches!(
        s.add("/image063", Kind::Dylib, vec![0; remaining + 1]),
        Err(StartError::Store {
            why: "store size bound exceeded",
            ..
        })
    ));
    s.add("/image063", Kind::Dylib, vec![0; remaining - 7])
        .unwrap();
    assert_eq!(s.blob().len(), MAX_STORE_BYTES);
}

#[test]
fn store_blob_and_interpreter_hidden_from_planner() {
    use tirol_link_plan::Store;
    let mut s = GuestStore::new();
    s.add("/bin/p", Kind::Executable, b"exe!".to_vec()).unwrap();
    s.add("/usr/lib/dyld", Kind::Interpreter, b"interp".to_vec())
        .unwrap();
    assert_eq!(s.get("/bin/p"), Some(&b"exe!"[..]));
    assert_eq!(
        s.get("/usr/lib/dyld"),
        None,
        "planner and loader never see the interpreter"
    );
    assert_eq!(s.get("/bin/p/"), None);
    assert_eq!(s.get("/bin/P"), None);
    let b = s.blob();
    assert_eq!(u32_at(&b, 0), 0x3054_5354);
    assert_eq!(u32_at(&b, 4), 0);
    assert_eq!(u32_at(&b, 8), 2);
    assert_eq!(u32_at(&b, 12) as usize, b.len());
    for (i, (path, kind, data)) in [
        ("/bin/p", 1, &b"exe!"[..]),
        ("/usr/lib/dyld", 3, &b"interp"[..]),
    ]
    .iter()
    .enumerate()
    {
        let e = 16 + 32 * i;
        let (po, pl) = (u32_at(&b, e) as usize, u32_at(&b, e + 4) as usize);
        assert_eq!(&b[po..po + pl], path.as_bytes());
        assert_eq!(u32_at(&b, e + 8), *kind);
        let (dof, dl) = (u64_at(&b, e + 16) as usize, u64_at(&b, e + 24) as usize);
        assert_eq!(dof % 8, 0);
        assert_eq!(&b[dof..dof + dl], *data);
    }
}

#[test]
fn handoff_encoding_and_bounds() {
    let inits = [0x1000, 0x2000];
    let images = [(0x1_0000_4000, 0x1_0000_0000)];
    let h = Handoff {
        page_size: PAGE,
        main_header: 0x1_0000_4000,
        main_entry: 0x1_0000_4538,
        interp_header: 0x3_0000_0000,
        exit_pc: 0,
        store_va: 0x5_0000_0000,
        store_size: 0x100,
        stack_block: 0x5_ffff_ff60,
        inits: &inits,
        images: &images,
        main_path: "/bin/p",
        interp_path: "/usr/lib/dyld",
    };
    let b = h.encode().unwrap();
    assert_eq!(u32_at(&b, 0), 0x3048_5354);
    assert_eq!(&b[4..8], &[0, 0, 128, 0]);
    assert_eq!(u32_at(&b, 8) as usize, b.len());
    assert_eq!(u32_at(&b, 12), 0, "no exit pc, no flag");
    assert_eq!(u32_at(&b, 80), 2);
    let io = u64_at(&b, 104) as usize;
    assert_eq!((u64_at(&b, io), u64_at(&b, io + 8)), (0x1000, 0x2000));
    let mo = u32_at(&b, 88) as usize;
    assert_eq!(&b[mo..mo + 6], b"/bin/p");
    assert_eq!(u64_at(&b, 120), 0);
    let with_exit = Handoff {
        exit_pc: 0x2_0000_02b8,
        ..h.clone()
    };
    assert_eq!(u32_at(&with_exit.encode().unwrap(), 12), 1);
    let many = vec![0u64; 65];
    assert!(Handoff {
        inits: &many,
        ..h.clone()
    }
    .encode()
    .is_none());
    let long = "/".to_string() + &"p".repeat(20000);
    assert!(Handoff {
        main_path: &long,
        ..h.clone()
    }
    .encode()
    .is_none());
    let table: Vec<_> = (0..161)
        .map(|i| (h.main_header + i * PAGE, i * PAGE))
        .collect();
    for count in [32, 33, 39, 63, 64, 72, 80, 107, 128, 129, 160] {
        let bytes = Handoff {
            images: &table[..count],
            ..h.clone()
        }
        .encode()
        .unwrap();
        assert_eq!(u32_at(&bytes, 84) as usize, count);
        let last = u64_at(&bytes, 112) as usize + (count - 1) * 16;
        assert_eq!(
            (u64_at(&bytes, last), u64_at(&bytes, last + 8)),
            table[count - 1]
        );
    }
    assert!(Handoff {
        images: &table,
        ..h.clone()
    }
    .encode()
    .is_none());
    assert!(Handoff { images: &[], ..h }.encode().is_none());
}

#[test]
fn interpreter_resolution_is_allowlist_and_store_only() {
    let mut s = GuestStore::new();
    s.add("/usr/lib/dyle", Kind::Interpreter, vec![]).unwrap();
    s.add("/etc/passwd", Kind::Interpreter, vec![]).unwrap();
    assert!(matches!(
        interp::resolve(None, &s),
        Err(StartError::NoInterpreter)
    ));
    for p in [
        "/usr/lib/dyle",
        "/etc/passwd",
        "../usr/lib/dyld",
        "/usr/lib/dyld/",
        "/usr/lib//dyld",
        "/usr/lib/dyld\0",
    ] {
        assert_eq!(
            interp::resolve(Some(p), &s).unwrap_err().reason(),
            "unknown_interpreter",
            "{p:?}"
        );
    }
    // Known path, but not in the store, or stored as something else.
    assert_eq!(
        interp::resolve(Some("/usr/lib/dyld"), &s)
            .unwrap_err()
            .reason(),
        "unknown_interpreter"
    );
    s.add("/usr/lib/dyld", Kind::Dylib, vec![]).unwrap();
    assert_eq!(
        interp::resolve(Some("/usr/lib/dyld"), &s)
            .unwrap_err()
            .reason(),
        "unknown_interpreter"
    );
}

// ---- launch over the real fixtures ----------------------------------------------------

fn built() -> &'static PathBuf {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let out = here.join("target").join("c05-fixtures");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        for s in ["fixtures/build.sh", "guest/build.sh"] {
            let st = Command::new("sh")
                .arg(here.join(s))
                .arg(&out)
                .status()
                .expect("sh");
            assert!(st.success(), "{s} failed (needs clang, ld64.lld)");
        }
        out
    })
}

fn store() -> GuestStore {
    store_with_program(std::fs::read(built().join("c05prog")).unwrap())
}

fn store_with_program(program: Vec<u8>) -> GuestStore {
    let d = built();
    let mut s = GuestStore::new();
    let rd = |n: &str| std::fs::read(d.join(n)).unwrap();
    s.add("/bin/c05prog", Kind::Executable, program).unwrap();
    s.add(
        "/usr/lib/libSystem.B.dylib",
        Kind::Dylib,
        rd("libSystem.B.dylib"),
    )
    .unwrap();
    s.add(
        "/usr/lib/libc05fix.dylib",
        Kind::Dylib,
        rd("libc05fix.dylib"),
    )
    .unwrap();
    s.add("/usr/lib/dyld", Kind::Interpreter, rd("dyld"))
        .unwrap();
    s
}

#[derive(Default)]
struct Rec(Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

const FRAMES: usize = 256;

fn run_launch(
    s: &GuestStore,
    slide: u64,
    f: impl FnOnce(&AddressSpace<256>, &SliceMemory, Result<tirol_start::Launched, StartError>),
) {
    let base = 0x4800_0000;
    let mut ram = vec![0u8; FRAMES * PAGE as usize];
    let mut frames =
        Box::new(FrameAllocator::<FRAMES>::new(Granule::K16, base, ram.len() as u64, &[]).unwrap());
    let mut space = Box::new(
        AddressSpace::<256>::new(
            &mut *frames,
            1,
            Layout {
                lo: 1 << 32,
                hi: 1 << 47,
            },
        )
        .unwrap(),
    );
    let mut mem = SliceMemory::new(base, &mut ram).unwrap();
    let mut hw = Rec::default();
    let slides = [
        ("/bin/c05prog", 0x1_0000_0000 + slide),
        ("/usr/lib/libSystem.B.dylib", 0x2_0000_0000 + slide),
        ("/usr/lib/libc05fix.dylib", 0x2_1000_0000 + slide),
    ];
    let req = LaunchRequest {
        main: "/bin/c05prog",
        slides: &slides,
        interp_slide: 0x3_0000_0000 + slide,
        store_va: 0x5_0000_0000 + slide,
        handoff_va: 0x5_8000_0000 + slide,
        stack_top: 0x6_0000_0000 + slide,
        stack_size: 0x4_0000,
        args: &["/bin/c05prog", "a"],
        env: &["E=1"],
    };
    let r = launch(s, &req, &mut space, &mut *frames, &mut mem, &mut hw);
    f(&space, &mem, r);
}

#[test]
fn launch_two_slides_read_only_store_lookup() {
    let s = store();
    let mut seen = vec![];
    for slide in [0, 0x7_0000_c000] {
        run_launch(&s, slide, |space, mem, r| {
            let l = r.unwrap();
            // Entry state: interpreter entry, handoff in x0, EL0t.
            assert_eq!(l.entry.x0, 0x5_8000_0000 + slide);
            assert_eq!(l.entry.spsr, 0);
            assert!(l
                .program
                .images
                .iter()
                .all(|image| image.signature.is_none()));
            // The A07 frame handed to B05: x0 = handoff, everything else zero, EL0t.
            let f = l.entry.frame();
            assert_eq!(
                (f.elr_el1, f.sp_el0, f.spsr_el1),
                (l.entry.pc, l.entry.sp, 0)
            );
            assert_eq!(f.x[0], l.entry.x0);
            assert!(
                f.x[1..].iter().all(|&r| r == 0),
                "x1..x30 zero (x18 reserved)"
            );
            assert_eq!(l.entry.sp % 16, 0);
            assert_eq!(l.interp_base, 0x3_0000_0000 + slide);
            assert_eq!(
                space.probe(l.entry.pc, Access::Exec),
                Probe::Mapped {
                    pa: space.translate(l.entry.pc).unwrap().0
                }
            );
            // Handoff page and store are read-only to the task; the stack has a guard.
            for va in [l.handoff.0, l.store.0] {
                assert_eq!(space.translate(va).unwrap().1, Perm::R);
                assert_eq!(space.probe(va, Access::Write), Probe::Denied);
            }
            assert_eq!(space.probe(l.guard.0, Access::Read), Probe::Guard);
            // Read the handoff back from guest memory and look both images up in the
            // mapped store, as the startup does.
            let mut h = vec![0u8; l.handoff.1 as usize];
            space.copy_in(mem, l.handoff.0, &mut h).unwrap();
            let main_mh = u64_at(&h, 24);
            assert_eq!(main_mh, 0x1_0000_4000 + slide);
            assert_eq!(u64_at(&h, 40), l.interp_base);
            assert_eq!(u64_at(&h, 72), l.entry.sp);
            assert_eq!(u32_at(&h, 12), 1, "exit pc bound");
            let mut st = vec![0u8; l.store.1 as usize];
            space.copy_in(mem, l.store.0, &mut st).unwrap();
            for (po, pl, mh) in [(88, 92, main_mh), (96, 100, l.interp_base)] {
                let p = &h[u32_at(&h, po) as usize..][..u32_at(&h, pl) as usize];
                let n = u32_at(&st, 8) as usize;
                let e = (0..n)
                    .map(|i| 16 + 32 * i)
                    .find(|&e| &st[u32_at(&st, e) as usize..][..u32_at(&st, e + 4) as usize] == p)
                    .expect("path in store");
                let mut hdr = [0u8; 32];
                space.copy_in(mem, mh, &mut hdr).unwrap();
                let d = u64_at(&st, e + 16) as usize;
                assert_eq!(&st[d..d + 32], &hdr, "mapped header equals store bytes");
            }
            let (argc, argv, env, apple) = {
                let top = l.stack.1;
                let mut b = vec![0u8; (top - l.entry.sp) as usize];
                space.copy_in(mem, l.entry.sp, &mut b).unwrap();
                read_block(top, l.entry.sp, &b)
            };
            assert_eq!(
                (argc, argv, env),
                (
                    2,
                    vec!["/bin/c05prog".into(), "a".into()],
                    vec!["E=1".into()]
                )
            );
            assert_eq!(apple[1], format!("tirol_store=0x{:x}", l.store.0));
            seen.push((
                l.entry.pc - slide,
                l.exit_pc - slide,
                u64_at(&h, 32) - slide,
            ));
        });
    }
    assert_eq!(seen[0], seen[1], "same code at both slides");
}

#[test]
fn launch_refuses_before_mapping_unknown_interpreter() {
    let mut s = GuestStore::new();
    let d = built();
    let mut exe = std::fs::read(d.join("c05prog")).unwrap();
    let i = exe
        .windows(14)
        .position(|w| w == b"/usr/lib/dyld\0")
        .unwrap();
    exe[i + 12] = b'e';
    s.add("/bin/c05prog", Kind::Executable, exe).unwrap();
    s.add(
        "/usr/lib/libSystem.B.dylib",
        Kind::Dylib,
        std::fs::read(d.join("libSystem.B.dylib")).unwrap(),
    )
    .unwrap();
    s.add(
        "/usr/lib/libc05fix.dylib",
        Kind::Dylib,
        std::fs::read(d.join("libc05fix.dylib")).unwrap(),
    )
    .unwrap();
    s.add(
        "/usr/lib/dyle",
        Kind::Interpreter,
        std::fs::read(d.join("dyld")).unwrap(),
    )
    .unwrap();
    run_launch(&s, 0, |space, _, r| {
        assert_eq!(r.unwrap_err().reason(), "unknown_interpreter");
        assert_eq!(space.mapped_pages(), 0, "nothing mapped");
    });
}

#[test]
fn launch_refuses_unverified_and_out_of_range_signatures() {
    let d = built();
    let signed = "c05prog-signed";
    assert!(Command::new("ld64.lld")
        .current_dir(d)
        .args([
            "-arch",
            "arm64",
            "-platform_version",
            "macos",
            "14.0",
            "14.0",
            "-no_uuid",
            "-adhoc_codesign",
            "-no_function_starts",
            "-no_data_in_code_info",
            "-no_fixup_chains",
            "-pagezero_size",
            "0x4000",
            "-o",
            signed,
            "prog_s.o",
            "prog.o",
            "libSystem.B.dylib",
            "libc05fix.dylib"
        ])
        .status()
        .unwrap()
        .success());
    let signed = d.join(signed);
    check_signature_refusals(&signed);
    assert!(Command::new("python3")
        .args(["-I", "tools/round_linkedit.py"])
        .arg(&signed)
        .status()
        .unwrap()
        .success());
    check_signature_refusals(&signed);
}

fn check_signature_refusals(signed: &std::path::Path) {
    let d = built();
    let signature_command = |b: &[u8]| {
        let mut off = 32;
        for _ in 0..u32_at(b, 16) {
            if u32_at(b, off) == 0x1d {
                assert_eq!(u32_at(b, off + 4), 16);
                return Some(off);
            }
            off += u32_at(b, off + 4) as usize;
        }
        None
    };
    assert!(signature_command(&std::fs::read(d.join("c05prog")).unwrap()).is_none());
    let mut exe = std::fs::read(signed).unwrap();
    let cmd = signature_command(&exe).expect("signed fixture carries LC_CODE_SIGNATURE");
    let start = u64::from(u32_at(&exe, cmd + 8));
    let end = start + u64::from(u32_at(&exe, cmd + 12));
    assert!(start < end && end <= exe.len() as u64);
    let signed_store = store_with_program(exe.clone());

    // Change only datasize so the signature extends one byte past EOF.
    let bad_size = u32::try_from(exe.len() as u64 + 1 - start).unwrap();
    exe[cmd + 12..cmd + 16].copy_from_slice(&bad_size.to_le_bytes());
    let malformed_store = store_with_program(exe);
    for slide in [0, 0x7_0000_c000] {
        run_launch(&signed_store, slide, |space, _, result| {
            assert!(matches!(result.unwrap_err(),
                StartError::Load(tirol_linker::LoadError::UnsupportedCommand { image, cmd: 0x1d })
                    if image == "/bin/c05prog"));
            assert_eq!(space.mapped_pages(), 0);
        });
        run_launch(&malformed_store, slide, |space, _, result| {
            let err = result.unwrap_err();
            assert_eq!(err.reason(), "image_mismatch");
            assert!(matches!(
                err,
                StartError::Load(tirol_linker::LoadError::Image { image, .. })
                    if image == "/bin/c05prog"
            ));
            assert_eq!(space.mapped_pages(), 0);
        });
    }
}

#[test]
fn cpu_store_counts_exact_serialized_size() {
    use tirol_start::store::CPU_STORE_BYTES;
    assert_eq!(CPU_STORE_BYTES, 268 << 20);
    let mut s = GuestStore::cpu();
    // Header, two entries, two eight-byte path slots, one padded byte of data.
    s.add("/a", Kind::Executable, vec![1]).unwrap();
    let rest = CPU_STORE_BYTES - 16 - 2 * 32 - 2 * 8 - 8;
    assert!(matches!(
        s.add("/dyld", Kind::Interpreter, vec![0; rest + 1]),
        Err(StartError::Store {
            why: "store size bound exceeded",
            ..
        })
    ));
    assert_eq!(s.entries().len(), 1);
    s.add("/dyld", Kind::Interpreter, vec![0; rest]).unwrap();
    assert_eq!(s.blob().len(), CPU_STORE_BYTES);
}
