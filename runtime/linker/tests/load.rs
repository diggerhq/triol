//! C03 evidence over the original fixtures in fixtures/gen.py (an implementation
//! independent of this crate and of A12's generator). Outcomes are also written to
//! target/c03-outcomes.json for check.py to compare with vectors/v0.json.

mod common;

use common::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
use tirol_link_plan::{plan, Action, LinkPlan, Request};
use tirol_linker::{load, plan_and_load, Cpu, Fault, LoadError, Program};
use tirol_memory::{AddressSpace, SliceMemory};

const SLIDES_A: [(&str, u64); 3] = [(MAIN, 0), (TWO, 0x3_0000_0000), (LIB, 0x2_0000_0000)];
const SLIDES_B: [(&str, u64); 3] = [
    (MAIN, 0x1234_4000),
    (TWO, 0x7_8000_c000),
    (LIB, 0x5_0000_8000),
];

static OUTCOMES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// Record a load outcome for a vector case.
fn record(case: &str, r: &Result<Program, LoadError>) {
    match r {
        Ok(_) => record_raw(case, "ok", "ok", ""),
        Err(e) => record_raw(case, e.status(), e.reason(), ""),
    }
}

/// Record `status reason detail` for a vector case and rewrite target/c03-outcomes.json.
fn record_raw(case: &str, status: &str, reason: &str, detail: &str) {
    let mut m = OUTCOMES.lock().unwrap();
    m.insert(case.to_string(), format!("{status} {reason} {detail}"));
    let body: Vec<String> = m
        .iter()
        .map(|(k, v)| {
            let mut it = v.splitn(3, ' ');
            let (s, r, d) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
            format!("  \"{k}\": {{\"status\": \"{s}\", \"reason\": \"{r}\", \"detail\": \"{d}\"}}")
        })
        .collect();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/c03-outcomes.json");
    std::fs::write(
        path,
        format!(
            "{{\n \"v\": 0,\n \"cases\": {{\n{}\n }}\n}}\n",
            body.join(",\n")
        ),
    )
    .unwrap();
}

/// Everything observable about one run, with addresses made slide-independent.
#[derive(Debug, PartialEq, Eq)]
struct Logical {
    main: u64,
    tl_get_100: u64,
    two_get_5: u64,
    counter: u64,
    seen: u64,
    inits: Vec<(usize, u64)>,
    /// (image, location offset from its base, target image, value offset from its base)
    fixups: Vec<(usize, u64, Option<usize>, u64)>,
    interp_calls_after_init: usize,
}

fn owner(p: &Program, v: u64) -> Option<(usize, u64)> {
    p.images.iter().enumerate().find_map(|(i, li)| {
        li.mapped
            .iter()
            .any(|m| v >= m.va && v < m.va + m.len)
            .then(|| (i, v - li.base))
    })
}

fn run(slides: &[(&str, u64)]) -> Logical {
    run_case(&case("base"), slides)
}

fn run_case(c: &Case, slides: &[(&str, u64)]) -> Logical {
    let st = store(c);
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let req = Request { main: MAIN, slides };
    let mut p = plan_and_load(
        &st[..],
        &req,
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    )
    .unwrap();
    for li in &p.images {
        let s = slides.iter().find(|(n, _)| *n == li.path).unwrap().1;
        assert_eq!(li.slide, s, "slide applied to {}", li.path);
    }
    let lib = p.images.iter().position(|l| l.path == LIB).unwrap();
    let mut cpu = Interp::new(&space, &mut mem);
    let counter_va = p.lookup(&st[..], LIB, "_tl_counter").unwrap();
    assert_eq!(cpu.read_u64(counter_va), Some(0), "counter starts at 0");
    // Code cannot be called before initialization.
    assert_eq!(
        p.call(&mut cpu, p.entry_pc, &[]),
        Err(LoadError::NotInitialized)
    );
    p.run_initializers(&mut cpu).unwrap();
    let after_init = cpu.calls.len();
    let main = p.call(&mut cpu, p.entry_pc, &[]).unwrap();
    let tl_get = p.lookup(&st[..], LIB, "_tl_get").unwrap();
    let two_get = p.lookup(&st[..], TWO, "_two_get").unwrap();
    let tl_get_100 = p.call(&mut cpu, tl_get, &[100]).unwrap();
    let two_get_5 = p.call(&mut cpu, two_get, &[5]).unwrap();
    // A second initialization request runs nothing.
    assert_eq!(
        p.run_initializers(&mut cpu),
        Err(LoadError::AlreadyInitialized)
    );
    let counter = cpu.read_u64(counter_va).unwrap();
    let seen_va = p.images[0].base + 0x4010;
    let seen = cpu.read_u64(seen_va).unwrap();
    let inits = p
        .inits_run
        .iter()
        .map(|&(i, pc)| (i, pc - p.images[i].base))
        .collect();
    let mut fixups = Vec::new();
    for &(i, addr, value) in &p.fixups {
        // The value in guest memory is exactly what the loader says it wrote.
        assert_eq!(cpu.read_u64(addr), Some(value));
        let t = owner(&p, value);
        fixups.push((
            i,
            addr - p.images[i].base,
            t.map(|t| t.0),
            t.map_or(value, |t| t.1),
        ));
    }
    let l = Logical {
        main,
        tl_get_100,
        two_get_5,
        counter,
        seen,
        inits,
        fixups,
        interp_calls_after_init: after_init,
    };
    assert_eq!(p.inits_run[0].0, lib, "libtlink initializes first");
    drop(cpu);
    space.destroy(&mut m.frames, &mut m.hw).unwrap();
    assert_eq!(m.frames.live_frames(), 0, "no frame leaked");
    l
}

#[test]
fn two_slides_same_logical_result() {
    let a = run(&SLIDES_A);
    let b = run(&SLIDES_B);
    assert_eq!(a, b);
    assert_eq!(a.main, 42, "main = 40 + seen(1) + counter(1)");
    assert_eq!(a.tl_get_100, 101);
    assert_eq!(a.two_get_5, 6);
    assert_eq!(a.fixups.len(), 6);
    let d = format!(
        "main={} tl_get(100)={} two_get(5)={} counter={} seen={} inits={}",
        a.main,
        a.tl_get_100,
        a.two_get_5,
        a.counter,
        a.seen,
        a.inits.len()
    );
    record_raw("base_two_slides", "ok", "ok", &d);
}

