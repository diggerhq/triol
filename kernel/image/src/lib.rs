//! Allocation-free validation of Tirol's v0 synthetic arm64 Mach-O profile.
//! A plan only describes an image. The launcher must check its own reserved ranges.
#![no_std]
#![forbid(unsafe_code)]

pub const PAGE: u64 = 16 * 1024;
pub const MAX_SEGMENTS: usize = 8;
pub const MAX_MAPPED_BYTES: u64 = 64 * 1024 * 1024;

const HEADER: usize = 32;
const MAGIC: u32 = 0xfeed_facf;
const ARM64: u32 = 0x0100_000c;
const EXECUTE: u32 = 2;
const LC_SEGMENT_64: u32 = 0x19;
const LC_UNIXTHREAD: u32 = 5;
const ARM_THREAD_STATE64: u32 = 6;
const STATE_WORDS: u32 = 68;
const PC_OFFSET: usize = 16 + 32 * 8;
const X: u32 = 4;
const W: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Truncated,
    Magic,
    Cpu,
    Header,
    Commands,
    UnsupportedCommand(u32),
    UnsupportedSegment,
    Thread,
    Entry,
    Range,
    Overflow,
    Alignment,
    Permissions,
    Overlap,
    Limit,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub file_offset: u64,
    pub file_size: u64,
    pub va: u64,
    pub memory_size: u64,
    pub initial: u32,
    pub maximum: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SegmentPlan {
    pc: u64,
    entries: [Segment; MAX_SEGMENTS],
    count: usize,
}

impl SegmentPlan {
    // v0 admits exactly one CPU, image kind and entry kind.
    pub const CPU: u32 = ARM64;
    pub const IMAGE_KIND: u32 = EXECUTE;
    pub const ENTRY_KIND: u32 = LC_UNIXTHREAD;

    pub fn pc(&self) -> u64 {
        self.pc
    }

    pub fn segments(&self) -> &[Segment] {
        &self.entries[..self.count]
    }
}

fn field<const N: usize>(bytes: &[u8], pos: usize) -> Result<[u8; N], Error> {
    bytes
        .get(pos..)
        .and_then(|s| s.first_chunk::<N>())
        .copied()
        .ok_or(Error::Truncated)
}

fn word(bytes: &[u8], pos: usize) -> Result<u32, Error> {
    field(bytes, pos).map(u32::from_le_bytes)
}

fn wide(bytes: &[u8], pos: usize) -> Result<u64, Error> {
    field(bytes, pos).map(u64::from_le_bytes)
}

fn segment(cmd: &[u8], file_len: u64) -> Result<Segment, Error> {
    if cmd.len() != 72 || word(cmd, 64)? != 0 || word(cmd, 68)? != 0 {
        return Err(Error::UnsupportedSegment);
    }
    let s = Segment {
        va: wide(cmd, 24)?,
        memory_size: wide(cmd, 32)?,
        file_offset: wide(cmd, 40)?,
        file_size: wide(cmd, 48)?,
        maximum: word(cmd, 56)?,
        initial: word(cmd, 60)?,
    };
    if s.va % PAGE != 0 || s.file_offset % PAGE != 0 || s.memory_size % PAGE != 0 {
        return Err(Error::Alignment);
    }
    let end = s.va.checked_add(s.memory_size).ok_or(Error::Overflow)?;
    let last = s
        .file_offset
        .checked_add(s.file_size)
        .ok_or(Error::Overflow)?;
    if s.va < PAGE
        || end > 1 << 47
        || s.memory_size == 0
        || s.file_size > s.memory_size
        || last > file_len
    {
        return Err(Error::Range);
    }
    if s.maximum & !7 != 0 || s.initial & !s.maximum != 0 || s.maximum & (W | X) == (W | X) {
        return Err(Error::Permissions);
    }
    Ok(s)
}

