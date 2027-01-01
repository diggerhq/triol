//! Host tests over the original fixtures written by fixtures/gen.py (an implementation
//! independent of this crate). Fixture bytes are regenerated under target/ on each run.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use tirol_link_plan::{plan, survey, Action, ErrorKind, LinkPlan, PlanError, Request, Unsupported};

const MAIN: &str = "/bin/tplan";
const LIB: &str = "/usr/lib/libtplan.dylib";
const CYC: &str = "/usr/lib/libtcycle.dylib";
const SLIDE_MAIN: u64 = 0x8000;
const SLIDE_LIB: u64 = 0x2_0000_0000;

type Case = BTreeMap<String, Vec<u8>>;

fn fixtures() -> &'static BTreeMap<String, Case> {
    static F: OnceLock<BTreeMap<String, Case>> = OnceLock::new();
    F.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let out = root.join("target").join("fixtures-test");
        let _ = std::fs::remove_dir_all(&out);
        let st = Command::new("python3")
            .arg("-I")
            .arg(root.join("fixtures/gen.py"))
            .arg(&out)
            .status()
            .expect("python3");
        assert!(st.success(), "fixture generator failed");
        let mut all = BTreeMap::new();
        for e in std::fs::read_dir(&out).unwrap() {
            let e = e.unwrap();
            if !e.file_type().unwrap().is_dir() {
                continue;
            }
            let mut c = Case::new();
            for f in std::fs::read_dir(e.path()).unwrap() {
                let f = f.unwrap();
                let name = f.file_name().into_string().unwrap();
                let path = if name == "tplan" {
                    MAIN.to_string()
                } else {
                    format!("/usr/lib/{name}")
                };
                c.insert(path, std::fs::read(f.path()).unwrap());
            }
            all.insert(e.file_name().into_string().unwrap(), c);
        }
        all
    })
}

fn case(name: &str) -> Case {
    fixtures()
        .get(name)
        .unwrap_or_else(|| panic!("no fixture {name}"))
        .clone()
}

fn run(c: &Case, slides: &[(&str, u64)]) -> Result<LinkPlan, PlanError> {
    let store: Vec<(&str, &[u8])> = c.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
    plan(store.as_slice(), &Request { main: MAIN, slides })
}

fn std_slides() -> Vec<(&'static str, u64)> {
    vec![(MAIN, SLIDE_MAIN), (LIB, SLIDE_LIB), (CYC, 0x3_0000_0000)]
}

fn fixup_map(p: &LinkPlan) -> Vec<(usize, u64, String, u64)> {
    p.fixups
        .iter()
        .map(|f| match &f.action {
            Action::Rebase { value } => (f.image, f.addr, "rebase".to_string(), *value),
            Action::Bind { symbol, value, .. } => (f.image, f.addr, symbol.clone(), *value),
        })
        .collect()
}

fn expect_err(name: &str, slides: &[(&str, u64)]) -> PlanError {
    match run(&case(name), slides) {
        Ok(_) => panic!("{name}: planned, expected an error"),
        Err(e) => e,
    }
}

#[test]
fn base_plan_with_nonzero_slides() {
    let p = run(&case("base"), &std_slides()).unwrap();
    assert_eq!(p.images.len(), 2);
    assert_eq!(p.images[0].path, MAIN);
    assert_eq!(p.images[1].path, LIB);
    assert_eq!(p.images[0].deps[0].ordinal, 1);
    assert_eq!(p.images[0].deps[0].image, Some(1));
    assert_eq!(p.dylinker.as_deref(), Some("/usr/lib/dyld"));
    let mb = 0x1_0000_0000 + SLIDE_MAIN;
    let lb = SLIDE_LIB;
    assert_eq!(p.images[0].base, mb);
    assert_eq!(p.images[1].base, lb);
    assert_eq!(p.entry_pc, mb + 0x1000);
    // dependency initializers first, then the main executable
    assert_eq!(p.init_order, vec![(1, lb + 0x1008), (0, mb + 0x1008)]);
    let d = mb + 0x4000; // main __DATA
    let ld = lb + 0x4000; // lib __DATA
    let want = vec![
        (0, d, "_tp_add".to_string(), lb + 0x1000),
        (0, d + 8, "_tp_value".to_string(), lb + 0x4100 + 8),
        (0, d + 0x10, "_tp_maybe".to_string(), 0),
        (0, d + 0x40, "_tp_sub".to_string(), lb + 0x1010),
        (0, d + 0x60, "rebase".to_string(), mb + 0x1008),
        (0, d + 0x100, "rebase".to_string(), mb + 0x1000),
        (0, d + 0x108, "rebase".to_string(), mb + 0x1010),
        (1, ld + 0x60, "rebase".to_string(), lb + 0x1008),
        (1, ld + 0x100, "rebase".to_string(), lb + 0x1000),
    ];
    assert_eq!(fixup_map(&p), want);
}

