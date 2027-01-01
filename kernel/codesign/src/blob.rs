//! Embedded signature parsing: Mach-O `LC_CODE_SIGNATURE`, the superblob, CodeDirectories,
//! special slots and the signature wrapper. All multi-byte blob fields are big-endian; the
//! Mach-O header and load commands are little-endian (arm64). Layouts are public interface
//! facts (see README "Sources").

use crate::sha::{Digest, HashType};

pub const MH_MAGIC_64: u32 = 0xfeed_facf;
pub const CPU_TYPE_ARM64: u32 = 0x0100_000c;
pub const LC_CODE_SIGNATURE: u32 = 0x1d;

pub const CSMAGIC_REQUIREMENT: u32 = 0xfade_0c00;
pub const CSMAGIC_REQUIREMENTS: u32 = 0xfade_0c01;
pub const CSMAGIC_CODEDIRECTORY: u32 = 0xfade_0c02;
pub const CSMAGIC_EMBEDDED_SIGNATURE: u32 = 0xfade_0cc0;
pub const CSMAGIC_BLOBWRAPPER: u32 = 0xfade_0b01;
pub const CSMAGIC_EMBEDDED_ENTITLEMENTS: u32 = 0xfade_7171;
pub const CSMAGIC_EMBEDDED_DER_ENTITLEMENTS: u32 = 0xfade_7172;

pub const CSSLOT_CODEDIRECTORY: u32 = 0;
pub const CSSLOT_INFOSLOT: u32 = 1;
pub const CSSLOT_REQUIREMENTS: u32 = 2;
pub const CSSLOT_RESOURCEDIR: u32 = 3;
pub const CSSLOT_APPLICATION: u32 = 4;
pub const CSSLOT_ENTITLEMENTS: u32 = 5;
pub const CSSLOT_DER_ENTITLEMENTS: u32 = 7;
pub const CSSLOT_ALTERNATE_CODEDIRECTORIES: u32 = 0x1000;
pub const CSSLOT_ALTERNATE_CODEDIRECTORY_MAX: u32 = 5;
pub const CSSLOT_SIGNATURESLOT: u32 = 0x10000;

/// Oldest CodeDirectory version accepted, and the first versions that carry each field.
pub const CD_VERSION_MIN: u32 = 0x20001;
pub const CD_VERSION_SCATTER: u32 = 0x20100;
pub const CD_VERSION_TEAMID: u32 = 0x20200;
pub const CD_VERSION_CODELIMIT64: u32 = 0x20300;
pub const CD_VERSION_EXECSEG: u32 = 0x20400;
pub const CD_VERSION_RUNTIME: u32 = 0x20500;
pub const CD_VERSION_LINKAGE: u32 = 0x20600;
/// Newest major version understood (xnu-style: reject a higher major).
pub const CD_VERSION_MAJOR_MASK: u32 = 0xffff_ff00;

/// Limits that keep a hostile blob cheap to reject.
pub const MAX_BLOBS: u32 = 32;
pub const MAX_SPECIAL_SLOTS: u32 = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// Not a 64-bit little-endian Mach-O, or its load commands are malformed.
    BadMachO,
    /// No `LC_CODE_SIGNATURE`.
    Unsigned,
    /// The command points outside the file, or the code limit overlaps the signature.
    BadRange,
    /// Bad superblob header, index entry or nested blob bounds.
    BadSuperblob,
    /// Two index entries use the same slot.
    DuplicateSlot(u32),
    /// No CodeDirectory at slot 0.
    NoCodeDirectory,
    /// Bad CodeDirectory field; the value names which.
    BadCodeDirectory(&'static str),
    /// CodeDirectory version below the minimum or of an unknown major version.
    UnsupportedVersion(u32),
    UnsupportedHashType(u8),
    /// Scatter vectors (pre-0x20400 only) are not supported.
    UnsupportedScatter,
    /// Special slot hash does not match its blob (slot number).
    SpecialSlotMismatch(u32),
    /// A blob is present but its special slot is not covered (slot number).
    SpecialSlotMissing(u32),
    /// An alternate CodeDirectory's identity fields disagree with the primary's.
    AlternateMismatch,
    /// Entitlements blob is not parseable.
    BadEntitlements,
}

pub fn be32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn be64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Some(u64::from_be_bytes(a))
}

fn le32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Where the signature lives in the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SignatureRange {
    pub offset: u32,
    pub size: u32,
}

