//! Canonical decomposition (NFD) of names, for normalization-insensitive lookup.
//!
//! APFS treats two spellings that differ only in Unicode normalization as one name (observed
//! on the reference Mac, F01 evidence), on case-sensitive and case-insensitive volumes alike,
//! while storing and listing the name as created. This module builds the comparison key: the
//! full canonical decomposition, with combining marks in canonical order. Tables come from
//! the build host's Unicode Character Database: build.rs runs tools/gen_nfd.py (Python
//! `unicodedata`) into OUT_DIR, so no Unicode data is committed.

mod nfd_table {
    include!(concat!(env!("OUT_DIR"), "/nfd_table.rs"));
}

pub use nfd_table::UNIDATA;
use nfd_table::{CCC, DECOMP_DATA, DECOMP_KEYS, DECOMP_OFFS};

/// Longest key: every byte of a NAME_MAX name decoding to a scalar of at most 4 code points.
pub const KEY_MAX: usize = 4 * tirol_vfs::consts::NAME_MAX;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = 21 * T_COUNT;
const S_COUNT: u32 = 19 * N_COUNT;

/// Decodes one UTF-8 scalar at the front of `s`: (value, bytes). Invalid or truncated
/// sequences yield the lead byte tagged above the Unicode range, so they only equal
/// themselves and never decompose.
pub fn next(s: &[u8]) -> (u32, usize) {
    let b0 = s[0] as u32;
    let (len, init, min) = match s[0] {
        0x00..=0x7f => return (b0, 1),
        0xc2..=0xdf => (2, b0 & 0x1f, 0x80),
        0xe0..=0xef => (3, b0 & 0x0f, 0x800),
        0xf0..=0xf4 => (4, b0 & 0x07, 0x1_0000),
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
    if v < min || v > 0x10_ffff || (0xd800..=0xdfff).contains(&v) {
        return (0x11_0000 + b0, 1);
    }
    (v, len)
}

fn ccc(c: u32) -> u8 {
    CCC.binary_search_by_key(&c, |e| e.0)
        .map_or(0, |i| CCC[i].1)
}

/// Appends the canonical decomposition of `c`; returns false if `out` is full.
fn push_decomposed(c: u32, out: &mut [u32], n: &mut usize) -> bool {
    let mut put = |v: u32| {
        if *n == out.len() {
            return false;
        }
        out[*n] = v;
        *n += 1;
        true
    };
    if (S_BASE..S_BASE + S_COUNT).contains(&c) {
        let s = c - S_BASE;
        let t = s % T_COUNT;
        if !put(L_BASE + s / N_COUNT) || !put(V_BASE + (s % N_COUNT) / T_COUNT) {
            return false;
        }
        return t == 0 || put(T_BASE + t);
    }
    match DECOMP_KEYS.binary_search(&c) {
        Ok(i) => DECOMP_DATA[DECOMP_OFFS[i] as usize..DECOMP_OFFS[i + 1] as usize]
            .iter()
            .all(|&d| put(d)),
        Err(_) => put(c),
    }
}

/// The comparison key of `name`: NFD, then `map` applied to each code point (identity or a
/// case fold). Returns its length, or None if it does not fit `out`.
pub fn key(name: &[u8], map: impl Fn(u32) -> u32, out: &mut [u32; KEY_MAX]) -> Option<usize> {
    let mut n = 0;
    let mut i = 0;
    while i < name.len() {
        let (c, len) = next(&name[i..]);
        if !push_decomposed(c, out, &mut n) {
            return None;
        }
        i += len;
    }
    // Canonical ordering: a stable sort of each run of non-starters by combining class.
    let mut j = 1;
    while j < n {
        let k = ccc(out[j]);
        if k != 0 {
            let mut m = j;
            while m > 0 && ccc(out[m - 1]) > k {
                out.swap(m - 1, m);
                m -= 1;
            }
        }
        j += 1;
    }
    for v in &mut out[..n] {
        *v = map(*v);
    }
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(s: &str) -> std::vec::Vec<u32> {
        let mut b = [0u32; KEY_MAX];
        let n = key(s.as_bytes(), |c| c, &mut b).unwrap();
        b[..n].to_vec()
    }

    #[test]
    fn decomposes_and_orders() {
        assert_eq!(k("é"), [0x65, 0x301]);
        assert_eq!(k("e\u{301}"), [0x65, 0x301]);
        // Dot below (220) sorts before dot above (230) whatever the input order.
        assert_eq!(k("q\u{307}\u{323}"), k("q\u{323}\u{307}"));
        assert_eq!(k("ṩ"), [0x73, 0x323, 0x307]);
        // Hangul: 한 = L V T.
        assert_eq!(k("한"), [0x1112, 0x1161, 0x11ab]);
        // Compatibility mappings are not applied: the ligature ﬁ stays.
        assert_eq!(k("ﬁ"), [0xfb01]);
        // Singleton: Ångström sign decomposes to A + ring.
        assert_eq!(k("\u{212b}"), [0x41, 0x30a]);
    }

    #[test]
    fn invalid_bytes_stay_distinct() {
        let mut b = [0u32; KEY_MAX];
        assert_eq!(key(b"\xc3", |c| c, &mut b), Some(1));
        assert_eq!(b[0], 0x11_00c3);
        // Overlong encoding of '/' is not '/'.
        assert_eq!(key(b"\xc0\xaf", |c| c, &mut b), Some(2));
        assert_ne!(b[0], 0x2f);
    }
}
