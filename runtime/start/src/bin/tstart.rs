//! `tstart`: prepare a launch image for the C05 QEMU harness (test tool, std).
//!
//! Plans and loads the program through `tirol_start::launch` into an A06 address space
//! backed by a RAM blob, and writes:
//!   OUT/ram.bin     physical frames, loaded at --ram-base
//!   OUT/launch.bin  descriptor for the harness kernel (README "Launch descriptor")
//!   OUT/launch.json regions and entry state, for the test driver
//! On refusal it prints {"status":..,"reason":..} and exits 1.
#[cfg(feature = "bundle-preflight")]
mod developer_id;
use std::collections::BTreeMap;
use tirol_memory::{Action, AddressSpace, FrameAllocator, Granule, HwSink, Layout, SliceMemory};
use tirol_start::launch::{launch_with_profile, LinkProfile};
use tirol_start::{GuestStore, Kind, LaunchRequest, StartError};

const DEFAULT_FRAMES: usize = 1536;
const LARGE_FRAMES: usize = 8192; // ends at the catalog base
const CPU_FRAMES: usize = 34_816;
const FRAMES: usize = 9216; // extended standalone only, no catalog
const SLOTS: usize = FRAMES + 1; // The stack guard consumes a slot without a frame.
const PAGE: u64 = 0x4000;
const DESC_MAGIC: u64 = 0x3048_434e_5541_4c54; // "TLAUNCH0"
const PID: u64 = 0x4b0;

#[derive(Default)]
struct Rec(Vec<Action>);
impl HwSink for Rec {
    fn push(&mut self, a: Action) {
        self.0.push(a);
    }
}

fn hex(s: &str) -> u64 {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or_else(|_| die("bad hex", s))
}

fn die(what: &str, v: &str) -> ! {
    eprintln!("tstart: {what}: {v}");
    std::process::exit(2)
}

fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn refuse(e: &StartError) -> ! {
    println!(
        "{{\"v\":0,\"status\":{},\"reason\":{},\"detail\":{}}}",
        js(e.status()),
        js(e.reason()),
        js(&format!("{e:?}"))
    );
    std::process::exit(1)
}