/// Finds `LC_CODE_SIGNATURE` in a thin arm64 Mach-O (fat files are sliced by the caller).
pub fn find_signature(macho: &[u8]) -> Result<SignatureRange, Error> {
    if le32(macho, 0) != Some(MH_MAGIC_64) || le32(macho, 4) != Some(CPU_TYPE_ARM64) {
        return Err(Error::BadMachO);
    }
    let ncmds = le32(macho, 16).ok_or(Error::BadMachO)?;
    let sizeofcmds = le32(macho, 20).ok_or(Error::BadMachO)? as usize;
    let end = 32usize.checked_add(sizeofcmds).ok_or(Error::BadMachO)?;
    if end > macho.len() {
        return Err(Error::BadMachO);
    }
    let mut off = 32usize;
    let mut found = None;
    for _ in 0..ncmds {
        let cmd = le32(macho, off).ok_or(Error::BadMachO)?;
        let size = le32(macho, off + 4).ok_or(Error::BadMachO)? as usize;
        if size < 8 || size % 8 != 0 || off + size > end {
            return Err(Error::BadMachO);
        }
        if cmd == LC_CODE_SIGNATURE {
            if size != 16 || found.is_some() {
                return Err(Error::BadMachO);
            }
            let offset = le32(macho, off + 8).ok_or(Error::BadMachO)?;
            let sz = le32(macho, off + 12).ok_or(Error::BadMachO)?;
            found = Some(SignatureRange { offset, size: sz });
        }
        off += size;
    }
    let r = found.ok_or(Error::Unsigned)?;
    let stop = (r.offset as usize)
        .checked_add(r.size as usize)
        .ok_or(Error::BadRange)?;
    if r.size == 0 || stop > macho.len() || (r.offset as usize) < end {
        return Err(Error::BadRange);
    }
    Ok(r)
}

/// One blob inside the superblob.
#[derive(Clone, Copy, Debug)]
pub struct Blob<'a> {
    pub slot: u32,
    pub magic: u32,
    /// Whole blob including its 8-byte header.
    pub bytes: &'a [u8],
}

impl<'a> Blob<'a> {
    pub fn payload(&self) -> &'a [u8] {
        &self.bytes[8..]
    }
}

fn blob_at(sb: &[u8], off: usize) -> Result<&[u8], Error> {
    let magic = be32(sb, off).ok_or(Error::BadSuperblob)?;
    let _ = magic;
    let len = be32(sb, off + 4).ok_or(Error::BadSuperblob)? as usize;
    if len < 8 {
        return Err(Error::BadSuperblob);
    }
    sb.get(off..off.checked_add(len).ok_or(Error::BadSuperblob)?)
        .ok_or(Error::BadSuperblob)
}

/// Parsed CodeDirectory. Borrowed from the signature bytes.
#[derive(Clone, Copy, Debug)]
pub struct CodeDirectory<'a> {
    pub bytes: &'a [u8],
    pub slot: u32,
    pub version: u32,
    pub flags: u32,
    pub hash_offset: u32,
    pub n_special_slots: u32,
    pub n_code_slots: u32,
    pub code_limit: u64,
    pub hash_type: HashType,
    pub platform: u8,
    /// log2 of the page size; 0 means one page covering the whole code limit.
    pub page_shift: u8,
    pub ident: &'a [u8],
    pub team_id: Option<&'a [u8]>,
    pub exec_seg_base: u64,
    pub exec_seg_limit: u64,
    pub exec_seg_flags: u64,
    pub runtime: u32,
}

fn cstr_at(b: &[u8], off: u32, min: usize) -> Result<&[u8], &'static str> {
    let off = off as usize;
    if off < min || off >= b.len() {
        return Err("string offset");
    }
    let rest = &b[off..];
    let n = rest
        .iter()
        .position(|&c| c == 0)
        .ok_or("string not terminated")?;
    Ok(&rest[..n])
}

