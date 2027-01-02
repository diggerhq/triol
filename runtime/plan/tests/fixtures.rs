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

// ---------------------------------------------------------------- F08-1

/// Offset of the last LC_SEGMENT_64 (the extra one gen.py appends) and its section.
fn last_segment_cmd(m: &[u8]) -> usize {
    let ncmds = u32::from_le_bytes(m[16..20].try_into().unwrap());
    let (mut p, mut last) = (32usize, 0);
    for _ in 0..ncmds {
        let cmd = u32::from_le_bytes(m[p..p + 4].try_into().unwrap());
        if cmd == 0x19 {
            last = p;
        }
        p += u32::from_le_bytes(m[p + 4..p + 8].try_into().unwrap()) as usize;
    }
    last
}

fn malformed_at(e: &PlanError) -> (&'static str, u64) {
    match e.kind {
        ErrorKind::Malformed(m) => (m.what, m.at),
        ref k => panic!("not malformed: {k:?}"),
    }
}

#[test]
fn file_only_segment_is_planned_but_never_mapped() {
    let p = run(&case("file_only_segment"), &std_slides()).unwrap();
    let b = run(&case("base"), &std_slides()).unwrap();
    assert_eq!(fixup_map(&p), fixup_map(&b));
    assert_eq!((p.entry_pc, &p.init_order), (b.entry_pc, &b.init_order));
    let d = p.images[0].segments.last().unwrap();
    assert_eq!(
        (d.name.as_str(), d.vmsize, d.filesize, d.initprot, d.maxprot),
        ("__DWARF", 0, 0x100, 0, 0)
    );
    // same vmaddr as __LINKEDIT, whose VA range its section addresses run into
    assert_eq!(d.va, p.images[0].segments[3].va);
    assert!(survey(&case("file_only_segment")[MAIN]).unwrap().is_empty());
}

