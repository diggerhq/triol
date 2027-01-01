//! Load A12's own fixtures (runtime/plan/fixtures/gen.py, a different author's generator)
//! to cover the fixup forms the C03 fixtures do not use: chained fixups, a bind addend and
//! an absent weak dylib. These images are mapped and fixed up but not executed.

mod common;

use common::*;
use std::path::PathBuf;
use tirol_link_plan::Request;
use tirol_linker::plan_and_load;
use tirol_memory::SliceMemory;

const MAIN: &str = "/bin/tplan";
const LIB: &str = "/usr/lib/libtplan.dylib";

fn path_of(name: &str) -> String {
    if name == "tplan" {
        MAIN.into()
    } else {
        format!("/usr/lib/{name}")
    }
}

fn load_a12(case: &str) -> (usize, usize) {
    let gen = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plan/fixtures/gen.py");
    let all = generate(gen, &format!("a12-fixtures-{case}"), path_of);
    let c = all
        .get(case)
        .unwrap_or_else(|| panic!("no A12 case {case}"));
    let st = store(c);
    let mut m = Machine::new();
    let mut space = m.space();
    let mut mem = SliceMemory::new(RAM_BASE, &mut m.ram).unwrap();
    let slides = [(MAIN, 0x8000), (LIB, 0x2_0000_0000)];
    let req = Request {
        main: MAIN,
        slides: &slides,
    };
    let p = plan_and_load(
        &st[..],
        &req,
        &mut space,
        &mut m.frames,
        &mut mem,
        &mut m.hw,
    )
    .unwrap_or_else(|e| panic!("{case}: {e:?}"));
    let cpu = Interp::new(&space, &mut mem);
    for &(_, addr, value) in &p.fixups {
        assert_eq!(cpu.read_u64(addr), Some(value), "{case} fixup at {addr:#x}");
    }
    let weak_zero = p.fixups.iter().filter(|f| f.2 == 0).count();
    (p.fixups.len(), weak_zero)
}

#[test]
fn a12_opcode_fixups_load() {
    let (n, _) = load_a12("base");
    assert_eq!(n, 9);
}

#[test]
fn a12_chained_fixups_load() {
    let (n, _) = load_a12("chained");
    assert!(n > 0);
}

#[test]
fn a12_absent_weak_dylib_binds_zero() {
    let (_, zero) = load_a12("weak_dylib_absent");
    assert!(zero >= 1);
}