impl<'a> CodeDirectory<'a> {
    /// Parses and self-checks one CodeDirectory blob (`bytes` = the whole blob).
    pub fn parse(bytes: &'a [u8], slot: u32) -> Result<CodeDirectory<'a>, Error> {
        use Error::BadCodeDirectory as B;
        let g = |o| be32(bytes, o).ok_or(B("truncated"));
        if g(0)? != CSMAGIC_CODEDIRECTORY {
            return Err(B("magic"));
        }
        let version = g(8)?;
        if version < CD_VERSION_MIN || (version & CD_VERSION_MAJOR_MASK) >> 16 != 2 {
            return Err(Error::UnsupportedVersion(version));
        }
        let header_len = match version {
            v if v >= CD_VERSION_LINKAGE => 108,
            v if v >= CD_VERSION_RUNTIME => 96,
            v if v >= CD_VERSION_EXECSEG => 88,
            v if v >= CD_VERSION_CODELIMIT64 => 64,
            v if v >= CD_VERSION_TEAMID => 52,
            v if v >= CD_VERSION_SCATTER => 48,
            _ => 44,
        };
        if bytes.len() < header_len {
            return Err(B("length below header"));
        }
        let flags = g(12)?;
        let hash_offset = g(16)?;
        let ident_offset = g(20)?;
        let n_special_slots = g(24)?;
        let n_code_slots = g(28)?;
        let code_limit32 = g(32)?;
        let hash_size = bytes[36];
        let hash_type =
            HashType::from_raw(bytes[37]).ok_or(Error::UnsupportedHashType(bytes[37]))?;
        let platform = bytes[38];
        let page_shift = bytes[39];
        if hash_size as usize != hash_type.size() {
            return Err(B("hash size"));
        }
        if page_shift != 0 && !(12..=16).contains(&page_shift) {
            return Err(B("page size"));
        }
        if n_special_slots > MAX_SPECIAL_SLOTS {
            return Err(B("special slots"));
        }
        if version >= CD_VERSION_SCATTER && g(44)? != 0 {
            return Err(Error::UnsupportedScatter);
        }
        let team_id = if version >= CD_VERSION_TEAMID && g(48)? != 0 {
            Some(cstr_at(bytes, g(48)?, header_len).map_err(B)?)
        } else {
            None
        };
        let code_limit64 = if version >= CD_VERSION_CODELIMIT64 {
            be64(bytes, 56).unwrap_or(0)
        } else {
            0
        };
        let code_limit = if code_limit64 != 0 {
            if code_limit32 != 0 {
                return Err(B("both code limits"));
            }
            code_limit64
        } else {
            code_limit32 as u64
        };
        let (exec_seg_base, exec_seg_limit, exec_seg_flags) = if version >= CD_VERSION_EXECSEG {
            (
                be64(bytes, 64).unwrap_or(0),
                be64(bytes, 72).unwrap_or(0),
                be64(bytes, 80).unwrap_or(0),
            )
        } else {
            (0, 0, 0)
        };
        let runtime = if version >= CD_VERSION_RUNTIME {
            g(88)?
        } else {
            0
        };
        let ident = cstr_at(bytes, ident_offset, header_len).map_err(B)?;
        // Hash table: special slots sit before hash_offset, code slots after.
        let hs = hash_size as u64;
        let specials = (n_special_slots as u64) * hs;
        let codes = (n_code_slots as u64) * hs;
        if (hash_offset as u64) < header_len as u64 + specials
            || hash_offset as u64 + codes > bytes.len() as u64
        {
            return Err(B("hash table bounds"));
        }
        let expected_slots = if page_shift == 0 {
            u64::from(code_limit != 0)
        } else {
            code_limit.div_ceil(1u64 << page_shift)
        };
        if n_code_slots as u64 != expected_slots {
            return Err(B("code slot count"));
        }
        Ok(CodeDirectory {
            bytes,
            slot,
            version,
            flags,
            hash_offset,
            n_special_slots,
            n_code_slots,
            code_limit,
            hash_type,
            platform,
            page_shift,
            ident,
            team_id,
            exec_seg_base,
            exec_seg_limit,
            exec_seg_flags,
            runtime,
        })
    }

    pub fn page_size(&self) -> u64 {
        if self.page_shift == 0 {
            self.code_limit
        } else {
            1u64 << self.page_shift
        }
    }

    /// Stored hash of code page `i`.
    pub fn code_slot(&self, i: u32) -> Option<&'a [u8]> {
        if i >= self.n_code_slots {
            return None;
        }
        let hs = self.hash_type.size();
        let o = self.hash_offset as usize + i as usize * hs;
        self.bytes.get(o..o + hs)
    }