fn main() {
    let mut a = std::env::args().skip(1);
    let (mut main_path, mut out) = (None, None);
    let mut images: Vec<(String, String, bool)> = Vec::new();
    let mut slides: Vec<(String, u64)> = Vec::new();
    let mut vals: BTreeMap<&str, u64> = BTreeMap::from([
        ("interp-slide", 0x3_0000_0000),
        ("store-va", 0x5_0000_0000),
        ("handoff-va", 0x5_8000_0000),
        ("stack-top", 0x6_0000_0000),
        ("stack-size", 0x4_0000),
        ("ram-base", 0x4800_0000),
        ("lo", 0x1_0000_0000),
    ]);
    let (mut args, mut env, mut mutate, mut fp_off) = (Vec::new(), Vec::new(), Vec::new(), false);
    let mut verify = false;
    let mut large_store = false;
    let mut extended = false;
    let mut cpu = false;
    #[cfg(feature = "bundle-preflight")]
    let mut bundle_root = None;
    #[cfg(feature = "bundle-preflight")]
    let mut repeated_main = false;
    let mut profile = LinkProfile::Strict;
    while let Some(k) = a.next() {
        let mut v = || a.next().unwrap_or_else(|| die("missing value for", &k));
        match k.as_str() {
            #[cfg(feature = "bundle-preflight")]
            "--bundle-root" if bundle_root.is_none() => bundle_root = Some(v()),
            "--cpu-frames" if !cpu => cpu = true,
            "--extended-frames" if !extended => extended = true,
            "--large-store" if !large_store => large_store = true,
            "--verify-signatures" if !verify => verify = true,
            "--main" => {
                #[cfg(feature = "bundle-preflight")]
                {
                    repeated_main |= main_path.is_some();
                }
                main_path = Some(v());
            }
            "--out" => out = Some(v()),
            "--image" | "--interp" => {
                let s = v();
                let (p, f) = s
                    .split_once('=')
                    .unwrap_or_else(|| die("want PATH=FILE", &s));
                images.push((p.into(), f.into(), k == "--interp"));
            }
            "--slide" => {
                let s = v();
                let (p, x) = s
                    .split_once('=')
                    .unwrap_or_else(|| die("want PATH=HEX", &s));
                slides.push((p.into(), hex(x)));
            }
            "--arg" => args.push(v()),
            "--env" => env.push(v()),
            "--mutate" => mutate.push(v()),
            "--reexports" | "--upward" | "--weak" | "--aliases" => {
                if profile != LinkProfile::Strict {
                    die("duplicate dependency profile", &k);
                }
                profile = match k.as_str() {
                    "--aliases" => LinkProfile::Aliases,
                    "--weak" => LinkProfile::Weak,
                    "--upward" => LinkProfile::Upward,
                    _ => LinkProfile::Reexports,
                };
            }
            "--fp-off" => fp_off = true,
            k2 if vals.contains_key(&k2[2.min(k2.len())..]) => {
                let key = *vals.keys().find(|x| **x == &k2[2..]).unwrap();
                vals.insert(key, hex(&v()));
            }
            _ => die("unknown option", &k),
        }
    }
    let main_path = main_path.unwrap_or_else(|| die("missing", "--main"));
    let out = out.unwrap_or_else(|| die("missing", "--out"));

    if large_store && !verify {
        die("requires --verify-signatures", "--large-store");
    }
    if extended && (!large_store || vals["ram-base"] != 0x4800_0000) {
        die(
            "requires --large-store and default RAM base",
            "--extended-frames",
        );
    }
    if cpu
        && (!large_store
            || !verify
            || profile != LinkProfile::Aliases
            || extended
            || fp_off
            || !mutate.is_empty()
            || vals["ram-base"] != 0x4800_0000)
    {
        die("requires --aliases --verify-signatures --large-store, default RAM base, FP enabled, no mutations or extended frames", "--cpu-frames");
    }
    #[cfg(feature = "bundle-preflight")]
    if bundle_root.is_some() && !cpu {
        die("requires --cpu-frames", "--bundle-root");
    }
    let mut store = if cpu {
        GuestStore::cpu()
    } else if large_store {
        GuestStore::large()
    } else {
        GuestStore::new()
    };
    for (p, f, interp) in &images {
        let bytes = if cpu {
            use std::io::Read;
            let mut bytes = Vec::new();
            std::fs::File::open(f)
                .and_then(|file| {
                    file.take(tirol_link_plan::macho::HOST_DYLIB_BYTES as u64 + 1)
                        .read_to_end(&mut bytes)
                })
                .unwrap_or_else(|e| die(&e.to_string(), f));
            if bytes.len() > tirol_link_plan::macho::HOST_DYLIB_BYTES {
                refuse(&StartError::Store {
                    path: p.clone(),
                    why: "CPU image too large",
                });
            }
            bytes
        } else {
            std::fs::read(f).unwrap_or_else(|e| die(&e.to_string(), f))
        };
        let kind = if *interp {
            Kind::Interpreter
        } else if tirol_link_plan::macho::parse(&bytes).map(|i| i.kind)
            == Ok(tirol_link_plan::macho::Kind::Executable)
        {
            Kind::Executable
        } else {
            Kind::Dylib
        };
        store.add(p, kind, bytes).unwrap_or_else(|e| refuse(&e));
    }

    #[cfg(feature = "bundle-preflight")]
    if let Some(root) = bundle_root {
        if repeated_main {
            die("duplicate --main", "--bundle-root");
        }
        refuse(&developer_id::preflight(&store, &main_path, root.as_ref()));
    }
    let sl: Vec<(&str, u64)> = slides.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let envp: Vec<&str> = env.iter().map(|s| s.as_str()).collect();
    let req = LaunchRequest {
        main: &main_path,
        slides: &sl,
        interp_slide: vals["interp-slide"],
        store_va: vals["store-va"],
        handoff_va: vals["handoff-va"],
        stack_top: vals["stack-top"],
        stack_size: vals["stack-size"],
        args: &argv,
        env: &envp,
    };

    let options = Options {
        req,
        store,
        out,
        profile,
        verify,
        mutate,
        fp_off,
        large_store,
        extended,
        cpu,
        ram_base: vals["ram-base"],
        lo: vals["lo"],
    };
    if cpu {
        // A06 constructs fixed-size slot arrays before boxing them.
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(32 << 20)
                .spawn_scoped(scope, move || {
                    prepare::<CPU_FRAMES, { CPU_FRAMES + 1 }>(options)
                })
                .unwrap()
                .join()
                .unwrap()
        });
    } else {
        prepare::<FRAMES, SLOTS>(options);
    }
}