#[test]
fn file_only_segment_negatives_are_malformed_segment_bounds() {
    let seg = last_segment_cmd(&case("file_only_segment")[MAIN]) as u64;
    for name in ["file_only_past_eof", "vmsize0_mapped"] {
        let e = expect_err(name, &std_slides());
        assert_eq!(malformed_at(&e), ("segment bounds", seg), "{name}");
    }
    // each access bit on its own also makes a vmsize-0 segment with file bytes invalid
    for (field, bit) in [(56usize, 1u32), (56, 2), (56, 4), (60, 1)] {
        let mut c = case("file_only_segment");
        let m = c.get_mut(MAIN).unwrap();
        let at = seg as usize + field;
        let v = u32::from_le_bytes(m[at..at + 4].try_into().unwrap()) | bit;
        m[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let e = run(&c, &std_slides()).unwrap_err();
        assert_eq!(
            malformed_at(&e),
            ("segment bounds", seg),
            "field {field} bit {bit}"
        );
    }
}

#[test]
fn file_only_sections_are_checked_against_the_file() {
    let base = case("file_only_segment");
    let seg = last_segment_cmd(&base[MAIN]);
    let sect = seg + 72;
    // section bytes starting one byte before the segment's file range
    let mut c = base.clone();
    let m = c.get_mut(MAIN).unwrap();
    let off = u32::from_le_bytes(m[sect + 48..sect + 52].try_into().unwrap()) - 1;
    m[sect + 48..sect + 52].copy_from_slice(&off.to_le_bytes());
    let e = run(&c, &std_slides()).unwrap_err();
    assert_eq!(
        malformed_at(&e),
        ("section in file-only segment", sect as u64)
    );
    // a section type other than S_REGULAR (here __mod_init_func) cannot live there
    let mut c = base.clone();
    let m = c.get_mut(MAIN).unwrap();
    m[sect + 64] = 0x9;
    let e = run(&c, &std_slides()).unwrap_err();
    assert_eq!(
        malformed_at(&e),
        ("section in file-only segment", sect as u64)
    );
}

#[test]
fn flat_namespace_binds_search_images_in_load_order() {
    let p = run(&case("flat_namespace"), &std_slides()).unwrap();
    let mut binds = 0;
    for f in &p.fixups {
        if let Action::Bind {
            symbol,
            from,
            flat,
            value,
            resolved,
            ..
        } = &f.action
        {
            binds += 1;
            assert!(*flat, "{symbol}");
            let want = match symbol.as_str() {
                // ordinal 1 names libtplan; the executable comes first in load order
                "_main" => (Some(0), true, 0x1_0000_8000 + 0x1000),
                // exported by both; the executable wins (a two-level plan picks the dylib)
                "_tp_add" => (Some(0), true, 0x1_0000_8000 + 0x1010),
                "_tp_sub" => (Some(1), true, SLIDE_LIB + 0x1010),
                "_tp_value" => (Some(1), true, SLIDE_LIB + 0x4108),
                "_tp_maybe" => (None, false, 0),
                s => panic!("unexpected bind {s}"),
            };
            assert_eq!((*from, *resolved, *value), want, "{symbol}");
        }
    }
    assert_eq!(binds, 5);
    // the dylib keeps MH_TWOLEVEL and the two-level plans are unchanged
    let b = run(&case("base"), &std_slides()).unwrap();
    assert!(b
        .fixups
        .iter()
        .all(|f| !matches!(f.action, Action::Bind { flat: true, .. })));
    assert!(survey(&case("flat_namespace")[MAIN]).unwrap().is_empty());
}

#[test]
fn flat_namespace_negatives() {
    let e = expect_err("flat_unresolved", &std_slides());
    assert_eq!(
        (e.kind, e.detail.as_str()),
        (ErrorKind::UnresolvedSymbol, "_tp_absent in flat namespace")
    );
    let e = expect_err("flat_weak_lookup", &std_slides());
    assert_eq!(e.kind, ErrorKind::Unsupported(Unsupported::WeakLookup));
    // an ordinal past the dependency list is still refused in a flat image
    let mut c = case("flat_namespace");
    let m = c.get_mut(MAIN).unwrap();
    // first bind: SET_TYPE, SET_SEGMENT_AND_OFFSET 2 + uleb 0, SET_DYLIB_ORDINAL_IMM 1 -> 5
    let i = m.windows(2).position(|w| w == [0x51, 0x70 | 2]).unwrap() + 3;
    assert_eq!(m[i], 0x11);
    m[i] = 0x15;
    let e = expect_err_case(&c);
    assert_eq!(e.kind, ErrorKind::BadOrdinal(5));
}

fn expect_err_case(c: &Case) -> PlanError {
    run(c, &std_slides()).unwrap_err()
}

// ---------------------------------------------------------------- A12-1

use tirol_link_plan::{PlannedTlv, TlvDescriptor, TlvRange, TlvTemplate, TlvThunk};

fn want_tlv() -> PlannedTlv {
    let d = 0x1_0000_0000 + SLIDE_MAIN + 0x4000; // main __DATA
    let range = |section: &str, va: u64, size: u64| TlvRange {
        section: section.to_string(),
        va,
        size,
    };
    let desc = |addr: u64, offset: u64| TlvDescriptor {
        addr,
        offset,
        thunk: TlvThunk {
            symbol: "__tlv_bootstrap".to_string(),
            from: 1,
            value: SLIDE_LIB + 0x1020,
        },
    };
    PlannedTlv {
        vars: vec![range("__DATA,__thread_vars", d + 0x200, 0x30)],
        data: vec![range("__DATA,__thread_data", d + 0x280, 0x10)],
        bss: vec![range("__DATA,__thread_bss", d + 0x290, 0x20)],
        template: Some(TlvTemplate {
            va: d + 0x280,
            init_size: 0x10,
            total_size: 0x30,
            align_log2: 4,
        }),
        descriptors: vec![desc(d + 0x200, 0x8), desc(d + 0x218, 0x20)],
    }
}

#[test]
fn tlv_record_with_opcodes_and_chained_fixups() {
    for name in ["tlv", "tlv_chained"] {
        let p = run(&case(name), &std_slides()).unwrap();
        assert_eq!(p.images[0].tlv.as_ref(), Some(&want_tlv()), "{name}");
        assert_eq!(p.images[1].tlv, None, "{name}: lib has no TLV");
        // the thunk binds are ordinary fixups too
        let binds = p
            .fixups
            .iter()
            .filter(
                |f| matches!(&f.action, Action::Bind { symbol, .. } if symbol == "__tlv_bootstrap"),
            )
            .count();
        assert_eq!(binds, 2, "{name}");
        // the flag is no longer refused
        assert_eq!(survey(&case(name)[MAIN]).unwrap(), vec![], "{name}");
    }
    // images without TLV carry none
    let p = run(&case("base"), &std_slides()).unwrap();
    assert!(p.images.iter().all(|i| i.tlv.is_none()));
}

#[test]
fn tlv_negatives() {
    let why = |name: &str| match expect_err(name, &std_slides()).kind {
        ErrorKind::Tlv { why } => why,
        k => panic!("{name}: {k:?}"),
    };
    assert_eq!(
        why("tlv_no_flag"),
        "descriptors without MH_HAS_TLV_DESCRIPTORS"
    );
    assert_eq!(why("tlv_wrong_thunk"), "thunk not bound to __tlv_bootstrap");
    assert_eq!(
        why("tlv_offset_past_template"),
        "descriptor offset past template"
    );
    assert_eq!(
        expect_err("tlv_init_funcs", &std_slides()).kind,
        ErrorKind::Unsupported(Unsupported::TlvInitFunctions)
    );
    assert_eq!(
        expect_err("tlv_no_bootstrap", &std_slides()).kind,
        ErrorKind::UnresolvedSymbol
    );
}

// Extend the original fixture's header padding without shifting any mapped bytes.
fn add_command(b: &mut [u8], cmd: u32, size: usize) -> usize {
    let word = |i| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let (n, used) = (word(16), word(20));
    let at = 32 + used as usize;
    assert!(at + size <= 0x1000);
    b[16..20].copy_from_slice(&(n + 1).to_le_bytes());
    b[20..24].copy_from_slice(&(used + size as u32).to_le_bytes());
    b[at..at + size].fill(0);
    b[at..at + 4].copy_from_slice(&cmd.to_le_bytes());
    b[at + 4..at + 8].copy_from_slice(&(size as u32).to_le_bytes());
    at
}

#[test]
fn inactive_encryption_info_is_checked() {
    use tirol_link_plan::macho::LC_ENCRYPTION_INFO_64 as CMD;
    let mut c = case("base");
    let b = c.get_mut(MAIN).unwrap();
    let len = b.len() as u32;
    let at = add_command(b, CMD, 24);
    for (off, n) in [(16384, 16384), (len, 0), (len - 1, 1)] {
        let b = c.get_mut(MAIN).unwrap();
        b[at + 8..at + 12].copy_from_slice(&off.to_le_bytes());
        b[at + 12..at + 16].copy_from_slice(&u32::to_le_bytes(n));
        run(&c, &std_slides()).unwrap();
    }
    for id in [1u32, u32::MAX] {
        let mut active = c.clone();
        active.get_mut(MAIN).unwrap()[at + 16..at + 20].copy_from_slice(&id.to_le_bytes());
        assert_eq!(
            run(&active, &std_slides()).unwrap_err().kind,
            ErrorKind::Unsupported(Unsupported::Encryption)
        );
    }
    for (offset, n, pad) in [(len, 1, 0), (len + 1, 0, 0), (u32::MAX, 2, 0), (0, 0, 1)] {
        let mut bad = c[MAIN].clone();
        for (field, v) in [(8, offset), (12, n), (20, pad)] {
            bad[at + field..at + field + 4].copy_from_slice(&v.to_le_bytes());
        }
        assert!(survey(&bad).is_err());
    }
    for size in [8, 16, 24, 32] {
        let mut bad = if size == 24 {
            c[MAIN].clone()
        } else {
            case("base")[MAIN].clone()
        };
        add_command(&mut bad, CMD, size);
        assert!(survey(&bad).is_err());
    }
}

#[test]
fn dependency_and_image_limits_are_independent() {
    use tirol_link_plan::macho::{parse, LC_LOAD_DYLIB};
    let mut c = case("base");
    // The first dependency is already present. Give each copy a distinct ID.
    let template = c[LIB].clone();
    struct Large<'a>(&'a Case);
    impl tirol_link_plan::Store for Large<'_> {
        fn get(&self, path: &str) -> Option<&[u8]> {
            self.0.get(path).map(Vec::as_slice)
        }
        fn large_store(&self) -> bool {
            true
        }
    }
    for i in 2..=160u64 {
        let path = format!("/usr/lib/lib{i:05}.dylib");
        assert_eq!(path.len(), LIB.len());
        let mut lib = template.clone();
        let id = lib
            .windows(LIB.len())
            .position(|w| w == LIB.as_bytes())
            .unwrap();
        lib[id..id + LIB.len()].copy_from_slice(path.as_bytes());
        c.insert(path.clone(), lib);
        // Preserve the 64-dependency limit. Spread further loads over two libraries.
        let parent = match i {
            ..=64 => MAIN,
            ..=128 => LIB,
            _ => "/usr/lib/lib00002.dylib",
        };
        let b = c.get_mut(parent).unwrap();
        let at = add_command(b, LC_LOAD_DYLIB, 48);
        b[at + 8..at + 12].copy_from_slice(&24u32.to_le_bytes());
        b[at + 24..at + 24 + path.len()].copy_from_slice(path.as_bytes());
        if i == 65 {
            let mut bad = c[MAIN].clone();
            let cmd = add_command(&mut bad, LC_LOAD_DYLIB, 48);
            bad[cmd..cmd + 48].copy_from_slice(&c[LIB][at..at + 48]);
            assert_eq!(parse(&bad).err().unwrap().what, "too many dependencies");
        }
        if ![36, 38, 63, 64, 71, 79, 80, 106, 127, 128, 129, 159, 160].contains(&i) {
            continue;
        }
        assert_eq!(parse(&c[MAIN]).unwrap().deps.len(), i.min(64) as usize);
        let slides: Vec<_> = c
            .keys()
            .enumerate()
            .map(|(j, p)| {
                (
                    p.as_str(),
                    if p == MAIN {
                        SLIDE_MAIN
                    } else {
                        SLIDE_LIB + (j as u64) * 0x100000
                    },
                )
            })
            .collect();
        let result = run(&c, &slides);
        if i >= 80 {
            let req = Request {
                main: MAIN,
                slides: &slides,
            };
            let store: Vec<_> = c.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
            for limited in [
                result,
                plan(&Large(&c), &req),
                tirol_link_plan::plan_with_aliases(store.as_slice(), &req),
            ] {
                assert_eq!(limited.unwrap_err().kind, ErrorKind::TooManyImages);
            }
            let host = tirol_link_plan::plan_host_aliases(&store, &req);
            let wide = tirol_link_plan::plan_with_aliases(&Large(&c), &req);
            assert_eq!(host, wide);
            if i == 160 {
                assert_eq!(wide.unwrap_err().kind, ErrorKind::TooManyImages);
            } else {
                assert_eq!(wide.unwrap().images.len(), i as usize + 1);
                if i == 159 {
                    let mut cyclic = c.clone();
                    let last = cyclic.get_mut(&path).unwrap();
                    let cmd = add_command(last, LC_LOAD_DYLIB, 48);
                    last[cmd..cmd + 48].copy_from_slice(&c[parent][at..at + 48]);
                    // An ordinary cycle back to the parent crosses word boundaries.
                    // It must fail until both members are constructor-free.
                    last[cmd + 24..cmd + 24 + parent.len()].copy_from_slice(parent.as_bytes());
                    assert_eq!(
                        tirol_link_plan::plan_with_aliases(&Large(&cyclic), &req)
                            .unwrap_err()
                            .kind,
                        ErrorKind::Unsupported(Unsupported::DependencyCycle)
                    );
                    for member in [parent, path.as_str()] {
                        let image = cyclic.get_mut(member).unwrap();
                        let name = b"__mod_init_func";
                        let section = image.windows(name.len()).position(|w| w == name).unwrap();
                        // Change section_64.flags to S_REGULAR, retaining the rebased data.
                        image[section + 64..section + 68].fill(0);
                    }
                    let allowed =
                        tirol_link_plan::plan_with_aliases(&Large(&cyclic), &req).unwrap();
                    assert_eq!(allowed.images.len(), 160);
                    cyclic.get_mut(&path).unwrap()[cmd + 24..cmd + 24 + path.len()]
                        .copy_from_slice(path.as_bytes());
                    let err =
                        tirol_link_plan::plan_with_aliases(&Large(&cyclic), &req).unwrap_err();
                    assert_eq!(
                        err.kind,
                        ErrorKind::Unsupported(Unsupported::DependencyCycle)
                    );
                }
            }
        } else {
            assert_eq!(result.unwrap().images.len(), i as usize + 1);
            if i == 79 {
                // The last loaded image has index 79. Its self-cycle must
                // still be rejected when the aliases profile computes reachability.
                let mut cyclic = c.clone();
                let last = cyclic.get_mut(&path).unwrap();
                let cmd = add_command(last, LC_LOAD_DYLIB, 48);
                last[cmd..cmd + 48].copy_from_slice(&c[LIB][at..at + 48]);
                let store: Vec<_> = cyclic
                    .iter()
                    .map(|(p, b)| (p.as_str(), b.as_slice()))
                    .collect();
                let err = tirol_link_plan::plan_with_aliases(
                    store.as_slice(),
                    &Request {
                        main: MAIN,
                        slides: &slides,
                    },
                )
                .unwrap_err();
                assert_eq!(
                    err.kind,
                    ErrorKind::Unsupported(Unsupported::DependencyCycle)
                );
                assert_eq!(err.image, path);
            }
        }
    }
}