    /// Stored hash of special slot `n` (1-based), if covered.
    pub fn special_slot(&self, n: u32) -> Option<&'a [u8]> {
        if n == 0 || n > self.n_special_slots {
            return None;
        }
        let hs = self.hash_type.size();
        let o = self.hash_offset as usize - n as usize * hs;
        self.bytes.get(o..o + hs)
    }

    /// The CodeDirectory hash: its own hash type over the whole blob, truncated to 20 bytes.
    pub fn cdhash(&self) -> [u8; 20] {
        let d = self.hash_type.digest(self.bytes);
        let mut out = [0u8; 20];
        out.copy_from_slice(&d.as_bytes()[..20]);
        out
    }

    /// Byte range `[start, end)` of code page `i` within the file.
    pub fn page_range(&self, i: u32) -> Option<(u64, u64)> {
        if i >= self.n_code_slots {
            return None;
        }
        let ps = self.page_size();
        let start = i as u64 * ps;
        Some((start, (start + ps).min(self.code_limit)))
    }

    /// Checks `page` (exactly the bytes of page `i`, the last one possibly short).
    pub fn page_matches(&self, i: u32, page: &[u8]) -> bool {
        let Some((s, e)) = self.page_range(i) else {
            return false;
        };
        if page.len() as u64 != e - s {
            return false;
        }
        match self.code_slot(i) {
            Some(want) => self.hash_type.digest(page).as_bytes() == want,
            None => false,
        }
    }
}

/// A parsed embedded signature. Borrowed from the signature bytes.
#[derive(Clone, Copy, Debug)]
pub struct Signature<'a> {
    pub range: SignatureRange,
    /// The whole superblob.
    pub bytes: &'a [u8],
    /// The CodeDirectory the kernel uses (strongest hash).
    pub cd: CodeDirectory<'a>,
    /// Every CodeDirectory that validated (primary first).
    pub cds: [Option<CodeDirectory<'a>>; 1 + CSSLOT_ALTERNATE_CODEDIRECTORY_MAX as usize],
    pub requirements: Option<Blob<'a>>,
    pub entitlements: Option<Blob<'a>>,
    pub der_entitlements: Option<Blob<'a>>,
    /// CMS wrapper payload; `Some(&[])` for the empty wrapper ad-hoc signers write.
    pub cms: Option<&'a [u8]>,
}

