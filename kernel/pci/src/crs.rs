//! Decode a host bridge `_CRS` resource template (ACPI 6.5 section 6.4):
//! Word, DWord and QWord Address Space descriptors give the bus number range
//! and the windows the bridge forwards (producer ranges). Other descriptors
//! are skipped by their length; anything that runs past the buffer or lacks
//! an End Tag is `CRS_MALFORMED`.

use crate::tables::{u16_at, u32_at, u64_at};

/// A range the host bridge forwards, in bus addresses; the CPU sees it at
/// `base + offset` (the descriptor's translation offset).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Range {
    pub base: u64,
    pub len: u64,
    pub offset: u64,
}

impl Range {
    pub fn end(&self) -> u64 {
        self.base + self.len - 1
    }
    pub fn cpu(&self, bus_addr: u64) -> u64 {
        bus_addr.wrapping_add(self.offset)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Resources {
    pub bus: Option<(u8, u8)>,
    /// Memory below 4 GiB (bus addresses).
    pub mem32: Option<Range>,
    /// Memory above 4 GiB.
    pub mem64: Option<Range>,
    pub io: Option<Range>,
    /// Producer ranges beyond the first of each kind, counted, not used.
    pub extra: usize,
}

pub fn decode(b: &[u8]) -> Option<Resources> {
    let mut r = Resources::default();
    let mut i = 0;
    while i < b.len() {
        let tag = b[i];
        if tag & 0x80 == 0 {
            let len = (tag & 7) as usize;
            if (tag >> 3) & 0xf == 0xf {
                return Some(r); // End Tag
            }
            i = i.checked_add(1 + len)?;
            continue;
        }
        if i + 3 > b.len() {
            return None;
        }
        let len = u16_at(b, i + 1) as usize;
        let body = b.get(i + 3..i + 3 + len)?;
        // Word (0x88), DWord (0x87), QWord (0x8a): type, general flags,
        // type flags, then granularity, min, max, translation, length.
        let w = match tag {
            0x88 => 2,
            0x87 => 4,
            0x8a => 8,
            _ => 0,
        };
        if w != 0 {
            if body.len() < 3 + 5 * w {
                return None;
            }
            let f = |k: usize| match w {
                2 => u16_at(body, 3 + k * w) as u64,
                4 => u32_at(body, 3 + k * w) as u64,
                _ => u64_at(body, 3 + k * w),
            };
            let (kind, producer) = (body[0], body[1] & 1 == 0);
            let (min, max, tra, length) = (f(1), f(2), f(3), f(4));
            if producer && length != 0 {
                if max < min || max - min + 1 != length {
                    return None;
                }
                let rg = Range {
                    base: min,
                    len: length,
                    offset: tra,
                };
                let slot = match kind {
                    0 if max <= 0xffff_ffff => &mut r.mem32,
                    0 => &mut r.mem64,
                    1 => &mut r.io,
                    2 => {
                        if max > 0xff {
                            return None;
                        }
                        if r.bus.is_none() {
                            r.bus = Some((min as u8, max as u8));
                        } else {
                            r.extra += 1;
                        }
                        i += 3 + len;
                        continue;
                    }
                    _ => {
                        i += 3 + len;
                        continue;
                    }
                };
                if slot.is_none() {
                    *slot = Some(rg);
                } else {
                    r.extra += 1;
                }
            }
        }
        i += 3 + len;
    }
    None
}
