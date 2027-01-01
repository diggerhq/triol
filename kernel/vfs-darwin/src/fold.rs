//! Name equality for lookup.
//!
//! On every volume two names are equal when their canonical decompositions (NFD, see
//! [`crate::nfd`]) are equal, so NFC and NFD spellings name one entry, as on APFS. On a
//! case-insensitive volume each code point of the decomposition is also simple-case-folded
//! over the ranges below. Names are stored and listed as created (case- and
//! normalization-preserving). Invalid UTF-8 bytes compare exactly. Not modelled (documented
//! divergence from APFS): folds outside these ranges.

use crate::nfd::{key, KEY_MAX};

/// Simple case fold of one scalar value: ASCII, Latin-1, Latin Extended-A pairs, Greek and
/// Cyrillic capitals map to their lower-case form. Applied after NFD, so accented capitals
/// arrive here as their base letter.
pub fn fold(c: u32) -> u32 {
    match c {
        0x41..=0x5a => c + 0x20,
        0xc0..=0xde if c != 0xd7 => c + 0x20,
        // Latin Extended-A: alternating capital/small pairs, except the irregular block
        // U+0138..U+0148 (pairs start odd) and U+0178..U+017E.
        0x100..=0x137 if c % 2 == 0 => c + 1,
        0x139..=0x148 if c % 2 == 1 => c + 1,
        0x14a..=0x177 if c % 2 == 0 => c + 1,
        0x178 => 0xff,
        0x179..=0x17e if c % 2 == 1 => c + 1,
        0x391..=0x3a9 if c != 0x3a2 => c + 0x20,
        0x400..=0x40f => c + 0x50,
        0x410..=0x42f => c + 0x20,
        _ => c,
    }
}

/// True if `a` and `b` name the same entry; `ci` selects the case-insensitive volume.
pub fn eq_name(a: &[u8], b: &[u8], ci: bool) -> bool {
    if a == b {
        return true;
    }
    if a.is_ascii() && b.is_ascii() || cfg!(feature = "no-nfd") {
        // `no-nfd` (negative control only) drops normalization: ASCII case folding alone.
        return ci && a.eq_ignore_ascii_case(b);
    }
    let map = |c: u32| if ci { fold(c) } else { c };
    let (mut x, mut y) = ([0u32; KEY_MAX], [0u32; KEY_MAX]);
    match (key(a, map, &mut x), key(b, map, &mut y)) {
        (Some(n), Some(m)) => x[..n] == y[..m],
        _ => false,
    }
}

/// True if `a` and `b` name the same entry on a case-insensitive volume.
pub fn eq_ci(a: &[u8], b: &[u8]) -> bool {
    eq_name(a, b, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds() {
        assert!(eq_ci(b"KEEP.TXT", b"keep.txt"));
        assert!(eq_ci("ÉTÉ".as_bytes(), "été".as_bytes()));
        assert!(eq_ci("ΑΒΓ".as_bytes(), "αβγ".as_bytes()));
        assert!(eq_ci("ДОМ".as_bytes(), "дом".as_bytes()));
        assert!(!eq_ci(b"a", b"b"));
        assert!(!eq_ci(b"a", b"aa"));
        assert!(!eq_ci(b"\xff", b"\xfe"));
        // NFD and NFC spellings are one name in both modes; case still matters when sensitive.
        assert!(eq_ci("cafe\u{301}".as_bytes(), "café".as_bytes()));
        assert!(eq_ci("CAFE\u{301}".as_bytes(), "café".as_bytes()));
        assert!(eq_name("cafe\u{301}".as_bytes(), "café".as_bytes(), false));
        assert!(!eq_name("CAFÉ".as_bytes(), "café".as_bytes(), false));
        assert!(eq_name(
            "한".as_bytes(),
            "\u{1112}\u{1161}\u{11ab}".as_bytes(),
            false
        ));
        // Greek capital alpha with tonos folds through its decomposition.
        assert!(eq_ci("\u{386}".as_bytes(), "ά".as_bytes()));
        // Multiplication sign is not a letter.
        assert!(!eq_ci("×".as_bytes(), "÷".as_bytes()));
    }
}