impl<'a> Signature<'a> {
    /// Parses the superblob at `range` in `macho` and checks every CodeDirectory's special
    /// slots. Does not hash code pages (see `verify_all_pages` and the process tracker).
    pub fn parse(macho: &'a [u8], range: SignatureRange) -> Result<Signature<'a>, Error> {
        let start = range.offset as usize;
        let end = start
            .checked_add(range.size as usize)
            .ok_or(Error::BadRange)?;
        let raw = macho.get(start..end).ok_or(Error::BadRange)?;
        if be32(raw, 0) != Some(CSMAGIC_EMBEDDED_SIGNATURE) {
            return Err(Error::BadSuperblob);
        }
        let len = be32(raw, 4).ok_or(Error::BadSuperblob)? as usize;
        let count = be32(raw, 8).ok_or(Error::BadSuperblob)?;
        if len < 12 || len > raw.len() || count > MAX_BLOBS || 12 + count as usize * 8 > len {
            return Err(Error::BadSuperblob);
        }
        let sb = &raw[..len];
        let mut primary = None;
        let mut alternates: [Option<CodeDirectory>; CSSLOT_ALTERNATE_CODEDIRECTORY_MAX as usize] =
            [None; 5];
        let mut requirements = None;
        let mut entitlements = None;
        let mut der_entitlements = None;
        let mut cms = None;
        let mut seen = [0u32; MAX_BLOBS as usize];
        for i in 0..count as usize {
            let slot = be32(sb, 12 + 8 * i).ok_or(Error::BadSuperblob)?;
            let off = be32(sb, 16 + 8 * i).ok_or(Error::BadSuperblob)? as usize;
            if seen[..i].contains(&slot) {
                return Err(Error::DuplicateSlot(slot));
            }
            seen[i] = slot;
            if off < 12 + count as usize * 8 {
                return Err(Error::BadSuperblob);
            }
            let bytes = blob_at(sb, off)?;
            let magic = be32(bytes, 0).ok_or(Error::BadSuperblob)?;
            let blob = Blob { slot, magic, bytes };
            let want = |m: u32| {
                if magic == m {
                    Ok(blob)
                } else {
                    Err(Error::BadSuperblob)
                }
            };
            match slot {
                CSSLOT_CODEDIRECTORY => primary = Some(CodeDirectory::parse(bytes, slot)?),
                s if (CSSLOT_ALTERNATE_CODEDIRECTORIES
                    ..CSSLOT_ALTERNATE_CODEDIRECTORIES + CSSLOT_ALTERNATE_CODEDIRECTORY_MAX)
                    .contains(&s) =>
                {
                    alternates[(s - CSSLOT_ALTERNATE_CODEDIRECTORIES) as usize] =
                        Some(CodeDirectory::parse(bytes, slot)?)
                }
                CSSLOT_REQUIREMENTS => requirements = Some(want(CSMAGIC_REQUIREMENTS)?),
                CSSLOT_ENTITLEMENTS => entitlements = Some(want(CSMAGIC_EMBEDDED_ENTITLEMENTS)?),
                CSSLOT_DER_ENTITLEMENTS => {
                    der_entitlements = Some(want(CSMAGIC_EMBEDDED_DER_ENTITLEMENTS)?)
                }
                CSSLOT_SIGNATURESLOT => cms = Some(want(CSMAGIC_BLOBWRAPPER)?.payload()),
                // Info plist, resource dir, application-specific and unknown slots: kept
                // only through their special-slot hashes.
                _ => {}
            }
        }
        let primary = primary.ok_or(Error::NoCodeDirectory)?;
        let mut cds = [None; 1 + CSSLOT_ALTERNATE_CODEDIRECTORY_MAX as usize];
        cds[0] = Some(primary);
        let mut best = primary;
        for (i, alt) in alternates.iter().enumerate() {
            let Some(alt) = *alt else { continue };
            if alt.code_limit != primary.code_limit
                || alt.ident != primary.ident
                || alt.team_id != primary.team_id
            {
                return Err(Error::AlternateMismatch);
            }
            if alt.hash_type.rank() > best.hash_type.rank() {
                best = alt;
            }
            cds[i + 1] = Some(alt);
        }
        if primary.code_limit > range.offset as u64 {
            return Err(Error::BadRange);
        }
        let sig = Signature {
            range,
            bytes: sb,
            cd: best,
            cds,
            requirements,
            entitlements,
            der_entitlements,
            cms,
        };
        for cd in cds.iter().flatten() {
            sig.check_special_slots(cd)?;
        }
        if let Some(e) = sig.der_entitlements {
            crate::entitlements::Der::parse(e.payload()).map_err(|_| Error::BadEntitlements)?;
        }
        if let Some(e) = sig.entitlements {
            crate::entitlements::Xml::parse(e.payload()).map_err(|_| Error::BadEntitlements)?;
        }
        Ok(sig)
    }

    fn check_special_slots(&self, cd: &CodeDirectory) -> Result<(), Error> {
        for (slot, blob) in [
            (CSSLOT_REQUIREMENTS, self.requirements),
            (CSSLOT_ENTITLEMENTS, self.entitlements),
            (CSSLOT_DER_ENTITLEMENTS, self.der_entitlements),
        ] {
            let stored = cd.special_slot(slot);
            match (blob, stored) {
                (Some(b), Some(h)) => {
                    if cd.hash_type.digest(b.bytes).as_bytes() != h {
                        return Err(Error::SpecialSlotMismatch(slot));
                    }
                }
                (Some(_), None) => return Err(Error::SpecialSlotMissing(slot)),
                // A covered slot whose blob is absent must hold zeros.
                (None, Some(h)) => {
                    if h.iter().any(|&b| b != 0) {
                        return Err(Error::SpecialSlotMismatch(slot));
                    }
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    /// Ad-hoc: the CodeDirectory says so, or there is no CMS content to chain to (ldid
    /// writes such signatures without the flag).
    pub fn is_adhoc(&self) -> bool {
        self.cd.flags & crate::flags::CS_ADHOC != 0 || self.cms.is_none_or(|c| c.is_empty())
    }

    /// Hashes every code page of `macho` against the chosen CodeDirectory; returns the
    /// first bad page.
    pub fn verify_all_pages(&self, macho: &[u8]) -> Result<(), u32> {
        for i in 0..self.cd.n_code_slots {
            let (s, e) = self.cd.page_range(i).ok_or(i)?;
            let page = macho.get(s as usize..e as usize).ok_or(i)?;
            if !self.cd.page_matches(i, page) {
                return Err(i);
            }
        }
        Ok(())
    }

    pub fn digest_of(&self, data: &[u8]) -> Digest {
        self.cd.hash_type.digest(data)
    }
}
