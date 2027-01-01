//! Small images built byte by byte: apply semantics (all-or-nothing), named errors for
//! bad ordinals and opcodes, and no panics on truncated or bit-flipped input.
use tirol_dyld_fixups::{apply, decode, Action, ApplyError, BindClass, Ordinal};

const BASE: u64 = 0x1000;

fn seg(out: &mut Vec<u8>, name: &str, vm: u64, vmsize: u64, off: u64, size: u64, prot: u32) {
    out.extend_from_slice(&0x19u32.to_le_bytes());
    out.extend_from_slice(&72u32.to_le_bytes());
    let mut n = [0u8; 16];
    n[..name.len()].copy_from_slice(name.as_bytes());
    out.extend_from_slice(&n);
    for v in [vm, vmsize, off, size] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [prot, prot, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// __TEXT 0x1000 (file 0), __DATA 0x2000 (file 0x1000), __LINKEDIT 0x3000 (file 0x2000),
/// one dylib, classic rebase and bind streams.
fn image(rebase: &[u8], bind: &[u8]) -> Vec<u8> {
    let mut cmds = Vec::new();
    seg(&mut cmds, "__TEXT", 0x1000, 0x1000, 0, 0x1000, 5);
    seg(&mut cmds, "__DATA", 0x2000, 0x1000, 0x1000, 0x1000, 3);
    seg(&mut cmds, "__LINKEDIT", 0x3000, 0x1000, 0x2000, 0x100, 1);
    let name = b"/usr/lib/libfoo.dylib\0\0\0"; // 24 bytes
    cmds.extend_from_slice(&0xcu32.to_le_bytes());
    cmds.extend_from_slice(&(24 + name.len() as u32).to_le_bytes());
    cmds.extend_from_slice(&24u32.to_le_bytes());
    cmds.extend_from_slice(&[0; 12]);
    cmds.extend_from_slice(name);
    cmds.extend_from_slice(&0x8000_0022u32.to_le_bytes());
    cmds.extend_from_slice(&48u32.to_le_bytes());
    for (off, size) in [
        (0x2000, rebase.len()),
        (0x2080, bind.len()),
        (0, 0),
        (0, 0),
        (0, 0),
    ] {
        cmds.extend_from_slice(&(off as u32).to_le_bytes());
        cmds.extend_from_slice(&(size as u32).to_le_bytes());
    }
    let mut b = vec![0u8; 0x2100];
    for (i, v) in [
        0xfeed_facfu32,
        0x0100_000c,
        0,
        2,
        5,
        cmds.len() as u32,
        0,
        0,
    ]
    .iter()
    .enumerate()
    {
        b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    b[32..32 + cmds.len()].copy_from_slice(&cmds);
    // __DATA+0 holds an unslid pointer to __TEXT+0x10.
    b[0x1000..0x1008].copy_from_slice(&0x1010u64.to_le_bytes());
    b[0x2000..0x2000 + rebase.len()].copy_from_slice(rebase);
    b[0x2080..0x2080 + bind.len()].copy_from_slice(bind);
    b
}

const REBASE: &[u8] = &[0x11, 0x21, 0x00, 0x51, 0x00];
/// _foo from dylib 1 at __DATA+8; weak-import _bar, addend -4, at __DATA+0x10.
const BIND: &[u8] = &[
    0x11, 0x40, b'_', b'f', b'o', b'o', 0, 0x51, 0x71, 0x08, 0x90, //
    0x41, b'_', b'b', b'a', b'r', 0, 0x60, 0x7c, 0x90, 0x00,
];

/// The image laid out by vm offset from BASE, as apply expects.
fn mapped(file: &[u8]) -> Vec<u8> {
    let mut m = vec![0u8; 0x3000];
    m[..0x2000].copy_from_slice(&file[..0x2000]);
    m
}

fn word(m: &[u8], vm: u64) -> u64 {
    let o = (vm - BASE) as usize;
    u64::from_le_bytes(m[o..o + 8].try_into().unwrap())
}

#[test]
fn decodes_classic_streams() {
    let p = decode(&image(REBASE, BIND)).unwrap();
    assert_eq!(p.base, BASE);
    assert_eq!(p.imports.len(), 2);
    assert_eq!(p.imports[0].ordinal, Ordinal::Dylib(1));
    assert_eq!(p.imports[0].name, b"_foo");
    assert!(!p.imports[0].weak_import && p.imports[1].weak_import);
    assert_eq!(p.fixups.len(), 3);
    assert_eq!(
        p.fixups[0].action,
        Action::Rebase {
            target: 0x1010,
            high8: 0
        }
    );
    assert_eq!(p.fixups[2].vmaddr, 0x2010);
    assert_eq!(
        p.fixups[2].action,
        Action::Bind {
            import: 1,
            addend: -4,
            class: BindClass::Normal
        }
    );
}

#[test]
fn apply_slides_rebases_and_binds() {
    let p = decode(&image(REBASE, BIND)).unwrap();
    let mut m = mapped(&image(REBASE, BIND));
    apply(
        &p,
        &mut m,
        0x10_0000,
        &[Some(0x7000_0000), Some(0x8000_0000)],
    )
    .unwrap();
    assert_eq!(word(&m, 0x2000), 0x10_1010);
    assert_eq!(word(&m, 0x2008), 0x7000_0000);
    assert_eq!(word(&m, 0x2010), 0x8000_0000 - 4);
}

#[test]
fn missing_weak_import_binds_zero() {
    let p = decode(&image(REBASE, BIND)).unwrap();
    let mut m = mapped(&image(REBASE, BIND));
    apply(&p, &mut m, 0, &[Some(0x7000_0000), None]).unwrap();
    assert_eq!(word(&m, 0x2010), 0);
}

#[test]
fn unresolved_strong_import_writes_nothing() {
    let p = decode(&image(REBASE, BIND)).unwrap();
    let mut m = mapped(&image(REBASE, BIND));
    let before = m.clone();
    // The rebase comes first in the plan; it must not be applied either.
    assert_eq!(
        apply(&p, &mut m, 0x10_0000, &[None, Some(1)]),
        Err(ApplyError::Unresolved { import: 0 })
    );
    assert_eq!(m, before);
    assert_eq!(
        apply(&p, &mut m, 0, &[Some(1)]),
        Err(ApplyError::Resolved {
            expected: 2,
            got: 1
        })
    );
    let mut short = vec![0u8; 0x1008];
    assert_eq!(
        apply(&p, &mut short, 0, &[Some(1), Some(2)]),
        Err(ApplyError::Location { vmaddr: 0x2008 })
    );
    assert!(short.iter().all(|&b| b == 0));
}

#[test]
fn ordinal_past_dylibs_is_named() {
    let mut bind = BIND.to_vec();
    bind[0] = 0x12; // dylib 2; only 1 exists
    assert_eq!(
        decode(&image(REBASE, &bind)).unwrap_err().name(),
        "ordinal_out_of_range"
    );
}

#[test]
fn threaded_bind_is_refused() {
    let bind = [0xd0, 0x00];
    assert_eq!(
        decode(&image(REBASE, &bind)).unwrap_err().name(),
        "bad_opcode"
    );
}

#[test]
fn huge_repeat_is_refused_before_allocating() {
    // DO_REBASE_ULEB_TIMES 2^40 from __DATA+0.
    let rebase = [
        0x11, 0x21, 0x00, 0x62, 0x80, 0x80, 0x80, 0x80, 0x80, 0x20, 0x00,
    ];
    assert_eq!(
        decode(&image(&rebase, BIND)).unwrap_err().name(),
        "too_many"
    );
}

#[test]
fn rebase_in_read_only_segment_is_refused() {
    let rebase = [0x11, 0x20, 0x00, 0x51, 0x00]; // segment 0 = __TEXT
    assert_eq!(
        decode(&image(&rebase, BIND)).unwrap_err().name(),
        "fixup_location"
    );
}

#[test]
fn header_errors_are_named() {
    let good = image(REBASE, BIND);
    let mut b = good.clone();
    b[0] = 0xce;
    assert_eq!(decode(&b).unwrap_err().name(), "bad_magic");
    let mut b = good.clone();
    b[8] = 2; // CPU_SUBTYPE_ARM64E
    assert_eq!(decode(&b).unwrap_err().name(), "unsupported_cpu");
    assert_eq!(decode(&good[..20]).unwrap_err().name(), "truncated");
}

#[test]
fn truncations_and_byte_flips_never_panic() {
    let good = image(REBASE, BIND);
    for n in 0..good.len() {
        let _ = decode(&good[..n]);
    }
    let hot = (0..0x200).chain(0x1000..0x1010).chain(0x2000..0x20a0);
    for i in hot {
        for x in [0x01, 0x80, 0xff] {
            let mut b = good.clone();
            b[i] ^= x;
            if let Ok(p) = decode(&b) {
                let mut m = vec![0u8; 0x3000];
                let _ = apply(&p, &mut m, 0x4000, &vec![Some(0x1000); p.imports.len()]);
            }
        }
    }
}
