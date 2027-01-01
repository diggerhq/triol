//! Mach-O reader: a synthetic image parses as built, and no truncation or single-byte change of
//! it (or of a fat wrapper) panics; arch and magic errors map to the dyld-visible kinds.
use tirol_dyld_paths::macho::read_image;
use tirol_dyld_paths::{DepKind, FileKind, Version};

fn lc_str(out: &mut Vec<u8>, cmd: u32, head: &[u32], s: &str) {
    let fixed = 8 + 4 * (head.len() + 1);
    let size = (fixed + s.len() + 1 + 7) & !7;
    for w in [cmd, size as u32, fixed as u32].iter().chain(head) {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out.extend_from_slice(s.as_bytes());
    out.resize(out.len() + size - fixed - s.len(), 0);
}

fn dylib(out: &mut Vec<u8>, cmd: u32, name: &str, cur: u32, compat: u32) {
    lc_str(out, cmd, &[0, cur, compat], name);
}

fn image(cpu: u32, sub: u32, ftype: u32) -> Vec<u8> {
    let mut cmds = Vec::new();
    dylib(&mut cmds, 0xd, "@rpath/libA.dylib", 0x1_02_00, 0x1_00_00);
    dylib(&mut cmds, 0xc, "/usr/lib/libB.dylib", 0x2_00_00, 0x2_00_00);
    dylib(&mut cmds, 0x8000_0018, "@rpath/libW.dylib", 0, 0);
    dylib(
        &mut cmds,
        0x8000_001f,
        "@loader_path/libR.dylib",
        0,
        0x3_00_00,
    );
    lc_str(&mut cmds, 0x8000_001c, &[], "@loader_path/Frameworks");
    let mut b = Vec::new();
    for w in [0xfeed_facf, cpu, sub, ftype, 5, cmds.len() as u32, 0, 0] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.extend(cmds);
    b
}

fn fat(slices: &[Vec<u8>], archs: &[(u32, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&0xcafe_babeu32.to_be_bytes());
    b.extend_from_slice(&(slices.len() as u32).to_be_bytes());
    let mut off = 8 + 20 * slices.len() as u32;
    for (s, (cpu, sub)) in slices.iter().zip(archs) {
        for w in [*cpu, *sub, off, s.len() as u32, 3] {
            b.extend_from_slice(&w.to_be_bytes());
        }
        off += s.len() as u32;
    }
    for s in slices {
        b.extend_from_slice(s);
    }
    b
}

const ARM64: u32 = 0x0100_000c;

#[test]
fn parses_as_built() {
    let i = read_image(&image(ARM64, 0, 6));
    assert_eq!(i.kind, FileKind::Dylib);
    assert_eq!(i.install_name.as_deref(), Some("@rpath/libA.dylib"));
    assert_eq!(
        (i.current, i.compat),
        (Version::new(1, 2, 0), Version::new(1, 0, 0))
    );
    assert_eq!(i.rpaths, ["@loader_path/Frameworks"]);
    let deps: Vec<_> = i
        .deps
        .iter()
        .map(|d| (d.path.as_str(), d.kind, d.compat))
        .collect();
    assert_eq!(
        deps,
        [
            (
                "/usr/lib/libB.dylib",
                DepKind::Normal,
                Version::new(2, 0, 0)
            ),
            ("@rpath/libW.dylib", DepKind::Weak, Version::new(0, 0, 0)),
            (
                "@loader_path/libR.dylib",
                DepKind::Reexport,
                Version::new(3, 0, 0)
            ),
        ]
    );
    assert_eq!(read_image(&image(ARM64, 0, 8)).kind, FileKind::Bundle);
    assert_eq!(read_image(&image(ARM64, 0, 2)).kind, FileKind::Executable);
}

#[test]
fn arch_and_magic() {
    assert_eq!(read_image(&image(ARM64, 2, 6)).kind, FileKind::WrongArch); // arm64e
    assert_eq!(
        read_image(&image(0x0100_0007, 3, 6)).kind,
        FileKind::WrongArch
    ); // x86_64
    assert_eq!(read_image(b"#!/bin/sh\n").kind, FileKind::NotMachO);
    assert_eq!(read_image(b"").kind, FileKind::NotMachO);
    let good = image(ARM64, 0, 6);
    let both = fat(
        &[image(ARM64, 2, 6), good.clone()],
        &[(ARM64, 2), (ARM64, 0)],
    );
    assert_eq!(read_image(&both), read_image(&good));
    let only_e = fat(&[image(ARM64, 2, 6)], &[(ARM64, 2)]);
    assert_eq!(read_image(&only_e).kind, FileKind::WrongArch);
    // A dylib without LC_ID_DYLIB cannot be a dependency.
    let mut no_id = image(ARM64, 0, 6);
    no_id[32] = 0x99; // turn LC_ID_DYLIB into an unknown command
    assert_eq!(read_image(&no_id).kind, FileKind::Malformed);
}

#[test]
fn truncation_and_byte_flips_never_panic() {
    let thin = image(ARM64, 0, 6);
    let wrapped = fat(&[thin.clone()], &[(ARM64, 0)]);
    let mut seen_malformed = 0;
    for b in [&thin, &wrapped] {
        for n in 0..b.len() {
            if read_image(&b[..n]).kind == FileKind::Malformed {
                seen_malformed += 1;
            }
        }
        for at in 0..b.len() {
            for x in [0x01u8, 0x80, 0xff] {
                let mut m = b.clone();
                m[at] ^= x;
                let _ = read_image(&m);
            }
        }
    }
    assert!(
        seen_malformed > 100,
        "truncations should read as malformed ({seen_malformed})"
    );
}