#[test]
fn initialization_exactly_once_in_dependency_order() {
    let l = run(&SLIDES_A);
    // libtlink is a dependency of both the executable and libtwo, and still runs once.
    assert_eq!(l.counter, 1);
    assert_eq!(
        l.seen, 1,
        "executable initializer observed libtlink already initialized"
    );
    assert_eq!(l.inits, vec![(2, 0x1000), (0, 0x1000)]);
    assert_eq!(l.interp_calls_after_init, 2);
}

fn try_case(name: &str, slides: &[(&str, u64)]) -> (Result<Program, LoadError>, usize, usize) {
    let c = case(name);
    let st = store(&c);
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let req = Request { main: MAIN, slides };
    let r = plan_and_load(
        &st[..],
        &req,
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    );
    let pages = space.mapped_pages();
    let actions = m.hw.0.len();
    record(name, &r);
    (r, pages, actions)
}

#[test]
fn base_case_loads() {
    let (r, pages, _) = try_case("base", &SLIDES_A);
    assert!(r.is_ok());
    assert_eq!(
        pages, 9,
        "three pages per image; __PAGEZERO is never mapped"
    );
}

#[test]
fn missing_strong_symbol_rejects() {
    let (r, pages, actions) = try_case("missing_symbol", &SLIDES_A);
    let e = r.unwrap_err();
    assert_eq!((e.status(), e.reason()), ("fail", "unresolved_symbol"));
    match e {
        LoadError::Plan(p) => assert_eq!(p.detail, "_tl_absent in /usr/lib/libtlink.dylib"),
        e => panic!("{e:?}"),
    }
    assert_eq!((pages, actions), (0, 0), "nothing mapped");
}

#[test]
fn missing_library_rejects() {
    let (r, pages, actions) = try_case("missing_library", &SLIDES_A);
    let e = r.unwrap_err();
    assert_eq!((e.status(), e.reason()), ("fail", "missing_dylib"));
    match e {
        LoadError::Plan(p) => assert_eq!(p.detail, LIB),
        e => panic!("{e:?}"),
    }
    assert_eq!((pages, actions), (0, 0));
}

#[test]
fn unknown_command_fails_explicitly() {
    let (r, pages, _) = try_case("unknown_command", &SLIDES_A);
    let e = r.unwrap_err();
    assert_eq!((e.status(), e.reason()), ("unsupported", "load_command"));
    assert_eq!(pages, 0);
}

#[test]
fn elf_input_is_not_mach_o() {
    let mut elf = vec![0u8; 0x100];
    elf[..4].copy_from_slice(b"\x7fELF");
    let c = case("base");
    let mut st = store(&c);
    st.retain(|(p, _)| *p != MAIN);
    st.push((MAIN, &elf));
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let req = Request {
        main: MAIN,
        slides: &SLIDES_A,
    };
    let e = plan_and_load(
        &st[..],
        &req,
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    )
    .unwrap_err();
    assert_eq!(e.reason(), "malformed");
    assert_eq!(space.mapped_pages(), 0);
}

// ---------------------------------------------------------------- tampered plans

fn base_plan() -> LinkPlan {
    let c = case("base");
    let st = store(&c);
    plan(
        &st[..],
        &Request {
            main: MAIN,
            slides: &SLIDES_A,
        },
    )
    .unwrap()
}

fn load_plan(p: &LinkPlan) -> (Result<Program, LoadError>, usize, usize) {
    let c = case("base");
    let st = store(&c);
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let r = load(p, &st[..], &mut space, &mut m.frames, &mut mem, &mut m.hw);
    (r, space.mapped_pages(), m.hw.0.len())
}

fn escape(p: &LinkPlan) -> &'static str {
    let (r, pages, actions) = load_plan(p);
    assert_eq!((pages, actions), (0, 0), "rejected before any mapping");
    match r {
        Err(LoadError::FixupEscape { why, .. }) => why,
        other => panic!("expected fixup_escape, got {other:?}"),
    }
}

#[test]
fn image_limit_precedes_mapping() {
    // Exercise C03 independently of the planner's own graph limit.
    let mut p = base_plan();
    let template = p.images[1].clone();
    while p.images.len() < 79 {
        let mut next = template.clone();
        let delta = (p.images.len() as u64) << 32;
        next.slide += delta;
        next.base += delta;
        for seg in &mut next.segments {
            seg.va += delta;
        }
        p.images.push(next);
    }
    let mut missing = template.clone();
    missing.path = "/absent.dylib".into();
    p.images.push(missing);
    let (result, pages, actions) = load_plan(&p);
    assert!(
        matches!(result, Err(LoadError::Image { image, why: "planned image absent from store" }) if image == "/absent.dylib")
    );
    assert_eq!((pages, actions), (0, 0));
    p.images.push(template);
    let (result, pages, actions) = load_plan(&p);
    assert!(matches!(result, Err(LoadError::TooMany { what: "images" })));
    assert_eq!((pages, actions), (0, 0));

    check_unverified_large_limit(&p, "images");
}

#[test]
fn unverified_large_store_keeps_default_fixup_limit() {
    let mut p = base_plan();
    p.fixups.resize(65537, p.fixups[0].clone());
    check_unverified_large_limit(&p, "fixups");
}

// An opted-in store alone must not expand unverified aliases loads.
fn check_unverified_large_limit(p: &LinkPlan, expected: &str) {
    struct Large;
    impl tirol_link_plan::Store for Large {
        fn large_store(&self) -> bool {
            true
        }
        fn get(&self, _: &str) -> Option<&[u8]> {
            panic!("must reject before reading images")
        }
    }
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let result = tirol_linker::load_c05_profile(
        tirol_linker::LinkProfile::Aliases,
        p,
        &Large,
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    );
    assert!(matches!(result, Err(LoadError::TooMany { what }) if what == expected));
    assert_eq!((space.mapped_pages(), m.hw.0.len()), (0, 0));
}

#[test]
fn untampered_plan_loads() {
    let (r, pages, _) = load_plan(&base_plan());
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(pages, 9);
}