#[test]
fn command_capacity_includes_non_dependency_commands() {
    use tirol_link_plan::macho::LC_UUID;
    let mut b = case("base").remove(MAIN).unwrap();
    let n = u32::from_le_bytes(b[16..20].try_into().unwrap());
    // Survey checks command framing, not C03's UUID singleton constraint.
    for _ in n..128 {
        add_command(&mut b, LC_UUID, 24);
    }
    assert!(survey(&b).unwrap().is_empty());
    add_command(&mut b, LC_UUID, 24);
    assert_eq!(survey(&b).unwrap_err().what, "too many load commands");
}

#[test]
fn sized_classic_bind_streams_require_complete_records() {
    let mut c = case("base");
    let opt = |c: &Case| {
        let store: Vec<_> = c.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        tirol_link_plan::plan_with_aliases(
            store.as_slice(),
            &Request {
                main: MAIN,
                slides: &std_slides(),
            },
        )
    };
    // An executable can end on a full pointer bind, never an empty stream.
    let mut executable = case("base");
    let b = &executable[MAIN];
    let read = |i| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let mut info = 32;
    while read(info) != tirol_link_plan::macho::LC_DYLD_INFO_ONLY {
        info += read(info + 4) as usize;
    }
    let at = read(info + 16) as usize;
    let size = info + 20;
    let b = executable.get_mut(MAIN).unwrap();
    b[at..at + 8].copy_from_slice(&[0x51, 0x72, 0, 0x41, b'_', b'a', 0, 0x90]);
    for len in [0u32, 7, 8] {
        executable.get_mut(MAIN).unwrap()[size..size + 4].copy_from_slice(&len.to_le_bytes());
        assert!(run(&executable, &std_slides()).is_err());
        assert_eq!(opt(&executable).is_ok(), len == 8);
    }
    executable.get_mut(MAIN).unwrap()[at + 7] = 0x91;
    assert!(opt(&executable).is_err());
    let expected = run(&c, &std_slides()).unwrap();
    let lib = &c[LIB];
    let word = |i| u32::from_le_bytes(lib[i..i + 4].try_into().unwrap());
    let mut cmd = 32;
    while word(cmd) != tirol_link_plan::macho::LC_DYLD_INFO_ONLY {
        cmd += word(cmd + 4) as usize;
    }
    let original = word(cmd + 16) as usize;
    let end = lib.len() as u32;
    for off in [0, end] {
        let b = c.get_mut(LIB).unwrap();
        b[cmd + 16..cmd + 20].copy_from_slice(&off.to_le_bytes());
        b[cmd + 20..cmd + 24].fill(0);
        assert!(run(&c, &std_slides()).is_err());
        assert_eq!(opt(&c).unwrap(), expected);
    }
    c.get_mut(LIB).unwrap()[cmd + 16..cmd + 20].copy_from_slice(&(end + 1).to_le_bytes());
    assert!(matches!(opt(&c).unwrap_err().kind, ErrorKind::Malformed(_)));
    let b = c.get_mut(LIB).unwrap();
    b[cmd + 16..cmd + 20].copy_from_slice(&(original as u32).to_le_bytes());
    b[cmd + 20..cmd + 24].copy_from_slice(&1u32.to_le_bytes());
    b[original] = 0x51;
    assert_eq!(opt(&c).unwrap_err().detail, "bind stream without DONE");
    // Exactly eight bytes: pointer, segment 1, optional "_a", DO_BIND.
    let b = c.get_mut(LIB).unwrap();
    b[cmd + 20..cmd + 24].copy_from_slice(&8u32.to_le_bytes());
    b[original..original + 8].copy_from_slice(&[0x51, 0x71, 0, 0x41, b'_', b'a', 0, 0x90]);
    assert_eq!(
        run(&c, &std_slides()).unwrap_err().detail,
        "bind stream without DONE"
    );
    assert!(opt(&c).unwrap().fixups.iter().any(|f| matches!(&f.action,
        Action::Bind {symbol,resolved:false,weak_import:true,..} if symbol=="_a")));
    for tail in [[0, 0x51], [0x80, 0x90], [0, 0x91]] {
        c.get_mut(LIB).unwrap()[original + 6..original + 8].copy_from_slice(&tail);
        assert!(opt(&c).is_err());
    }
}

