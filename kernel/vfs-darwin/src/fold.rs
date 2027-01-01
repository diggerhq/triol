//! Case folding for the case-insensitive, case-preserving namespace.
//!
//! Two names are equal when their UTF-8 scalar values are equal after simple case folding of
//! the ranges below. Names are stored and listed as created (case-preserving). Invalid UTF-8
//! bytes compare exactly. Not modelled (documented divergence from APFS): Unicode
//! normalization insensitivity (NFC vs NFD) and folds outside these ranges.

/// Simple case fold of one scalar value: ASCII, Latin-1, Latin Extended-A pairs, Greek and
/// Cyrillic capitals map to their lower-case form.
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

/// Decodes one UTF-8 scalar at the front of `s`: (value, bytes). Invalid or truncated
/// sequences yield the lead byte tagged above the Unicode range, so they only equal
/// themselves.
fn next(s: &[u8]) -> (u32, usize) {
    let b0 = s[0] as u32;
    let (len, init) = match s[0] {
        0x00..=0x7f => return (b0, 1),
        0xc2..=0xdf => (2, b0 & 0x1f),
        0xe0..=0xef => (3, b0 & 0x0f),
        0xf0..=0xf4 => (4, b0 & 0x07),
        _ => return (0x11_0000 + b0, 1),
    };
    if s.len() < len {
        return (0x11_0000 + b0, 1);
    }
    let mut v = init;
    for &b in &s[1..len] {
        if b & 0xc0 != 0x80 {
            return (0x11_0000 + b0, 1);
        }
        v = (v << 6) | (b as u32 & 0x3f);
    }
    (v, len)
}

/// True if `a` and `b` name the same entry on a case-insensitive volume.
pub fn eq_ci(a: &[u8], b: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (x, n) = next(&a[i..]);
        let (y, m) = next(&b[j..]);
        if fold(x) != fold(y) {
            return false;
        }
        i += n;
        j += m;
    }
    i == a.len() && j == b.len()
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
        // NFD vs NFC is not folded (documented divergence).
        assert!(!eq_ci("cafe\u{301}".as_bytes(), "café".as_bytes()));
        // Multiplication sign is not a letter.
        assert!(!eq_ci("×".as_bytes(), "÷".as_bytes()));
    }
}
