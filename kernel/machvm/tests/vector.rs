//! Pinned transcript of the ticket's positive case and negative control (vectors/v0.json).
//! Regenerate only with TIROL_WRITE_VECTOR=1 and say why in the PR.
mod common;
use common::*;
use std::fmt::Write;
use tirol_machvm::abi::*;
use tirol_machvm::{Access, Fault};

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

#[test]
fn transcript_matches_vector() {
    let mut w = world();
    let (a, b) = (w.map(1), w.map(2));
    let mut log = String::new();
    let mut step = |s: String| log.push_str(&format!("    {s},\n"));

    // Positive: a memory entry from A, mapped shared into B; writes cross both ways.
    let va = call!(w, allocate, a, 0, PAGE, VM_FLAGS_ANYWHERE).unwrap();
    let (h, size) = call!(w, make_memory_entry, a, PAGE, va, VM_PROT_DEFAULT).unwrap();
    step(format!(
        "{{\"op\": \"make_memory_entry\", \"size\": \"{size:#x}\"}}"
    ));
    let vb = call!(
        w,
        map_entry,
        b,
        0,
        PAGE,
        0,
        VM_FLAGS_ANYWHERE,
        Some(h),
        0,
        false,
        VM_PROT_DEFAULT,
        VM_PROT_DEFAULT,
        VM_INHERIT_SHARE
    )
    .unwrap();
    w.user_write(a, va, b"from A").unwrap();
    step(format!(
        "{{\"op\": \"B reads\", \"data\": \"{}\"}}",
        hex(&w.user_read(b, vb, 6).unwrap())
    ));
    w.user_write(b, vb + 8, b"from B").unwrap();
    step(format!(
        "{{\"op\": \"A reads\", \"data\": \"{}\"}}",
        hex(&w.user_read(a, va + 8, 6).unwrap())
    ));
    step(format!(
        "{{\"op\": \"region B\", \"basic_info_64\": \"{}\"}}",
        hex(&w.vm.region(b, vb).unwrap().basic_info_64())
    ));

    // vm_region tags for malloc regions.
    for t in [
        VM_MEMORY_MALLOC_TINY,
        VM_MEMORY_MALLOC_SMALL,
        VM_MEMORY_MALLOC_LARGE,
        VM_MEMORY_MALLOC_NANO,
    ] {
        let r = call!(w, allocate, a, 0, PAGE, VM_FLAGS_ANYWHERE | vm_make_tag(t)).unwrap();
        w.user_write(a, r, b"m").unwrap();
        let ext = w.vm.region(a, r).unwrap().extended_info();
        step(format!(
            "{{\"op\": \"region tag {t}\", \"extended_info\": \"{}\"}}",
            hex(&ext)
        ));
    }

    // Negative control: store through a read-only mapping.
    call!(w, protect, a, va, PAGE, false, VM_PROT_READ).unwrap();
    let f = w.user_write(a, va + 0x10, b"x").unwrap_err();
    let Fault::Exception {
        exception,
        code,
        subcode,
    } = f
    else {
        panic!()
    };
    step(format!(
        "{{\"op\": \"store to read-only\", \"exception\": {exception}, \"code\": {code}, \"subcode\": \"{:#x}\"}}",
        subcode - va
    ));
    let f = call!(w, fault, a, 0x10, Access::Read).unwrap();
    let Fault::Exception {
        exception, code, ..
    } = f
    else {
        panic!()
    };
    step(format!(
        "{{\"op\": \"load unmapped\", \"exception\": {exception}, \"code\": {code}}}"
    ));

    let json = format!(
        "{{\n  \"v\": 0,\n  \"note\": \"K02 host transcript (tests/vector.rs): shared memory entry, malloc region tags, EXC_BAD_ACCESS codes. subcode is relative to the mapping. Regenerate only with TIROL_WRITE_VECTOR=1 and say why in the PR.\",\n  \"steps\": [\n{}\n  ]\n}}\n",
        log.trim_end_matches(",\n")
    );
    let path = concat!(std::env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::write(path, &json).unwrap();
    }
    let want = std::fs::read_to_string(path)
        .expect("vectors/v0.json (run once with TIROL_WRITE_VECTOR=1)");
    assert_eq!(json, want, "transcript differs from vectors/v0.json");
}