#[test]
fn lookup_uses_the_same_scope_and_final_provider_as_binds() {
    use tirol_link_plan::{plan_with_aliases, plan_with_lookup};
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/lookup");
    std::fs::create_dir_all(&out).unwrap();
    let status = Command::new("python3").args(["-I", "-c", r#"
import runpy, sys
from pathlib import Path
g = runpy.run_path('fixtures/gen.py')
lib, exe, load = g['lib'], g['exe'], g['LC_LOAD_DYLIB']
reexport = 0x8000001f
out = Path(sys.argv[1])
(out/'main').write_bytes(exe(binds=[('got', 0, 1, '_alias', False, 0)]))
(out/'root').write_bytes(lib(deps=[(load, '/hidden'), (reexport, '/mid'), (reexport, '/last')],
    exports={'_alias':(8,(2,'_exit')), '_local':(0,0x1018)}))
(out/'hidden').write_bytes(lib(install='/hidden', exports={'_hidden':(0,0x1000), '_exit':(0,0x1000)}))
(out/'mid').write_bytes(lib(install='/mid', deps=[(reexport,'/leaf')], exports={}))
(out/'last').write_bytes(lib(install='/last', exports={'_exit':(0,0x1020), '__tlv_bootstrap':(0,0x1000)}))
(out/'leaf').write_bytes(lib(install='/leaf', deps=[(load,'/last')],
    binds=[('tlv',0,1,'__tlv_bootstrap',False,0)], tlv=dict(offsets=[0],data=bytes(4),bss=0),
    exports={'_exit':(0,0x1010), '_local':(0,0x1000), '_thread':(1,0x4200), '_abs':(2,3),
             '_overflow':(0,(1<<64)-1), '_high':(0,1<<47)}))
"#]).arg(&out).status().unwrap();
    assert!(status.success());
    let names = [MAIN, LIB, "/hidden", "/mid", "/last", "/leaf"];
    let bytes = ["main", "root", "hidden", "mid", "last", "leaf"]
        .map(|n| std::fs::read(out.join(n)).unwrap());
    let store: Vec<_> = names
        .into_iter()
        .zip(bytes.iter().map(Vec::as_slice))
        .collect();
    for stride in [SLIDE_LIB, SLIDE_LIB * 2] {
        let slides: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, &n)| (n, i as u64 * stride))
            .collect();
        let req = Request {
            main: MAIN,
            slides: &slides,
        };
        let expected = plan_with_aliases(store.as_slice(), &req).unwrap();
        let lookup =
            |image: &str, symbol: &str| plan_with_lookup(store.as_slice(), &req, image, symbol);
        let value = 5 * stride + 0x1010;
        assert!(expected.fixups.iter().any(|f|matches!(&f.action, Action::Bind{symbol,from:Some(5),value:v,..} if symbol=="_alias" && *v==value)));
        for (root, symbol, want) in [
            (LIB, "_exit", Some((5, value))),
            (LIB, "_alias", Some((5, value))),
            (LIB, "_local", Some((1, stride + 0x1018))),
            (LIB, "_hidden", None),
            ("/absent", "_exit", None),
            (LIB, "_missing", None),
        ] {
            let (p, answer) = lookup(root, symbol).unwrap();
            assert_eq!(p, expected);
            assert_eq!(answer, want);
        }
        for (symbol, reason) in [
            ("_abs", "export_flags"),
            ("_thread", "tlv_export"),
            ("_overflow", "bad_slide"),
            ("_high", "bad_slide"),
        ] {
            assert_eq!(lookup(LIB, symbol).unwrap_err().reason(), reason);
        }
        assert!(plan_with_lookup(&store[..5], &req, LIB, "_missing").is_err());
    }
}

