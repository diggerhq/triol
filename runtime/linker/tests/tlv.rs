//! A12-1-1 host load only. No initializer or guest code is executed.
mod common;

use common::*;
use std::{collections::BTreeMap, path::PathBuf, sync::OnceLock};
use tirol_link_plan::{plan, Request, TlvTemplate};
use tirol_linker::{load_c05, plan_and_load, LoadError, TlvV0};
use tirol_memory::SliceMemory;

const SLIDE: u64 = 0x2_0000_0000;
const PROVIDER: u64 = 0x3_0000_0000;
const REQ: Request = Request {
    main: "/bin/tplan",
    slides: &[
        ("/usr/lib/libtplan.dylib", SLIDE),
        ("/usr/lib/libSystem.B.dylib", PROVIDER),
    ],
};

fn fixture(name: &str) -> &'static Case {
    static ALL: OnceLock<BTreeMap<String, Case>> = OnceLock::new();
    &ALL.get_or_init(|| {
        generate(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/tlv.py"),
            "tlv-tests",
            |file| {
                if file == "tplan" {
                    REQ.main.into()
                } else {
                    format!("/usr/lib/{file}")
                }
            },
        )
    })[name]
}

#[test]
fn dylib_handoff_and_bound_template() {
    for case in ["opcodes", "chained"] {
        let st = store(fixture(case));
        let mut m = Machine::new();
        let mut space = m.space();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let plan = plan(&st[..], &REQ).unwrap();
        let p = load_c05(
            &plan,
            &st[..],
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
        )
        .unwrap();
        assert!(p.images[0].tlv_v0.is_none() && p.images[2].tlv_v0.is_none());
        let thunk = p
            .lookup(&st[..], "/usr/lib/libSystem.B.dylib", "__tlv_bootstrap")
            .unwrap();
        assert_eq!(thunk, PROVIDER + bootstrap_offset());
        let desc = SLIDE + 0x4200;
        let va = SLIDE + 0x4280;
        assert_eq!(
            p.images[1].tlv_v0,
            Some(TlvV0 {
                descriptors: desc,
                count: 2,
                template: TlvTemplate {
                    va,
                    init_size: 16,
                    total_size: 48,
                    align_log2: 4
                }
            })
        );
        let cpu = Interp::new(&space, &mut mem);
        for (addr, offset) in [(desc, 8), (desc + 24, 32)] {
            assert_eq!(cpu.read_u64(addr), Some(thunk));
            assert!(p.fixups.contains(&(1, addr, thunk)));
            assert_eq!(cpu.read_u64(addr + 8), Some(0));
            assert_eq!(cpu.read_u64(addr + 16), Some(offset));
        }
        assert_eq!(cpu.read_u64(va), Some(SLIDE + 0x1000));
        assert_eq!(cpu.read_u64(va + 8), Some(12345));
        for offset in (16..48).step_by(8) {
            assert_eq!(cpu.read_u64(va + offset), Some(0));
        }
    }
}

#[test]
fn dropped_thunk_bind_fails_before_mapping() {
    let st = store(fixture("opcodes"));
    let mut p = plan(&st[..], &REQ).unwrap();
    p.fixups.retain(|f| f.addr != SLIDE + 0x4218);
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let err = load_c05(&p, &st[..], &mut space, &mut m.frames, &mut mem, &mut m.hw).unwrap_err();
    assert!(matches!(
        err,
        LoadError::Image {
            why: "TLV plan differs from store",
            ..
        }
    ));
    assert!(m.hw.0.is_empty());
}

#[test]
fn typed_tlv_refusals() {
    for case in [
        "escaped",
        "tlv_variable_pointers",
        "tlv_init_functions",
        "tlv_alignment",
        "tlv_export",
    ] {
        let st = store(fixture(case));
        let mut m = Machine::new();
        let mut space = m.space();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let err = plan_and_load(
            &st[..],
            &REQ,
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
        )
        .unwrap_err();
        assert!(matches!(err, LoadError::Plan(_)));
        if case == "escaped" {
            assert!(matches!(
                err,
                LoadError::Plan(tirol_link_plan::PlanError {
                    kind: tirol_link_plan::ErrorKind::Malformed(tirol_link_plan::Malformed {
                        what: "section outside its segment",
                        ..
                    }),
                    ..
                })
            ));
        } else {
            assert_eq!(
                (err.status(), err.reason()),
                ("unsupported", case),
                "{err:?}"
            );
        }
        assert!(m.hw.0.is_empty());
    }
}