struct Options<'a> {
    req: LaunchRequest<'a>,
    store: GuestStore,
    out: String,
    profile: LinkProfile,
    verify: bool,
    mutate: Vec<String>,
    fp_off: bool,
    large_store: bool,
    extended: bool,
    cpu: bool,
    ram_base: u64,
    lo: u64,
}

fn prepare<const FRAMES: usize, const SLOTS: usize>(options: Options<'_>) {
    let Options {
        req,
        store,
        out,
        profile,
        verify,
        mutate,
        fp_off,
        large_store,
        extended,
        cpu,
        ram_base,
        lo,
    } = options;

    let count = if cpu || extended {
        FRAMES
    } else if large_store {
        LARGE_FRAMES
    } else {
        DEFAULT_FRAMES
    };
    let mut ram = vec![0u8; count * PAGE as usize];
    let mut frames = Box::new(
        FrameAllocator::<FRAMES>::new(Granule::K16, ram_base, ram.len() as u64, &[]).unwrap(),
    );
    let mut hw = Rec::default();
    let mut space =
        Box::new(AddressSpace::<SLOTS>::new(&mut *frames, 1, Layout { lo, hi: 1 << 47 }).unwrap());
    let mut mem = SliceMemory::new(ram_base, &mut ram).unwrap();
    let mut report = tirol_start::launch::Report::default();
    let (l, pending) = if verify {
        if profile != LinkProfile::Aliases || !mutate.is_empty() {
            die(
                "signature verification requires --aliases and no mutations",
                "--verify-signatures",
            );
        }
        tirol_start::launch::launch_verified_aliases(
            &store,
            &req,
            &mut space,
            &mut *frames,
            &mut mem,
            &mut hw,
            &mut report,
        )
        .map(|(task, pending)| (task, Some(pending)))
    } else {
        launch_with_profile(
            profile,
            &store,
            &req,
            &mut space,
            &mut *frames,
            &mut mem,
            &mut hw,
        )
        .map(|task| (task, None))
    }
    .unwrap_or_else(|e| refuse(&e));
    let mut entry = l.entry;
    // Keep the pthread header and its inline TSD together, as in L01.
    const PTHREAD: u64 = 0x7fff_ffe0_0000;
    const TSD_OFFSET: u64 = 0xe0;
    const _: () = assert!(TSD_OFFSET + 512 * 8 <= PAGE);
    let tsd = if verify { PTHREAD + TSD_OFFSET } else { 0 };
    if verify {
        use tirol_memory::Perm;
        space
            .map_zeroed(
                &mut *frames,
                &mut mem,
                &mut hw,
                PTHREAD,
                PAGE,
                Perm::RW,
                Perm::RW,
            )
            .and_then(|()| space.kernel_write(&mut mem, &mut hw, tsd, &PTHREAD.to_le_bytes()))
            .unwrap_or_else(|e| {
                refuse(&StartError::Layout {
                    why: format!("initial TSD: {e:?}"),
                })
            });
    }

    // Carry the slid interpreter record in the unused final word of the
    // read-only handoff page. Never overwrite variable-length lookup data.
    if verify && l.handoff.1 <= PAGE - 8 {
        let mut flags = [0];
        space.copy_in(&mem, l.handoff.0 + 12, &mut flags).unwrap();
        if flags[0] & 4 != 0 {
            let interp = store.entry(&l.interp_path).unwrap();
            let image = tirol_link_plan::macho::parse(&interp.bytes).unwrap();
            let mut sections = image
                .sections
                .iter()
                .filter(|s| s.name() == "__DATA,__all_image_info");
            if let Some(s) = sections.next() {
                let segment = &image.segments[s.segment];
                if sections.next().is_some()
                    || segment.name() != "__DATA"
                    || segment.initprot != 3
                    || s.ty != 1
                    || s.size != 328
                    || s.addr % 8 != 0
                {
                    refuse(&StartError::Layout {
                        why: "invalid dyld image info section".into(),
                    });
                }
                let address = s.addr + req.interp_slide;
                space
                    .kernel_write(
                        &mut mem,
                        &mut hw,
                        l.handoff.0 + PAGE - 8,
                        &address.to_le_bytes(),
                    )
                    .unwrap();
            }
        }
    }

    // Test-only mutations of a correct launch (negative controls for the guest checks).
    for m in &mutate {
        match m.as_str() {
            "handoff-version" => space
                .kernel_write(&mut mem, &mut hw, l.handoff.0 + 4, &1u16.to_le_bytes())
                .unwrap(),
            "handoff-main-path" => {
                // Point the main path at the interpreter's path: present, wrong kind.
                let mut h = [0u8; 104];
                space.copy_in(&mem, l.handoff.0, &mut h).unwrap();
                space
                    .kernel_write(&mut mem, &mut hw, l.handoff.0 + 88, &h[96..104])
                    .unwrap();
            }
            "argv-unterminated" => {
                let mut w = [0u8; 8];
                space.copy_in(&mem, entry.sp, &mut w).unwrap();
                let argc = u64::from_le_bytes(w);
                space
                    .kernel_write(
                        &mut mem,
                        &mut hw,
                        entry.sp + 8 + 8 * argc,
                        &entry.sp.to_le_bytes(),
                    )
                    .unwrap();
            }
            "sp-misalign" => entry.sp -= 8,
            _ => die("unknown mutation", m),
        }
    }

    // Final page list from the ordered hardware actions.
    let mut pages: BTreeMap<u64, (u64, u8)> = BTreeMap::new();
    for act in &hw.0 {
        match *act {
            Action::Map { va, pa, perm, .. } => {
                pages.insert(va, (pa, perm.bits()));
            }
            Action::Protect { va, perm, .. } => {
                pages.get_mut(&va).unwrap().1 = perm.bits();
            }
            Action::Unmap { va, .. } => {
                pages.remove(&va);
            }
            _ => {}
        }
    }
    drop(mem);
    // Preserve the original descriptor placement and child layout whenever
    // the actual mappings fit, even for a large-store request.
    let normal_bytes = DEFAULT_FRAMES * PAGE as usize;
    if large_store
        && !cpu
        && pages
            .values()
            .all(|(pa, _)| *pa - ram_base < normal_bytes as u64)
    {
        ram.truncate(normal_bytes);
    }

    if verify {
        // Keep the full K10 nesting region clear, including the stack guard.
        let end = if ram.len() > normal_bytes {
            0x0001_4000_0000
        } else {
            0x0001_2200_0000
        };
        let arena = 0x0001_2000_0000..end;
        if pages.range(arena.clone()).next().is_some() || arena.contains(&(l.stack.0 - PAGE)) {
            refuse(&StartError::Layout {
                why: "Mach VM arena overlap".into(),
            });
        }
        let nest = 0x000f_c000_0000..0x0010_0000_0000;
        if pages.range(nest.clone()).next().is_some() || nest.contains(&(l.stack.0 - PAGE)) {
            refuse(&StartError::Layout {
                why: "commpage nesting overlap".into(),
            });
        }
    }

    // Regions for the driver and the harness.
    let mut regions: Vec<(String, u64, u64, u8)> = Vec::new();
    for li in &l.program.images {
        let short = li.path.rsplit('/').next().unwrap();
        for m in &li.mapped {
            regions.push((format!("{short}:{}", m.name), m.va, m.len, m.perm));
        }
    }
    for m in &l.interp_mapped {
        regions.push((format!("dyld:{}", m.name), m.va, m.len, m.perm));
    }
    if verify {
        regions.push(("tsd".into(), PTHREAD, PAGE, 3));
    }
    regions.push(("store".into(), l.store.0, l.store.1, 1));
    regions.push(("handoff".into(), l.handoff.0, l.handoff.1, 1));
    regions.push(("stack".into(), l.stack.0, l.stack.1 - l.stack.0, 3));
    let exit_text = l
        .program
        .images
        .iter()
        .flat_map(|i| &i.mapped)
        .find(|m| m.perm == 5 && l.exit_pc >= m.va && l.exit_pc - m.va < m.len)
        .map(|m| (m.va, m.va + m.len))
        .unwrap_or((0, 0));

    // Snapshot the verified main's K08 status after successful loading.
    // No live task or code-signing authority crosses into the test guest.
    let status = if let Some(main) = pending {
        let mut slot = tirol_start::launch::TaskSlot::default();
        slot.publish(PID as i32, main)
            .and_then(|key| slot.status(key))
            .unwrap_or_else(|| {
                refuse(&StartError::Layout {
                    why: "missing verified task status".into(),
                })
            })
    } else {
        0
    };
    let required = tirol_linker::CS_SIGNED | tirol_linker::CS_VALID;
    if cpu
        && (status & required != required
            || pages.len() > CPU_FRAMES
            || pages.values().any(|(pa, perm)| {
                !(ram_base..ram_base + ram.len() as u64).contains(pa)
                    || pa % PAGE != 0
                    || perm & 6 == 6
            }))
    {
        refuse(&StartError::Layout {
            why: "invalid CPU launch descriptor".into(),
        });
    }
    let mut d: Vec<u64> = vec![
        DESC_MAGIC,
        entry.pc,
        entry.sp,
        entry.x0,
        entry.spsr,
        pages.len() as u64,
        fp_off as u64 | if verify { 2 | 4 } else { 0 },
        exit_text.0,
        exit_text.1,
        l.store.0,
        l.store.0 + l.store.1,
        PID,
        ram_base,
        ram.len() as u64,
        tsd,
        u64::from(status),
    ];
    for (va, (pa, perm)) in &pages {
        d.extend_from_slice(&[*va, *pa, *perm as u64]);
    }
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(format!("{out}/ram.bin"), &ram).unwrap();
    std::fs::write(
        format!("{out}/launch.bin"),
        d.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>(),
    )
    .unwrap();
    let mut j = format!(
        "{{\"v\":0,\"status\":\"ok\",\"entry\":{{\"pc\":\"0x{:x}\",\"sp\":\"0x{:x}\",\"x0\":\"0x{:x}\",\"spsr\":\"0x{:x}\"}},\"exit_pc\":\"0x{:x}\",\"pages\":{},\"inits\":[{}],\"regions\":[",
        entry.pc,
        entry.sp,
        entry.x0,
        entry.spsr,
        l.exit_pc,
        pages.len(),
        l.program
            .init_order
            .iter()
            .map(|(i, pc)| format!("[{i},\"0x{pc:x}\"]"))
            .collect::<Vec<_>>()
            .join(",")
    );
    j += &regions
        .iter()
        .map(|(n, va, len, p)| {
            format!(
                "{{\"name\":{},\"va\":\"0x{va:x}\",\"len\":\"0x{len:x}\",\"perm\":{p}}}",
                js(n)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    j.push(']');
    if verify {
        // Count the applied actions in launch image order, excluding dyld.
        let mut counts = vec![0usize; l.program.images.len()];
        for &(image, _, _) in &l.program.fixups {
            counts[image] += 1;
        }
        j += &format!(",\"fixup_counts\":{counts:?}");
        j += &format!(
            ",\"k08_main_slots\":{},\"k08_main_text_bytes\":{}",
            report.checked, report.compared
        );
    }
    j += &format!(
        ",\"stack_top\":\"0x{:x}\",\"guard\":\"0x{:x}\",\"apple\":[{}]}}",
        l.stack.1,
        l.guard.0,
        l.apple.iter().map(|s| js(s)).collect::<Vec<_>>().join(",")
    );
    std::fs::write(format!("{out}/launch.json"), &j).unwrap();
    println!("{j}");
}