#[test]
fn host_dylib_budgets_and_spacing() {
    const NEXT_LIB: &str = "/usr/lib/libother.dylib";
    use tirol_link_plan::macho::{parse, HOST_DYLIB_BYTES, LC_CODE_SIGNATURE, LC_LOAD_DYLIB};
    use tirol_link_plan::{plan_host_aliases, plan_with_aliases, survey_host_aliases};
    let c = case("base");
    let mut main = c[MAIN].clone();
    let mut next = c[LIB].clone();
    let id = next
        .windows(LIB.len())
        .position(|w| w == LIB.as_bytes())
        .unwrap();
    next[id..id + LIB.len()].copy_from_slice(NEXT_LIB.as_bytes());
    let at = add_command(&mut main, LC_LOAD_DYLIB, 48);
    main[at + 8..at + 12].copy_from_slice(&24u32.to_le_bytes());
    main[at + 24..at + 24 + NEXT_LIB.len()].copy_from_slice(NEXT_LIB.as_bytes());

    let mut lib = c[LIB].clone();
    let last = last_segment_cmd(&lib);
    let start = u64::from_le_bytes(lib[last + 24..last + 32].try_into().unwrap());
    lib[last + 32..last + 40].copy_from_slice(&(67_362_464u64 - start).to_le_bytes());
    lib.resize(67_215_008, 0);
    assert_eq!(
        survey_host_aliases(LIB, &lib).unwrap_err().detail,
        "image too large"
    );
    // A command selects the host budget. This fixture never enters the guest.
    add_command(&mut lib, LC_CODE_SIGNATURE, 16);
    assert_eq!(parse(&lib).unwrap_err().what, "image too large");
    let store = [(MAIN, &main[..]), (LIB, &lib[..]), (NEXT_LIB, &next[..])];
    let check = |distance, host| {
        let slides = [
            (MAIN, SLIDE_MAIN),
            (LIB, SLIDE_LIB),
            (NEXT_LIB, SLIDE_LIB + distance),
        ];
        let req = Request {
            main: MAIN,
            slides: &slides,
        };
        if host {
            plan_host_aliases(&store, &req)
        } else {
            plan_with_aliases(&store[..], &req)
        }
    };
    assert_eq!(
        check(0x4040000, false).unwrap_err().detail,
        "image too large"
    );
    for distance in [0x4000000, 0x403c000] {
        assert_eq!(
            check(distance, true).unwrap_err().kind,
            ErrorKind::ImageOverlap
        );
    }
    check(0x4040000, true).unwrap();
    check(0x8000000, true).unwrap();
    lib.resize(HOST_DYLIB_BYTES, 0);
    survey_host_aliases(LIB, &lib).unwrap();
    lib.push(0);
    assert_eq!(
        survey_host_aliases(LIB, &lib).unwrap_err().detail,
        "image too large"
    );
    lib.truncate(HOST_DYLIB_BYTES);
    lib[0] = 0;
    assert_eq!(
        survey_host_aliases(LIB, &lib).unwrap_err().detail,
        "not a thin 64-bit little-endian Mach-O"
    );
}