#[test]
fn reexport_profile_checks_final_provider_before_mapping() {
    let mut p = base_plan();
    let c = case("base");
    let st = store(&c);
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    // Forge both fields together: a range check alone would accept this pair.
    let fix = p
        .fixups
        .iter_mut()
        .find(|f| {
            matches!(&f.action,
        Action::Bind { symbol, .. } if symbol == "_tl_counter")
        })
        .unwrap();
    if let Action::Bind { from, value, .. } = &mut fix.action {
        assert_ne!(*from, Some(0));
        *from = Some(0);
        *value = p.images[0].base + 0x1000;
    }
    let result = tirol_linker::load_c05_profile(
        tirol_linker::LinkProfile::Reexports,
        &p,
        &st[..],
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    );
    assert!(matches!(
        result,
        Err(LoadError::Image {
            why: "profile plan differs from store",
            ..
        })
    ));
    assert_eq!((space.mapped_pages(), m.hw.0.len()), (0, 0));
}

#[test]
fn forged_rtti_marker_never_reaches_memory() {
    let mut p = base_plan();
    let c = case("base");
    let st = store(&c);
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let fix = p
        .fixups
        .iter_mut()
        .find(|f| f.image != 0 && matches!(f.action, Action::Rebase { .. }))
        .unwrap();
    if let Action::Rebase { value } = &mut fix.action {
        *value |= 1u64 << 63;
    }
    assert!(matches!(
        load_plan(&p).0,
        Err(LoadError::FixupEscape { .. })
    ));
    let result = tirol_linker::load_c05_profile(
        tirol_linker::LinkProfile::Aliases,
        &p,
        &st[..],
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    );
    assert!(matches!(
        result,
        Err(LoadError::Image {
            why: "profile plan differs from store",
            ..
        })
    ));
    assert_eq!((space.mapped_pages(), m.hw.0.len()), (0, 0));
}

#[test]
fn fixups_cannot_escape_mapped_objects() {
    let p = base_plan();
    let exe = p.images[0].base;
    let lib = p.images[2].base;
    // Index of the exe's first rebase and of the exe's bind of _tl_counter.
    let rebase = p
        .fixups
        .iter()
        .position(|f| f.image == 0 && matches!(f.action, Action::Rebase { .. }))
        .unwrap();
    let bind = p
        .fixups
        .iter()
        .position(|f| matches!(&f.action, Action::Bind { symbol, .. } if symbol == "_tl_counter"))
        .unwrap();

    type Tamper = Box<dyn Fn(&mut LinkPlan)>;
    let cases: Vec<(&str, Tamper, &str)> = vec![
        (
            "into own text",
            Box::new(move |p| p.fixups[rebase].addr = exe + 0x1000),
            "location outside a writable mapped segment of its image",
        ),
        (
            "into own linkedit (read-only)",
            Box::new(move |p| p.fixups[rebase].addr = exe + 0x8000),
            "location outside a writable mapped segment of its image",
        ),
        (
            "straddles end of __DATA",
            Box::new(move |p| p.fixups[rebase].addr = exe + 0x8000 - 4),
            "misaligned pointer",
        ),
        (
            "into another image's data",
            Box::new(move |p| p.fixups[rebase].addr = lib + 0x4008),
            "location outside a writable mapped segment of its image",
        ),
        (
            "into __PAGEZERO",
            Box::new(move |p| p.fixups[rebase].addr = 0x1000),
            "location outside a writable mapped segment of its image",
        ),
        (
            "past user VA",
            Box::new(move |p| p.fixups[rebase].addr = u64::MAX - 7),
            "location outside a writable mapped segment of its image",
        ),
        (
            "misaligned",
            Box::new(move |p| p.fixups[rebase].addr += 4),
            "misaligned pointer",
        ),
        (
            "unknown image",
            Box::new(move |p| p.fixups[rebase].image = 9),
            "fixup names an image that is not loaded",
        ),
        (
            "rebase value outside own image",
            Box::new(move |p| {
                p.fixups[rebase].action = Action::Rebase {
                    value: lib + 0x1000,
                }
            }),
            "rebase value outside its own mapped image",
        ),
        (
            "rebase value one past the image",
            Box::new(move |p| {
                p.fixups[rebase].action = Action::Rebase {
                    value: exe + 0xc000,
                }
            }),
            "rebase value outside its own mapped image",
        ),
        (
            "bind value in a different image than its source",
            Box::new(move |p| {
                if let Action::Bind { value, .. } = &mut p.fixups[bind].action {
                    *value = exe + 0x1000
                }
            }),
            "bind value outside its source image",
        ),
        (
            "unresolved strong bind",
            Box::new(move |p| {
                if let Action::Bind {
                    value, resolved, ..
                } = &mut p.fixups[bind].action
                {
                    *value = 0;
                    *resolved = false
                }
            }),
            "unresolved bind that is not a weak import at 0",
        ),
        (
            "bind source not loaded",
            Box::new(move |p| {
                if let Action::Bind { from, .. } = &mut p.fixups[bind].action {
                    *from = Some(7)
                }
            }),
            "bind source image is not loaded",
        ),
        (
            "duplicate location",
            Box::new(move |p| {
                let f = p.fixups[rebase].clone();
                p.fixups.push(f)
            }),
            "two fixups write the same location",
        ),
    ];
    for (name, tamper, why) in cases {
        let mut t = p.clone();
        tamper(&mut t);
        assert_eq!(escape(&t), why, "{name}");
    }
}