/// Parse a single thin, little-endian CPU_SUBTYPE_ARM64_ALL executable.
/// All file offsets are relative to `bytes`. No guest memory is touched.
pub fn parse(bytes: &[u8]) -> Result<SegmentPlan, Error> {
    if word(bytes, 0)? != MAGIC {
        return Err(Error::Magic);
    }
    if word(bytes, 4)? != ARM64 || word(bytes, 8)? != 0 {
        return Err(Error::Cpu);
    }
    // Only MH_NOUNDEFS may be set. In particular, no PIE or dynamic-link flags.
    if word(bytes, 12)? != EXECUTE || word(bytes, 24)? & !1 != 0 || word(bytes, 28)? != 0 {
        return Err(Error::Header);
    }
    let n = word(bytes, 16)? as usize;
    if !(2..=MAX_SEGMENTS + 1).contains(&n) {
        return Err(Error::Commands);
    }
    let end = HEADER
        .checked_add(word(bytes, 20)? as usize)
        .ok_or(Error::Overflow)?;
    let mut cmds = bytes.get(HEADER..end).ok_or(Error::Truncated)?;
    let mut plan = SegmentPlan {
        pc: 0,
        entries: [Segment::default(); MAX_SEGMENTS],
        count: 0,
    };
    let mut entry = None;
    let mut mapped = 0_u64;
    for _ in 0..n {
        let tag = word(cmds, 0)?;
        let len = word(cmds, 4)? as usize;
        if len < 8 || len % 8 != 0 || len > cmds.len() {
            return Err(Error::Commands);
        }
        let (cmd, rest) = cmds.split_at(len);
        cmds = rest;
        match tag {
            LC_SEGMENT_64 => {
                let s = segment(cmd, bytes.len() as u64)?;
                mapped = mapped.checked_add(s.memory_size).ok_or(Error::Overflow)?;
                if mapped > MAX_MAPPED_BYTES || plan.count == MAX_SEGMENTS {
                    return Err(Error::Limit);
                }
                // Page-aligned extents and checked ends are guaranteed by segment().
                for old in plan.segments() {
                    if s.va < old.va + old.memory_size && old.va < s.va + s.memory_size {
                        return Err(Error::Overlap);
                    }
                }
                plan.entries[plan.count] = s;
                plan.count += 1;
            }
            LC_UNIXTHREAD => {
                if entry.is_some()
                    || len != 16 + 4 * STATE_WORDS as usize
                    || word(cmd, 8)? != ARM_THREAD_STATE64
                    || word(cmd, 12)? != STATE_WORDS
                {
                    return Err(Error::Thread);
                }
                // Never trust the file's SP, status flags or other register values.
                entry = Some(wide(cmd, PC_OFFSET)?);
            }
            other => return Err(Error::UnsupportedCommand(other)),
        }
    }
    if !cmds.is_empty() {
        return Err(Error::Commands);
    }
    let pc = entry.ok_or(Error::Thread)?;
    // Require a complete A64 instruction in initialized executable bytes,
    // outside the Mach-O header and load commands.
    if pc % 4 != 0
        || !plan.segments().iter().any(|s| {
            s.initial & X != 0
                && pc >= s.va
                && pc - s.va < s.file_size
                && s.file_size - (pc - s.va) >= 4
                && s.file_offset + (pc - s.va) >= end as u64
        })
    {
        return Err(Error::Entry);
    }
    plan.pc = pc;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: usize = 32;
    const DATA: usize = 104;
    const THREAD: usize = 176;
    const BASE: u64 = 0x1_0000_0000;
    const ENTRY: u64 = BASE + 512;

    fn put32(b: &mut [u8], at: usize, x: u32) {
        b[at..at + 4].copy_from_slice(&x.to_le_bytes());
    }

    fn put64(b: &mut [u8], at: usize, x: u64) {
        b[at..at + 8].copy_from_slice(&x.to_le_bytes());
    }

    // Parser-local data only. The independent A04 fixture must not reuse it.
    fn example() -> [u8; 516] {
        let mut b = [0; 516];
        for (i, v) in [0xfeed_facf, 0x0100_000c, 0, 2, 3, 432, 1, 0]
            .iter()
            .enumerate()
        {
            put32(&mut b, i * 4, *v);
        }
        for (pos, va, size, perm) in [(TEXT, BASE, 516, 5), (DATA, BASE + 16384, 0, 3)] {
            put32(&mut b, pos, 0x19);
            put32(&mut b, pos + 4, 72);
            put64(&mut b, pos + 24, va);
            put64(&mut b, pos + 32, 16384);
            put64(&mut b, pos + 48, size);
            put32(&mut b, pos + 56, perm);
            put32(&mut b, pos + 60, perm);
        }
        for (i, v) in [5, 288, 6, 68].iter().enumerate() {
            put32(&mut b, THREAD + i * 4, *v);
        }
        put64(&mut b, THREAD + 272, ENTRY);
        put32(&mut b, 512, 0xd503_201f); // NOP
        b
    }

    #[test]
    fn text_and_adjacent_zero_fill() {
        let plan = parse(&example()).unwrap();
        assert_eq!(plan.pc(), ENTRY);
        assert_eq!(plan.segments().len(), 2);
        assert_eq!(plan.segments()[0].file_size, 516);
        assert_eq!(plan.segments()[1].file_size, 0);
        assert_eq!(plan.segments()[1].va, BASE + PAGE);
    }

    #[test]
    fn all_proper_prefixes_are_rejected() {
        let b = example();
        for len in 0..b.len() {
            assert!(parse(&b[..len]).is_err(), "accepted {len} bytes");
        }
    }

    #[test]
    fn rejects_invalid_headers_and_commands() {
        for (pos, value, err) in [
            (0, 0xcafe_babe, Error::Magic),
            (4, 0x0100_0007, Error::Cpu),
            (8, 2, Error::Cpu),
            (12, 6, Error::Header),
            (24, 4, Error::Header),
            (16, 2, Error::Commands),
            (16, u32::MAX, Error::Commands),
            (20, 440, Error::Commands),
            (TEXT + 4, 7, Error::Commands),
            (TEXT + 4, 0xffff_fff8, Error::Commands),
            (TEXT + 64, 1, Error::UnsupportedSegment),
            (THREAD + 8, 1, Error::Thread),
            (THREAD + 12, 67, Error::Thread),
        ] {
            let mut b = example();
            put32(&mut b, pos, value);
            assert_eq!(parse(&b), Err(err), "field at {pos}");
        }
    }

    #[test]
    fn rejects_dynamic_and_unknown_commands() {
        for tag in [0xc, 0xe, 0x8000_0028, 0xffff_ffff] {
            let mut b = example();
            put32(&mut b, THREAD, tag);
            assert_eq!(parse(&b), Err(Error::UnsupportedCommand(tag)));
        }
    }

    #[test]
    fn checks_segment_bounds() {
        for (pos, value, err) in [
            (DATA + 24, BASE, Error::Overlap),
            (DATA + 24, BASE + 1, Error::Alignment),
            (DATA + 24, u64::MAX - PAGE + 1, Error::Overflow),
            (TEXT + 24, 0, Error::Range),
            (TEXT + 32, 0, Error::Range),
            (TEXT + 32, MAX_MAPPED_BYTES + PAGE, Error::Limit),
            (TEXT + 40, 8, Error::Alignment),
            (TEXT + 48, 517, Error::Range),
            (TEXT + 48, PAGE + 1, Error::Range),
        ] {
            let mut b = example();
            put64(&mut b, pos, value);
            assert_eq!(parse(&b), Err(err), "field at {pos}");
        }
        let mut b = example();
        put64(&mut b, TEXT + 40, u64::MAX - PAGE + 1);
        put64(&mut b, TEXT + 48, PAGE);
        assert_eq!(parse(&b), Err(Error::Overflow));
    }

    #[test]
    fn protection_and_entry_checks() {
        for (pos, value) in [(TEXT + 56, 7), (DATA + 60, 5), (DATA + 56, 0x83)] {
            let mut b = example();
            put32(&mut b, pos, value);
            assert_eq!(parse(&b), Err(Error::Permissions));
        }
        for pc in [BASE, ENTRY + 1, ENTRY + 4, BASE + PAGE, u64::MAX - 3] {
            let mut b = example();
            put64(&mut b, THREAD + 272, pc);
            assert_eq!(parse(&b), Err(Error::Entry));
        }
        let mut b = example();
        put64(&mut b, TEXT + 48, 515);
        assert_eq!(parse(&b), Err(Error::Entry));
        put64(&mut b, TEXT + 48, 516);
        put32(&mut b, TEXT + 60, 1);
        assert_eq!(parse(&b), Err(Error::Entry));
    }

    #[test]
    fn single_byte_mutations_never_panic() {
        let original = example();
        for i in 0..original.len() {
            for byte in [0, 1, 127, 128, 255] {
                let mut b = original;
                b[i] = byte;
                let _ = parse(&b);
            }
        }
    }
}