#[test]
fn host_survey_fixup_limit() {
    use tirol_link_plan::macho::{parse, LC_CODE_SIGNATURE, LC_SEGMENT_64};
    use tirol_link_plan::survey_host_aliases;
    let mut lib = case("base").remove(LIB).unwrap();
    let img = parse(&lib).unwrap();
    let segment = img.segments.len() as u8;
    let d = img.dyld_info.unwrap();
    let info = lib
        .windows(8)
        .position(|w| w == [0x22, 0, 0, 0x80, 48, 0, 0, 0])
        .unwrap();
    let at = add_command(&mut lib, LC_SEGMENT_64, 72);
    lib[at + 8..at + 14].copy_from_slice(b"__MORE");
    for (index, word) in [0x400000u64, 0x200000, 0x400000, 0x200000]
        .iter()
        .enumerate()
    {
        let p = at + 24 + index * 8;
        lib[p..p + 8].copy_from_slice(&word.to_le_bytes());
    }
    lib[at + 56] = 3;
    lib[at + 60] = 3;
    add_command(&mut lib, LC_CODE_SIGNATURE, 16);
    lib.resize(67_215_008, 0);
    // Rebase count encoded as ULEB. Keep any bind streams out of the count.
    lib[info + 16..info + 40].fill(0);
    let p = d.rebase.off as usize;
    lib[info + 12..info + 16].copy_from_slice(&7u32.to_le_bytes());
    for n in [219_309usize, 225_280, 225_281] {
        lib[p..p + 7].copy_from_slice(&[
            0x20 | segment,
            0,
            0x60,
            128 | (n as u8 & 127),
            128 | ((n >> 7) as u8 & 127),
            (n >> 14) as u8,
            0,
        ]);
        let result = survey_host_aliases(LIB, &lib);
        if n <= 225_280 {
            result.unwrap();
        } else {
            assert_eq!(result.unwrap_err().kind, ErrorKind::TooManyFixups);
        }
    }
}