#[test]
fn last_data_slot_is_accepted() {
    // Positive control for the boundary: the final 8 bytes of a writable segment.
    let mut p = base_plan();
    let exe = p.images[0].base;
    let i = p
        .fixups
        .iter()
        .position(|f| f.image == 0 && matches!(f.action, Action::Rebase { .. }))
        .unwrap();
    p.fixups[i].addr = exe + 0x8000 - 8;
    p.init_order.retain(|&(img, _)| img != 0); // its slot no longer holds the initializer
    let (r, _, _) = load_plan(&p);
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn plan_must_match_bytes() {
    let mut p = base_plan();
    p.images[1].segments[1].va += PAGE;
    let (r, pages, _) = load_plan(&p);
    assert_eq!(r.unwrap_err().reason(), "image_mismatch");
    assert_eq!(pages, 0);
    let mut p = base_plan();
    p.images[0].ignored.push(0x1d);
    let e = load_plan(&p).0.unwrap_err();
    assert_eq!(e.reason(), "image_mismatch");
}

#[test]
fn bad_initializer_rejects() {
    let mut p = base_plan();
    p.init_order[0].1 = p.images[2].base + 0x4000; // data page, not code
    assert_eq!(load_plan(&p).0.unwrap_err().reason(), "image_mismatch");
    let mut p = base_plan();
    let first = p.init_order[0];
    p.init_order.push(first); // listed twice
    assert_eq!(load_plan(&p).0.unwrap_err().reason(), "image_mismatch");
}

// ---------------------------------------------------------------- initializer faults

struct Failing(usize);
impl Cpu for Failing {
    fn call(&mut self, pc: u64, _: &[u64]) -> Result<u64, Fault> {
        self.0 += 1;
        Err(Fault {
            pc,
            why: "injected",
        })
    }
}

#[test]
fn faulting_initializer_never_reruns() {
    let (r, _, _) = load_plan(&base_plan());
    let mut p = r.unwrap();
    let mut cpu = Failing(0);
    assert_eq!(
        p.run_initializers(&mut cpu).unwrap_err().reason(),
        "init_fault"
    );
    assert_eq!(
        p.run_initializers(&mut cpu),
        Err(LoadError::AlreadyInitialized)
    );
    assert_eq!(
        p.call(&mut cpu, p.entry_pc, &[]),
        Err(LoadError::NotInitialized)
    );
    assert_eq!(cpu.0, 1, "only the first initializer was attempted, once");
    assert!(!p.initialized());
}

// ---------------------------------------------------------------- permissions in the double

#[test]
fn test_cpu_honours_permissions() {
    let c = case("base");
    let st = store(&c);
    let mut m = Machine::new();
    let mut space: AddressSpace<SLOTS> = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let req = Request {
        main: MAIN,
        slides: &SLIDES_A,
    };
    let mut p = plan_and_load(
        &st[..],
        &req,
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    )
    .unwrap();
    let mut cpu = Interp::new(&space, &mut mem);
    p.run_initializers(&mut cpu).unwrap();
    let counter = p.lookup(&st[..], LIB, "_tl_counter").unwrap();
    let e = p.call(&mut cpu, counter, &[]).unwrap_err();
    assert!(
        matches!(
            e,
            LoadError::CallFault {
                fault: Fault {
                    why: "instruction fetch without execute permission",
                    ..
                },
                ..
            }
        ),
        "{e:?}"
    );
    assert_eq!(
        p.call(&mut cpu, 0x1000, &[]).unwrap_err().reason(),
        "call_fault",
        "__PAGEZERO unmapped"
    );
    assert!(p.lookup(&st[..], LIB, "_tl_absent").is_err());
    assert!(p
        .lookup(&st[..], "/usr/lib/libother.dylib", "_tl_get")
        .is_err());
}

/// Move image `i` to `slide`, keeping the plan consistent with its bytes.
fn reslide(p: &mut LinkPlan, i: usize, slide: u64) {
    let im = &mut p.images[i];
    for s in &mut im.segments {
        s.va = s.va - im.slide + slide;
    }
    im.base = im.base - im.slide + slide;
    im.slide = slide;
}

#[test]
fn overlapping_images_reject() {
    let mut p = base_plan();
    reslide(&mut p, 2, 0x3_0000_0000); // onto libtwo
    let (r, pages, _) = load_plan(&p);
    assert_eq!(r.unwrap_err().reason(), "overlap");
    assert_eq!(pages, 0);
    let mut p = base_plan();
    reslide(&mut p, 2, 0x8000_0000); // inside the executable's __PAGEZERO reserve
    assert_eq!(load_plan(&p).0.unwrap_err().reason(), "overlap");
}

#[test]
fn unaligned_segment_rejects() {
    let mut p = base_plan();
    reslide(&mut p, 2, 0x2_0000_1000); // 4 KiB aligned only
    let e = load_plan(&p).0.unwrap_err();
    assert_eq!(
        (e.status(), e.reason()),
        ("unsupported", "unsupported_segment")
    );
}

mod commands {
    use super::*;
    use tirol_link_plan::macho::*;

    fn word(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    fn put(b: &mut [u8], at: usize, value: u32) {
        b[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    // Grow the command area into the original fixture's zero padding.
    fn append(b: &mut [u8], cmd: u32, size: u32, fill: u8) -> usize {
        let len = word(b, 20);
        let at = 32 + len as usize;
        let end = at + size as usize;
        assert!(b[at..end].iter().all(|x| *x == 0));
        put(b, 16, word(b, 16) + 1);
        put(b, 20, len + size);
        put(b, at, cmd);
        put(b, at + 4, size);
        b[at + 8..end].fill(fill);
        at
    }

    fn planned(c: &Case) -> LinkPlan {
        plan(
            &store(c)[..],
            &Request {
                main: MAIN,
                slides: &SLIDES_A,
            },
        )
        .unwrap()
    }

    #[test]
    fn enforced_missing_main_clears_preflight() {
        let mut m = Machine::new();
        let mut space = m.space();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let mut report = tirol_linker::Report {
            checked: 9,
            compared: 16384,
            preflight_flags: 0x22000201,
            entitlements: Some(true),
            denied: None,
        };
        let p = planned(&case("base"));
        let empty: &[(&str, &[u8])] = &[];
        let err = tirol_linker::load_c05_enforced(
            &p,
            empty,
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
            &mut report,
        )
        .err()
        .unwrap();
        assert!(matches!(
            err,
            LoadError::Image {
                why: "missing main",
                ..
            }
        ));
        assert_eq!(
            (
                report.checked,
                report.compared,
                report.preflight_flags,
                report.entitlements
            ),
            (0, 0, 0, None)
        );
        assert!(report.denied.is_none() && m.hw.0.is_empty());
        space.destroy(&mut m.frames, &mut m.hw).unwrap();
    }

    fn attempt(c: &Case, p: &LinkPlan, c05: bool) -> Result<Program, LoadError> {
        let mut m = Machine::new();
        let mut space = m.space();
        let before = m.frames.live_frames();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let loader = if c05 { tirol_linker::load_c05 } else { load };
        let result = loader(
            p,
            &store(c)[..],
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
        );
        if result.is_err() {
            assert_eq!(space.mapped_pages(), 0);
            assert_eq!(m.frames.live_frames(), before);
            assert!(m.hw.0.is_empty());
        }
        space.destroy(&mut m.frames, &mut m.hw).unwrap();
        assert_eq!(m.frames.live_frames(), 0);
        result
    }

    const METADATA: [u32; 4] = [
        LC_CODE_SIGNATURE,
        LC_SOURCE_VERSION,
        LC_FUNCTION_STARTS,
        LC_DATA_IN_CODE,
    ];
    // gen.py places __LINKEDIT after two 16 KiB pages, extending to EOF.
    const START: u32 = 0x8000;

    fn metadata(b: &mut [u8], cmd: u32, offset: u32, length: u32) -> usize {
        let at = append(b, cmd, 16, 0);
        put(b, at + 8, offset);
        put(b, at + 12, length);
        at
    }

    fn reject_metadata(c: &Case, p: &LinkPlan) {
        for profile in [false, true] {
            assert_eq!(
                attempt(c, p, profile).unwrap_err().reason(),
                "image_mismatch"
            );
        }
    }

    #[test]
    fn signature_vectors() {
        for name in [
            "signed",
            "signature_before",
            "signature_past_eof",
            "signature_overlap",
            "signature_overflow",
            "signature_short",
        ] {
            let c = case(name);
            let p = planned(&c);
            for c05 in [false, true] {
                let result = attempt(&c, &p, c05);
                record(name, &result);
                if name != "signed" {
                    assert_eq!(result.unwrap_err().reason(), "image_mismatch", "{name}");
                    continue;
                }
                assert_unverified(result, MAIN);
            }
        }
        let mut c = case("signed");
        c[0] = case("base").remove(0);
        for c05 in [false, true] {
            assert_unverified(attempt(&c, &planned(&c), c05), "/usr/lib/libtlink.dylib");
        }
    }

    fn assert_unverified(result: Result<Program, LoadError>, path: &str) {
        assert_eq!(
            result.unwrap_err(),
            LoadError::UnsupportedCommand {
                image: path.into(),
                cmd: LC_CODE_SIGNATURE
            }
        );
    }

    #[test]
    fn signature_intersections_and_boundaries() {
        for cmd in [LC_DATA_IN_CODE, LC_FUNCTION_STARTS] {
            let mut c = case("signed");
            let b = &mut c[0].1;
            let end = b.len() as u32;
            let at = metadata(b, cmd, end - 16, 0);
            let p = planned(&c);
            assert_unverified(attempt(&c, &p, false), MAIN);
            put(&mut c[0].1, at + 12, 1);
            reject_metadata(&c, &p);
        }
        let mut c = case("signed");
        let b = &mut c[0].1;
        let end = b.len() as u32;
        let sym = b
            .windows(8)
            .position(|w| w == [2, 0, 0, 0, 24, 0, 0, 0])
            .unwrap();
        put(b, sym + 8, end - 31);
        put(b, sym + 12, 1);
        reject_metadata(&c, &planned(&c));
        let mut c = case("signed");
        let b = &mut c[0].1;
        let end = b.len() as u32;
        let at = append(b, LC_DYSYMTAB, 80, 0);
        put(b, at + 56, end - 19); // one 4-byte indirect symbol crosses into signature
        put(b, at + 60, 1);
        assert_eq!(
            attempt(&c, &planned(&c), true).unwrap_err().reason(),
            "image_mismatch"
        );

        let mut c = case("base");
        let end = c[0].1.len() as u32;
        c[0].1.extend_from_slice(&[0; 16]);
        let at = metadata(&mut c[0].1, LC_CODE_SIGNATURE, end, 0);
        let p = planned(&c);
        assert_unverified(attempt(&c, &p, false), MAIN);
        put(&mut c[0].1, at + 12, 1);
        reject_metadata(&c, &p);
    }

    #[test]
    #[ignore = "requires the L04 build, see README"]
    fn l04_load() {
        let dir = std::path::PathBuf::from("target/l04");
        let lib = "/usr/lib/system/libsystem_kernel.dylib";
        for (file, main, slide) in [
            ("main", MAIN, 0),
            ("probe", "/bin/probe", 0x1_0000_0000),
            ("probe.raw", "/bin/probe", 0x1_0000_0000),
        ] {
            let c = vec![
                (main.into(), std::fs::read(dir.join(file)).unwrap()),
                (
                    lib.into(),
                    std::fs::read(dir.join("libsystem_kernel.dylib")).unwrap(),
                ),
            ];
            let p = plan(
                &store(&c)[..],
                &Request {
                    main,
                    slides: &[(main, slide), (lib, 0x2_0000_0000)],
                },
            )
            .unwrap();
            for c05 in [false, true] {
                assert_unverified(
                    attempt(&c, &p, c05),
                    if file == "main" { MAIN } else { lib },
                );
            }
        }
    }

    #[test]
    fn metadata_at_both_layouts() {
        let expected = run(&SLIDES_A);
        for mask in 0..8 {
            let mut c = case("base");
            for (i, (_, b)) in c.iter_mut().enumerate() {
                let end = b.len() as u32;
                if mask & 1 != 0 {
                    append(b, LC_SOURCE_VERSION, 16, [0, 1, 255][i]);
                }
                for (bit, cmd) in [(2, LC_FUNCTION_STARTS), (4, LC_DATA_IN_CODE)] {
                    if mask & bit != 0 {
                        let (offset, len) = [(START, end - START), (START, 0), (end, 0)][i];
                        metadata(b, cmd, offset, len);
                    }
                }
            }
            for slides in [&SLIDES_A, &SLIDES_B] {
                let p = plan(&store(&c)[..], &Request { main: MAIN, slides }).unwrap();
                attempt(&c, &p, true).unwrap();
                assert_eq!(run_case(&c, slides), expected);
            }
        }
    }

    #[test]
    fn malformed_metadata_and_stale_plans() {
        for cmd in METADATA {
            for size in [8, 24] {
                let mut c = case("base");
                append(&mut c[0].1, cmd, size, 0);
                reject_metadata(&c, &planned(&c));
            }
            let mut c = case("base");
            let omitted = planned(&c);
            let at = metadata(&mut c[1].1, cmd, START, 0);
            reject_metadata(&c, &omitted);
            let p = planned(&c);
            let mut truncated = c.clone();
            truncated[1].1.truncate(at + 15);
            reject_metadata(&truncated, &p);
            metadata(&mut c[1].1, cmd, START, 1);
            reject_metadata(&c, &planned(&c));
        }
    }

    #[test]
    fn metadata_requires_file_backed_linkedit() {
        for cmd in [LC_FUNCTION_STARTS, LC_DATA_IN_CODE] {
            let mut c = case("base");
            let b = &mut c[2].1;
            let end = b.len() as u32;
            b.extend_from_slice(&[0; 16]); // bytes after __LINKEDIT, still in file
            let at = metadata(b, cmd, end - 1, 1);
            let p = planned(&c);
            for profile in [false, true] {
                attempt(&c, &p, profile).unwrap();
            }
            for (offset, len) in [
                (START - 1, 0),
                (START - 1, 1),
                (end, 1),
                (end + 1, 0),
                (end - 1, 2),
                (end, 17),
                (u32::MAX, 1),
                (START, u32::MAX),
            ] {
                put(&mut c[2].1, at + 8, offset);
                put(&mut c[2].1, at + 12, len);
                reject_metadata(&c, &p);
            }
            let b = &mut c[2].1;
            let name = b.windows(10).position(|w| w == b"__LINKEDIT").unwrap();
            b[name] = b'X';
            put(b, at + 8, START);
            for len in [0, 1] {
                put(&mut c[2].1, at + 12, len);
                reject_metadata(&c, &planned(&c));
            }
        }
    }

    #[test]
    fn linkedit_must_be_unambiguous_even_for_empty_ranges() {
        let mut c = case("base");
        let b = &mut c[0].1;
        metadata(b, LC_DATA_IN_CODE, START, 0);
        let name = b.windows(10).position(|w| w == b"__LINKEDIT").unwrap();
        // Segment filesize is 48 bytes from the command start, 40 from segname.
        b[name + 40..name + 48].fill(0);
        let p = planned(&c);
        for profile in [false, true] {
            attempt(&c, &p, profile).unwrap();
        }
        let b = &mut c[0].1;
        let other = b.windows(6).position(|w| w == b"__DATA").unwrap();
        b[other..other + 10].copy_from_slice(b"__LINKEDIT");
        reject_metadata(&c, &planned(&c));
    }

    #[test]
    fn uuid_is_metadata_at_both_layouts() {
        let mut c = case("base");
        let expected = run(&SLIDES_A);
        for (i, (_, b)) in c.iter_mut().enumerate() {
            append(b, LC_UUID, 24, i as u8 + 1);
        }
        let p = planned(&c);
        for slides in [&SLIDES_A, &SLIDES_B] {
            assert_eq!(run_case(&c, slides), expected);
        }
        for (_, b) in &mut c {
            let end = 32 + word(b, 20) as usize;
            // Even a command-shaped payload is opaque.
            put(b, end - 16, LC_UUID);
            put(b, end - 12, 24);
        }
        attempt(&c, &p, false).unwrap();
        for slides in [&SLIDES_A, &SLIDES_B] {
            assert_eq!(run_case(&c, slides), expected);
        }
    }

    #[test]
    fn malformed_uuid_and_command_bounds() {
        for size in [8, 16, 32] {
            let mut c = case("base");
            append(&mut c[0].1, LC_UUID, size, 1);
            assert_eq!(
                attempt(&c, &planned(&c), false).unwrap_err().reason(),
                "image_mismatch"
            );
        }
        let mut c = case("base");
        let at = append(&mut c[1].1, LC_UUID, 24, 1);
        let p = planned(&c);
        let n = word(&c[1].1, 16);
        let len = word(&c[1].1, 20);
        for (offset, value) in [
            (16, n - 1),
            (16, n + 1),
            (16, u32::MAX),
            (20, len - 8),
            (20, len + 8),
            (20, u32::MAX),
            (at + 4, u32::MAX),
        ] {
            let mut bad = c.clone();
            put(&mut bad[1].1, offset, value);
            assert_eq!(
                attempt(&bad, &p, false).unwrap_err().reason(),
                "image_mismatch"
            );
        }
        let mut truncated = c.clone();
        truncated[1].1.truncate(at + 23);
        assert_eq!(
            attempt(&truncated, &p, false).unwrap_err().reason(),
            "image_mismatch"
        );
        append(&mut c[1].1, LC_UUID, 24, 2);
        assert_eq!(
            attempt(&c, &planned(&c), false).unwrap_err().reason(),
            "image_mismatch"
        );
    }

    #[test]
    fn ordered_ids_and_multiplicity() {
        let mut c = case("base");
        append(&mut c[0].1, LC_UUID, 24, 0);
        for change in 0..3 {
            let mut p = planned(&c);
            let ids = &mut p.images[0].ignored;
            match change {
                0 => {
                    assert_eq!(ids.pop(), Some(LC_UUID));
                }
                1 => ids.push(LC_SYMTAB),
                _ => ids.swap(0, 1),
            }
            for c05 in [false, true] {
                assert_eq!(attempt(&c, &p, c05).unwrap_err().reason(), "image_mismatch");
            }
        }
    }

    #[test]
    fn omission_cannot_hide_unsupported_commands() {
        for cmd in [LC_SEGMENT_SPLIT_INFO, 0x7777, LC_RPATH] {
            let mut c = case("base");
            let p = planned(&c);
            append(&mut c[2].1, cmd, 16, 0);
            for c05 in [false, true] {
                let e = attempt(&c, &p, c05).unwrap_err();
                assert_eq!(e.status(), "unsupported");
                if cmd == LC_SEGMENT_SPLIT_INFO {
                    assert_eq!(
                        e,
                        LoadError::UnsupportedCommand {
                            image: c[2].0.clone(),
                            cmd
                        }
                    );
                    assert_eq!(attempt(&c, &planned(&c), c05).unwrap_err(), e);
                }
            }
        }
    }

    #[test]
    fn dysymtab_requires_intact_plan() {
        let mut c = case("base");
        let stripped = planned(&c);
        append(&mut c[0].1, LC_DYSYMTAB, 80, 0);
        let p = planned(&c);
        for profile in [false, true] {
            assert_eq!(
                attempt(&c, &stripped, profile).unwrap_err().reason(),
                "image_mismatch"
            );
            attempt(&c, &p, profile).unwrap();
        }
    }

    #[test]
    fn dysymtab_checks_symbol_groups_and_file_arrays() {
        let mut c = case("base");
        let b = &mut c[0].1;
        let sym = b
            .windows(8)
            .position(|w| w == [2, 0, 0, 0, 24, 0, 0, 0])
            .unwrap();
        let at = append(b, LC_DYSYMTAB, 80, 0);
        let end = b.len() as u32;
        put(b, sym + 8, end - 48);
        put(b, sym + 12, 3);
        put(b, sym + 16, end);
        for i in 0..3 {
            put(b, at + 8 + i * 8, i as u32);
            put(b, at + 12 + i * 8, 1);
        }
        let widths = [8, 56, 4, 4, 8, 8];
        for (i, width) in widths.into_iter().enumerate() {
            put(b, at + 32 + i * 8, end - width);
            put(b, at + 36 + i * 8, 1);
        }
        let p = planned(&c);
        attempt(&c, &p, false).unwrap();
        let reject = |field, value| {
            let mut bad = c.clone();
            put(&mut bad[0].1, field, value);
            for profile in [false, true] {
                let err = attempt(&bad, &p, profile).unwrap_err();
                assert!(
                    matches!(err, LoadError::Image {why, ..} if why.contains("LC_DYSYMTAB")),
                    "{err:?}"
                );
            }
        };
        for group in [8, 16, 24] {
            reject(at + group, 3);
            reject(at + group + 4, u32::MAX);
        }
        for (i, width) in widths.into_iter().enumerate() {
            reject(at + 32 + i * 8, end - width + 1);
            reject(at + 36 + i * 8, u32::MAX);
        }
        reject(sym + 12, 4);
        reject(sym + 20, 1);
        append(&mut c[0].1, LC_DYSYMTAB, 80, 0);
        reject_metadata(&c, &planned(&c));
    }

    #[test]
    fn partial_linkedit_preserves_file_and_logical_bounds() {
        let mut c = case("base");
        let b = &mut c[0].1;
        let seg = b.windows(10).position(|w| w == b"__LINKEDIT").unwrap() - 8;
        let size = word(b, seg + 48);
        put(b, seg + 32, size + 1);
        b.extend_from_slice(&[0xab; 16]); // beyond filesize, must never be copied
        let p = planned(&c);
        let le = p.images[0]
            .segments
            .iter()
            .find(|s| s.name == "__LINKEDIT")
            .unwrap();
        let mut m = Machine::new();
        let mut space = m.space();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        load(
            &p,
            &store(&c)[..],
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
        )
        .unwrap();
        let mut tail = vec![1; 0x4000 - size as usize];
        space.copy_in(&mem, le.va + le.filesize, &mut tail).unwrap();
        assert!(tail.iter().all(|x| *x == 0));
        space.destroy(&mut m.frames, &mut m.hw).unwrap();
        let mut forged = p.clone();
        let f = forged
            .fixups
            .iter_mut()
            .find(|f| f.image == 0 && matches!(f.action, Action::Rebase { .. }))
            .unwrap();
        f.action = Action::Rebase {
            value: le.va + le.vmsize,
        };
        assert_eq!(
            attempt(&c, &forged, false).unwrap_err().reason(),
            "fixup_escape"
        );
        let mut renamed = c.clone();
        renamed[0].1[seg + 8] = b'X';
        assert_eq!(
            attempt(&renamed, &planned(&renamed), false)
                .unwrap_err()
                .reason(),
            "unsupported_segment"
        );
        reject_metadata(&renamed, &p); // forged plan name cannot grant the exception

        put(&mut c[0].1, seg + 32, size - 1);
        assert!(parse(&c[0].1).is_err());
        reject_metadata(&c, &p);
    }
}

/// Built from the public C06 program by integration/signatures/guest.sh.
#[test]
#[ignore = "requires freshly signed C06 images"]
fn signed_plan_omission() {
    let dir = std::path::PathBuf::from(std::env::var_os("TIROL_C06_FIXTURES").unwrap());
    let main = "/bin/c06prog";
    let system = "/usr/lib/libSystem.B.dylib";
    let lib = "/usr/lib/libc06.dylib";
    let images: Case = [
        (main, "c06prog.signed"),
        (system, "libSystem.B.dylib"),
        (lib, "libc06.dylib"),
    ]
    .into_iter()
    .map(|(path, file)| (path.into(), std::fs::read(dir.join(file)).unwrap()))
    .collect();
    let files = store(&images);
    for [a, b, c] in [
        [0x1_0000_0000, 0x2_0000_0000, 0x2_1000_0000],
        [0x7_2340_0000, 0x9_8760_4000, 0x8_0000_8000],
    ] {
        let mut p = plan(
            &files[..],
            &Request {
                main,
                slides: &[(main, a), (system, b), (lib, c)],
            },
        )
        .unwrap();
        let ids = &mut p.images[0].ignored;
        let index = ids
            .iter()
            .position(|&x| x == tirol_link_plan::macho::LC_CODE_SIGNATURE)
            .unwrap();
        ids.remove(index);
        let mut m = Machine::new();
        let mut space = m.space();
        let before = m.frames.live_frames();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let mut report = tirol_linker::Report::default();
        let error = tirol_linker::load_c05_enforced(
            &p,
            &files[..],
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
            &mut report,
        )
        .err()
        .unwrap();
        assert!(matches!(
            error,
            LoadError::Image {
                why: "ignored commands differ or invalid metadata",
                ..
            }
        ));
        assert!(report.checked > 0 && report.denied.is_none());
        assert_eq!(space.mapped_pages(), 0);
        assert_eq!(m.frames.live_frames(), before);
        assert!(m.hw.0.is_empty());
        p.images[0]
            .ignored
            .insert(index, tirol_link_plan::macho::LC_CODE_SIGNATURE);
        let (program, _) = tirol_linker::load_c05_enforced(
            &p,
            &files[..],
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
            &mut report,
        )
        .unwrap();
        let sig = program.images[0].signature.as_ref().unwrap();
        assert!(sig.start < sig.end);
        assert_eq!(sig.end, images[0].1.len() as u64);
        assert!(program.images[1..]
            .iter()
            .all(|image| image.signature.is_none()));
        space.destroy(&mut m.frames, &mut m.hw).unwrap();
        assert_eq!(m.frames.live_frames(), 0);
    }
}

#[test]
fn marked_rtti_preserves_name_and_vtable_at_both_slides() {
    use tirol_linker::{load_c05_profile, LinkProfile};
    const MAIN_PATH: &str = "/bin/tplan";
    const DYLIB: &str = "/usr/lib/libtplan.dylib";
    const ABI: &str = "/usr/lib/libc++abi.dylib";
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cases = generate(root.join("fixtures/rtti.py"), "fixtures-rtti", |name| {
        if name == "tplan" {
            MAIN_PATH.to_string()
        } else {
            format!("/usr/lib/{name}")
        }
    });
    for (case, delta) in ["marked", "chained"]
        .into_iter()
        .flat_map(|case| [0, 0x1234_4000].map(|delta| (case, delta)))
    {
        let st = store(&cases[case]);
        let base = 0x2_0000_0000 + delta;
        let provider = 0x3_0000_0000 + 2 * delta;
        let req = Request {
            main: MAIN_PATH,
            slides: &[(MAIN_PATH, delta), (DYLIB, base), (ABI, provider)],
        };
        assert!(LinkProfile::Weak.plan(&st[..], &req).is_err());
        let p = LinkProfile::Aliases.plan(&st[..], &req).unwrap();
        let mut m = Machine::new();
        let mut space = m.space();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        load_c05_profile(
            LinkProfile::Aliases,
            &p,
            &st[..],
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
        )
        .unwrap();
        let cpu = Interp::new(&space, &mut mem);
        assert_eq!(cpu.read_u64(base + 0x4100), Some(provider + 0x1010));
        let marked = cpu.read_u64(base + 0x4108).unwrap();
        assert_eq!(marked, (1u64 << 63) | (base + 0x1080));
        assert_eq!(
            cpu.read_u64(marked & !(1u64 << 63)).unwrap().to_le_bytes()[..5],
            *b"3Foo\0"
        );
    }
}

#[test]
fn bundled_chained_main_rechecks_provider_and_initializers() {
    use tirol_linker::{load_c05_profile, LinkProfile};
    const APP: &str = "/bin/tplan";
    const PROVIDER: &str = "/Frameworks/libsample.dylib";
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cases = generate(root.join("fixtures/bundle.py"), "fixtures-bundle", |name| {
        if name == "tplan" {
            APP.into()
        } else {
            PROVIDER.into()
        }
    });
    let st = store(&cases["bundle"]);
    for delta in [0, 0x1234_4000] {
        let base = 0x2_0000_0000 + delta;
        let req = Request {
            main: APP,
            slides: &[(APP, delta), (PROVIDER, base)],
        };
        let plan = LinkProfile::Aliases.plan(&st[..], &req).unwrap();
        assert!(plan
            .init_order
            .ends_with(&[(0, 0x100001010 + delta), (0, 0x100001000 + delta)]));
        let mut m = Machine::new();
        let mut space = m.space();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let mut forged = plan.clone();
        forged.init_order.pop();
        let mut shadow = st.clone();
        shadow.push((
            "/first/libsample.dylib",
            st.iter().find(|e| e.0 == PROVIDER).unwrap().1,
        ));
        for (profile, p, files) in [
            (LinkProfile::Strict, &plan, &st),
            (LinkProfile::Weak, &plan, &st),
            (LinkProfile::Aliases, &forged, &st),
            (LinkProfile::Aliases, &plan, &shadow),
        ] {
            assert!(load_c05_profile(
                profile,
                p,
                &files[..],
                &mut space,
                &mut m.frames,
                &mut mem,
                &mut m.hw
            )
            .is_err());
            assert_eq!(space.mapped_pages(), 0);
        }
        // A second lookup of either image would race verification and mapping.
        struct Once<'a>(&'a [(&'a str, &'a [u8])], std::cell::Cell<u8>);
        impl tirol_link_plan::Store for Once<'_> {
            fn get(&self, path: &str) -> Option<&[u8]> {
                let i = self.0.iter().position(|e| e.0 == path)?;
                let mask = 1 << i;
                assert_eq!(self.1.get() & mask, 0);
                self.1.set(self.1.get() | mask);
                Some(self.0[i].1)
            }
        }
        load_c05_profile(
            LinkProfile::Aliases,
            &plan,
            &Once(&st, std::cell::Cell::new(0)),
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
        )
        .unwrap();
        let cpu = Interp::new(&space, &mut mem);
        // Both the executable and the provider must bind to the same address.
        for image in [0, 1] {
            let bind = plan
                .fixups
                .iter()
                .find(|f| f.image == image && matches!(f.action, Action::Bind { .. }))
                .unwrap();
            assert_eq!(cpu.read_u64(bind.addr), Some(base + 0x1010));
        }
    }
}

#[test]
fn tagged_chained_data_preserves_only_the_top_bit_after_sliding() {
    use tirol_linker::{load_c05_profile, LinkProfile};
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cases = generate(root.join("fixtures/tagged.py"), "fixtures-tagged", |name| {
        if name == "tplan" {
            "/bin/tplan".into()
        } else {
            format!("/usr/lib/{name}")
        }
    });
    for delta in [0, 0x1234_4000] {
        let main = 0x1_0000_0000 + delta;
        let req = Request {
            main: "/bin/tplan",
            slides: &[
                ("/bin/tplan", delta),
                ("/usr/lib/libtplan.dylib", 0x2_0000_0000),
            ],
        };
        for (case, files) in &cases {
            let st = store(files);
            assert!(LinkProfile::Strict.plan(&st[..], &req).is_err());
            let planned = LinkProfile::Aliases.plan(&st[..], &req);
            if !matches!(case.as_str(), "constant" | "string") {
                assert!(planned.is_err(), "{case}");
                continue;
            }
            let plan = planned.unwrap();
            let mut m = Machine::new();
            let mut space = m.space();
            let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
            let mut forged = plan.clone();
            forged
                .fixups
                .iter_mut()
                .find(|f| f.addr == main + 0x4100)
                .unwrap()
                .action = Action::Rebase {
                value: (1 << 63) | (main + 0x1000),
            };
            assert!(load_c05_profile(
                LinkProfile::Aliases,
                &forged,
                &st[..],
                &mut space,
                &mut m.frames,
                &mut mem,
                &mut m.hw
            )
            .is_err());
            assert_eq!(space.mapped_pages(), 0);
            load_c05_profile(
                LinkProfile::Aliases,
                &plan,
                &st[..],
                &mut space,
                &mut m.frames,
                &mut mem,
                &mut m.hw,
            )
            .unwrap();
            let cpu = Interp::new(&space, &mut mem);
            assert_eq!(
                cpu.read_u64(main + 0x4100),
                Some((1 << 63) | (main + 0x1080))
            );
        }
    }
}