#[test]
#[ignore = "needs A03 jq, see README"]
fn jq_host_load() {
    let jq = std::fs::read(std::env::var("JQ").unwrap()).unwrap();
    let lib = &fixture("opcodes")
        .iter()
        .find(|(p, _)| p.ends_with("/libSystem.B.dylib"))
        .unwrap()
        .1;
    let path = "/usr/lib/libSystem.B.dylib";
    let st = [("/usr/bin/jq", jq.as_slice()), (path, lib.as_slice())];
    let req = Request {
        main: st[0].0,
        slides: &[(path, SLIDE)],
    };
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let p = plan_and_load(
        &st[..],
        &req,
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    )
    .unwrap();
    let rec = p.images[0].tlv_v0.as_ref().unwrap();
    assert_eq!(
        (rec.count, rec.template.init_size, rec.template.total_size),
        (1, 0, 4)
    );
    assert_eq!(
        Interp::new(&space, &mut mem).read_u64(rec.descriptors),
        Some(SLIDE + bootstrap_offset())
    );
}

fn bootstrap_offset() -> u64 {
    let nm = std::process::Command::new("llvm-nm")
        .args([
            "--defined-only",
            "target/tlv-tests/opcodes/libSystem.B.dylib",
        ])
        .output()
        .unwrap();
    assert!(nm.status.success());
    let symbols = String::from_utf8(nm.stdout).unwrap();
    let line = symbols
        .lines()
        .find(|s| s.ends_with(" T __tlv_bootstrap"))
        .unwrap();
    u64::from_str_radix(line.split_whitespace().next().unwrap(), 16).unwrap()
}

#[test]
fn imported_descriptor_is_bound_and_rechecked() {
    use tirol_linker::{load_c05_profile, LinkProfile};
    for case in ["import-opcodes", "import-chained"] {
        let st = store(fixture(case));
        for delta in [0, 0x1234_4000] {
            let vars = 0x4_0000_0000 + delta;
            let req = Request {
                main: REQ.main,
                slides: &[
                    (REQ.slides[0].0, SLIDE + delta),
                    REQ.slides[1],
                    ("/usr/lib/libvars.dylib", vars),
                ],
            };
            let plan = LinkProfile::Aliases.plan(&st[..], &req).unwrap();
            let mut m = Machine::new();
            let mut space = m.space();
            let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
            let slot = SLIDE + delta + 0x4000;
            let mut forged = plan.clone();
            forged.fixups.retain(|f| f.addr != slot);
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
            let p = load_c05_profile(
                LinkProfile::Aliases,
                &plan,
                &st[..],
                &mut space,
                &mut m.frames,
                &mut mem,
                &mut m.hw,
            )
            .unwrap();
            assert!(p.images[1].tlv_v0.is_none());
            let desc = p.images[2].tlv_v0.as_ref().unwrap().descriptors;
            assert_eq!(desc, vars + 0x4200);
            let cpu = Interp::new(&space, &mut mem);
            assert_eq!(cpu.read_u64(slot), Some(desc));
            assert_eq!(cpu.read_u64(desc), Some(PROVIDER + bootstrap_offset()));
        }
    }
}

#[test]
fn weak_local_pointer_maps_to_its_own_descriptor() {
    use tirol_linker::{load_c05_profile, LinkProfile};
    let st = store(fixture("weak-local"));
    for delta in [0, 0x1234_4000] {
        let req = Request {
            main: REQ.main,
            slides: &[(REQ.slides[0].0, SLIDE + delta), REQ.slides[1]],
        };
        let plan = LinkProfile::Aliases.plan(&st[..], &req).unwrap();
        let mut m = Machine::new();
        let mut space = m.space();
        let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
        let p = load_c05_profile(
            LinkProfile::Aliases,
            &plan,
            &st[..],
            &mut space,
            &mut m.frames,
            &mut mem,
            &mut m.hw,
        )
        .unwrap();
        let rec = p.images[1].tlv_v0.as_ref().unwrap();
        assert_eq!(
            (rec.count, rec.template.init_size, rec.template.total_size),
            (1, 0, 16)
        );
        let desc = rec.descriptors;
        let cpu = Interp::new(&space, &mut mem);
        assert_eq!(cpu.read_u64(desc), Some(PROVIDER + bootstrap_offset()));
        assert_eq!(cpu.read_u64(desc + 24), Some(desc));
        assert_eq!(cpu.read_u64(rec.template.va), Some(0));
    }
}