#[test]
fn slide_moves_every_address_and_value() {
    let c = case("base");
    let a = run(&c, &[(LIB, 0x4_0000_0000)]).unwrap();
    let b = run(&c, &[(MAIN, 0xc000), (LIB, 0x4_0000_0000 + 0x10_0000)]).unwrap();
    for (x, y) in a.fixups.iter().zip(&b.fixups) {
        let ds = if x.image == 0 { 0xc000 } else { 0x10_0000 };
        assert_eq!(y.addr - x.addr, ds);
        match (&x.action, &y.action) {
            (Action::Rebase { value: v1 }, Action::Rebase { value: v2 }) => assert_eq!(v2 - v1, ds),
            (
                Action::Bind {
                    value: v1,
                    resolved: true,
                    ..
                },
                Action::Bind { value: v2, .. },
            ) => assert_eq!(v2 - v1, 0x10_0000),
            (
                Action::Bind {
                    value: 0,
                    resolved: false,
                    ..
                },
                Action::Bind { value: 0, .. },
            ) => {}
            other => panic!("mismatch {other:?}"),
        }
    }
}

#[test]
fn chained_fixups_plan_equals_opcode_plan() {
    let a = run(&case("base"), &std_slides()).unwrap();
    let b = run(&case("chained"), &std_slides()).unwrap();
    assert_eq!(fixup_map(&a), fixup_map(&b));
    assert_eq!(a.init_order, b.init_order);
    assert_eq!(a.entry_pc, b.entry_pc);
}

#[test]
fn weak_import_resolves_to_null_and_strong_does_not() {
    let p = run(&case("base"), &std_slides()).unwrap();
    let w = p
        .fixups
        .iter()
        .find(|f| matches!(&f.action, Action::Bind { symbol, .. } if symbol == "_tp_maybe"))
        .unwrap();
    assert!(matches!(
        w.action,
        Action::Bind {
            weak_import: true,
            resolved: false,
            value: 0,
            ..
        }
    ));

    let e = expect_err("strong_unresolved", &std_slides());
    assert_eq!(e.kind, ErrorKind::UnresolvedSymbol);
    assert_eq!(e.image, MAIN);
    assert_eq!(e.detail, "_tp_absent in /usr/lib/libtplan.dylib");
}

#[test]
fn absent_weak_dylib_is_allowed_and_its_weak_imports_are_null() {
    let p = run(&case("weak_dylib_absent"), &std_slides()).unwrap();
    assert_eq!(p.images.len(), 2);
    assert_eq!(p.images[0].deps[1].kind, "weak");
    assert_eq!(p.images[0].deps[1].image, None);
    let f = p
        .fixups
        .iter()
        .find(|f| matches!(&f.action, Action::Bind { symbol, .. } if symbol == "_ab_fn"))
        .unwrap();
    assert!(matches!(
        f.action,
        Action::Bind {
            from: None,
            resolved: false,
            value: 0,
            ..
        }
    ));
}

#[test]
fn missing_dylib_is_the_first_error() {
    let e = expect_err("missing_dylib", &std_slides());
    assert_eq!(e.kind, ErrorKind::MissingDylib);
    assert_eq!(e.image, MAIN);
    assert_eq!(e.detail, "/usr/lib/libabsent.dylib");
    // the same store without the library: no host fallback finds it
    let mut c = case("base");
    c.remove(LIB);
    let e = run(&c, &std_slides()).unwrap_err();
    assert_eq!((e.kind, e.detail.as_str()), (ErrorKind::MissingDylib, LIB));
}

