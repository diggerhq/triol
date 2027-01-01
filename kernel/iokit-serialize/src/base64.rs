//! Base64 for `<data>`: the standard alphabet with `=` padding and no line breaks on
//! output; on input, the reader behaviour of `OSUnserializeXML` (characters outside the
//! alphabet are skipped, `=` counts as a zero digit and trims the last group).

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encoded length of `n` bytes.
pub fn encoded_len(n: usize) -> Option<usize> {
    n.checked_add(2).map(|x| x / 3)?.checked_mul(4)
}

/// Encode `src` into `dst` (which must be `encoded_len` long).
pub fn encode(src: &[u8], dst: &mut [u8]) {
    for (c, o) in src.chunks(3).zip(dst.chunks_mut(4)) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let v = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for (i, slot) in o.iter_mut().enumerate() {
            *slot = if i <= c.len() {
                ALPHABET[(v >> (18 - 6 * i)) as usize & 63]
            } else {
                b'='
            };
        }
    }
}

fn digit(c: u8) -> Option<u32> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        b'=' => 0,
        _ => return None,
    } as u32)
}

/// Decode `src` into `dst`; returns the length, or `None` when `dst` is too small. Like
/// the kernel reader, the high bit of each input byte is ignored.
pub fn decode(src: &[u8], dst: &mut [u8]) -> Option<usize> {
    let (mut acc, mut cnt, mut eq, mut n) = (0u32, 0usize, 0usize, 0usize);
    for &c in src {
        let c = c & 0x7f;
        eq = if c == b'=' { eq + 1 } else { 0 };
        let Some(d) = digit(c) else { continue };
        acc = acc << 6 | d;
        cnt += 1;
        if cnt % 4 == 0 {
            let bytes = [(acc >> 16) as u8, (acc >> 8) as u8, acc as u8];
            let take = 3 - eq.min(2);
            dst.get_mut(n..n + take)?.copy_from_slice(&bytes[..take]);
            n += take;
        }
    }
    Some(n)
}
