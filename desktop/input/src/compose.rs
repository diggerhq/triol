//! Dead-key composition: spacing accent + base letter -> precomposed letter. Original table of
//! the Latin letters the shipped layouts' dead keys reach (Unicode canonical compositions).

const GRAVE: &[(u8, u32)] = &[
    (b'a', 0xe0),
    (b'e', 0xe8),
    (b'i', 0xec),
    (b'o', 0xf2),
    (b'u', 0xf9),
    (b'A', 0xc0),
    (b'E', 0xc8),
    (b'I', 0xcc),
    (b'O', 0xd2),
    (b'U', 0xd9),
];
const ACUTE: &[(u8, u32)] = &[
    (b'a', 0xe1),
    (b'e', 0xe9),
    (b'i', 0xed),
    (b'o', 0xf3),
    (b'u', 0xfa),
    (b'y', 0xfd),
    (b'A', 0xc1),
    (b'E', 0xc9),
    (b'I', 0xcd),
    (b'O', 0xd3),
    (b'U', 0xda),
    (b'Y', 0xdd),
    (b'c', 0x107),
    (b'C', 0x106),
    (b'n', 0x144),
    (b'N', 0x143),
    (b's', 0x15b),
    (b'S', 0x15a),
    (b'z', 0x17a),
    (b'Z', 0x179),
];
const CIRCUMFLEX: &[(u8, u32)] = &[
    (b'a', 0xe2),
    (b'e', 0xea),
    (b'i', 0xee),
    (b'o', 0xf4),
    (b'u', 0xfb),
    (b'A', 0xc2),
    (b'E', 0xca),
    (b'I', 0xce),
    (b'O', 0xd4),
    (b'U', 0xdb),
];
const TILDE: &[(u8, u32)] = &[
    (b'a', 0xe3),
    (b'n', 0xf1),
    (b'o', 0xf5),
    (b'A', 0xc3),
    (b'N', 0xd1),
    (b'O', 0xd5),
];
const DIAERESIS: &[(u8, u32)] = &[
    (b'a', 0xe4),
    (b'e', 0xeb),
    (b'i', 0xef),
    (b'o', 0xf6),
    (b'u', 0xfc),
    (b'y', 0xff),
    (b'A', 0xc4),
    (b'E', 0xcb),
    (b'I', 0xcf),
    (b'O', 0xd6),
    (b'U', 0xdc),
    (b'Y', 0x178),
];
const CEDILLA: &[(u8, u32)] = &[(b'c', 0xe7), (b'C', 0xc7)];
const RING: &[(u8, u32)] = &[(b'a', 0xe5), (b'A', 0xc5), (b'u', 0x16f), (b'U', 0x16e)];
const CARON: &[(u8, u32)] = &[
    (b'c', 0x10d),
    (b'C', 0x10c),
    (b's', 0x161),
    (b'S', 0x160),
    (b'z', 0x17e),
    (b'Z', 0x17d),
    (b'e', 0x11b),
    (b'E', 0x11a),
    (b'r', 0x159),
    (b'R', 0x158),
];

fn table(accent: u32) -> &'static [(u8, u32)] {
    match accent {
        0x60 => GRAVE,
        0xb4 => ACUTE,
        0x5e => CIRCUMFLEX,
        0x7e => TILDE,
        0xa8 => DIAERESIS,
        0xb8 => CEDILLA,
        0x2da => RING,
        0x2c7 => CARON,
        _ => &[],
    }
}

/// The precomposed letter for `accent` (a spacing accent) + `base`, if there is one.
pub fn compose(accent: u32, base: u32) -> Option<u32> {
    let b = u8::try_from(base).ok()?;
    table(accent).iter().find(|(x, _)| *x == b).map(|(_, r)| *r)
}

#[cfg(test)]
mod tests {
    #[test]
    fn examples() {
        assert_eq!(super::compose(0xb4, 'e' as u32), Some(0xe9));
        assert_eq!(super::compose(0x5e, 'O' as u32), Some(0xd4));
        assert_eq!(super::compose(0xb4, 'x' as u32), None);
    }
}