#[test]
fn umbrella_and_clients_are_bounded_metadata_only() {
    use tirol_link_plan::macho::{LC_CODE_SIGNATURE, LC_SUB_CLIENT, LC_SUB_FRAMEWORK};
    use tirol_link_plan::{plan_host_aliases, plan_with_aliases, survey_host_aliases};
    let c = case("base");
    let mut lib = c[LIB].clone();
    let append = |b: &mut [u8], cmd, name: &str| {
        let at = add_command(b, cmd, (13 + name.len()).next_multiple_of(8));
        b[at + 8..at + 12].copy_from_slice(&12u32.to_le_bytes());
        b[at + 12..at + 12 + name.len()].copy_from_slice(name.as_bytes());
        at
    };
    let f = append(&mut lib, LC_SUB_FRAMEWORK, "WebKit");
    for name in ["WebCoreTestSupport", "WebKit2", "WebKitLegacy"] {
        append(&mut lib, LC_SUB_CLIENT, name);
    }
    assert!(survey_host_aliases(LIB, &lib)
        .unwrap()
        .contains(&Unsupported::LoadCommand(LC_SUB_FRAMEWORK)));
    add_command(&mut lib, LC_CODE_SIGNATURE, 16);
    let store = [(MAIN, &c[MAIN][..]), (LIB, &lib[..])];
    let req = Request {
        main: MAIN,
        slides: &std_slides(),
    };
    assert_eq!(
        plan_with_aliases(&store[..], &req).unwrap_err().kind,
        ErrorKind::Unsupported(Unsupported::LoadCommand(LC_SUB_FRAMEWORK))
    );
    let plan = plan_host_aliases(&store, &req).unwrap();
    assert_eq!(
        fixup_map(&plan),
        fixup_map(&run(&c, &std_slides()).unwrap())
    );
    assert!(plan.images[1].deps.is_empty());
    assert_eq!(survey_host_aliases(LIB, &lib).unwrap(), []);
    for (at, value) in [
        (f + 8, 8),
        (f + 8, 24),
        (f + 12, 0),
        (f + 12, 0xff),
        (f + 12, b'/'),
        (f + 23, 1),
    ] {
        let mut bad = lib.clone();
        bad[at] = value;
        assert!(survey_host_aliases(LIB, &bad).is_err());
    }
    let mut bad = lib.clone();
    bad[f + 12..f + 24].fill(b'x');
    assert!(survey_host_aliases(LIB, &bad).is_err());
    append(&mut lib, LC_SUB_FRAMEWORK, "Other");
    assert!(survey_host_aliases(LIB, &lib).is_err());
}