#[test]
fn cycle_is_reported_unsupported_with_its_path() {
    let e = expect_err("cycle", &std_slides());
    assert_eq!(e.kind, ErrorKind::Unsupported(Unsupported::DependencyCycle));
    assert_eq!(e.status(), "unsupported");
    assert_eq!(e.detail, format!("{LIB} -> {CYC} -> {LIB}"));
}

#[test]
fn invalid_fixup_bounds() {
    let e = expect_err("bind_out_of_bounds", &std_slides());
    assert_eq!(
        e.kind,
        ErrorKind::FixupBounds {
            segment: 2,
            offset: 0x4000,
            why: "past end of segment"
        }
    );
    let e = expect_err("rebase_into_text", &std_slides());
    assert_eq!(
        e.kind,
        ErrorKind::FixupBounds {
            segment: 1,
            offset: 0x1000,
            why: "segment is not writable"
        }
    );
}

#[test]
fn unsupported_mechanisms_name_the_dependency() {
    let e = expect_err("rpath_dep", &std_slides());
    assert_eq!(
        e.kind,
        ErrorKind::Unsupported(Unsupported::RelativeDylibPath)
    );
    assert_eq!(e.detail, "@rpath/libtplan.dylib");
    let e = expect_err("flat_lookup", &std_slides());
    assert_eq!(e.kind, ErrorKind::Unsupported(Unsupported::FlatLookup));
    assert_eq!(e.detail, "_tp_add");
}

#[test]
fn slides_are_checked() {
    let c = case("base");
    let e = run(&c, &[(MAIN, 0x1000), (LIB, SLIDE_LIB)]).unwrap_err();
    assert!(matches!(e.kind, ErrorKind::Slide { .. }));
    // dylib at slide 0 would sit inside the executable's __PAGEZERO
    let e = run(&c, &[]).unwrap_err();
    assert_eq!((e.kind, e.image.as_str()), (ErrorKind::ImageOverlap, LIB));
    // dylib on top of the executable's __TEXT
    let e = run(&c, &[(LIB, 0x1_0000_0000)]).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ImageOverlap);
    // beyond the 47-bit user VA limit
    let e = run(&c, &[(LIB, (1 << 47) - 0x4000)]).unwrap_err();
    assert!(matches!(e.kind, ErrorKind::Slide { .. }));
}

#[test]
fn non_pie_executable_cannot_slide() {
    let mut c = case("base");
    let m = c.get_mut(MAIN).unwrap();
    let flags = u32::from_le_bytes(m[24..28].try_into().unwrap()) & !0x20_0000;
    m[24..28].copy_from_slice(&flags.to_le_bytes());
    let e = run(&c, &std_slides()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unsupported(Unsupported::NonPieSlide));
    assert!(run(&c, &[(LIB, SLIDE_LIB)]).is_ok());
}

#[test]
fn install_name_must_match_store_path() {
    let mut c = case("cycle");
    let other = c.remove(CYC).unwrap();
    c.insert(LIB.to_string(), other);
    let e = run(&c, &std_slides()).unwrap_err();
    assert_eq!((e.kind, e.detail.as_str()), (ErrorKind::IdMismatch, CYC));
}

#[test]
fn survey_lists_all_mechanisms() {
    assert_eq!(survey(&case("base")[MAIN]).unwrap(), vec![]);
    assert_eq!(
        survey(&case("rpath_dep")[MAIN]).unwrap(),
        vec![Unsupported::RelativeDylibPath]
    );
}

#[test]
fn truncation_and_byte_flips_never_panic() {
    let c = case("base");
    let m = &c[MAIN];
    for len in (0..m.len()).step_by(61) {
        let mut t = c.clone();
        t.get_mut(MAIN).unwrap().truncate(len);
        assert!(
            run(&t, &std_slides()).is_err(),
            "truncated to {len} planned"
        );
    }
    // flip bits in the header, load commands and the whole __LINKEDIT of both images
    for (path, ranges) in [
        (MAIN, [0..0x400, 0x8000..m.len()]),
        (LIB, [0..0x400, 0x8000..c[LIB].len()]),
    ] {
        for r in ranges {
            for i in r {
                for bit in [0x01u8, 0x80] {
                    let mut t = c.clone();
                    t.get_mut(path).unwrap()[i] ^= bit;
                    let _ = run(&t, &std_slides());
                }
            }
        }
    }
}
