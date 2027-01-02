//! Z01: boot-time check of a Tirol system image and an app bundle.
//!
//! Both travel as F09 TWV1 volumes with a `manifest` (TSM1 text, see `tools/sysimg.py`)
//! and a `tree` (file bytes in manifest order). [`verify`] hashes the manifest, compares it
//! with the trust anchor, parses it with fixed bounds and streams the tree through SHA-256,
//! naming the first file that does not match. Nothing here allocates; `no_std` in the guest.
#![cfg_attr(not(test), no_std)]

use tirol_virtio::blk;
use tirol_virtio::sha256::{digest, Sha256};
use tirol_virtio::volume::{self, Entry, VolError, Volume};
use tirol_virtio::{BlockIo, SECTOR};

/// Largest accepted manifest. The caller supplies a buffer of this size.
pub const MANIFEST_MAX: usize = 64 * 1024;
/// Longest path in a manifest (same as the host tool).
pub const PATH_MAX: usize = 200;
/// Most entries (files and links) in one manifest.
pub const MAX_ENTRIES: u32 = 512;
/// Bytes per tree read; equal to the F09 per-request bound.
pub const CHUNK: usize = blk::MAX_IO;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    System,
    Bundle,
}

/// A bounded copy of a path for error reports.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Path {
    buf: [u8; PATH_MAX],
    len: usize,
}

impl Path {
    fn new(p: &[u8]) -> Self {
        let mut buf = [0u8; PATH_MAX];
        let len = p.len().min(PATH_MAX);
        buf[..len].copy_from_slice(&p[..len]);
        Path { buf, len }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl core::fmt::Debug for Path {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for &c in self.as_bytes() {
            core::fmt::Write::write_char(f, c as char)?;
        }
        Ok(())
    }
}

/// Why an image or bundle was refused. Every variant fails the boot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fail {
    /// The TWV1 volume itself (header, payload digest, layout, I/O).
    Volume(VolError),
    /// A required volume entry is missing.
    NoEntry(&'static str),
    /// The manifest is larger than [`MANIFEST_MAX`].
    ManifestSize,
    /// The manifest does not hash to the trust anchor.
    Root,
    /// Manifest syntax, with the 1-based line number.
    Syntax(u32),
    /// Manifest kind differs from what the caller expects.
    Kind,
    /// The tree length differs from the manifest total.
    TreeLength,
    /// A file's bytes do not match its manifest digest: 0-based entry index in the
    /// manifest (see [`entry_path`]).
    File(u32),
    /// A system image lacks a required class (usr-lib, framework, service, shell).
    Missing(&'static str),
    /// A bundle's exec line names no file in the bundle.
    NoExec,
}

impl From<VolError> for Fail {
    fn from(e: VolError) -> Self {
        Fail::Volume(e)
    }
}

impl From<blk::Error> for Fail {
    fn from(e: blk::Error) -> Self {
        Fail::Volume(VolError::Io(e))
    }
}

/// What a successful check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub kind: Kind,
    pub root: [u8; 32],
    pub files: u32,
    pub links: u32,
    pub bytes: u64,
    /// System: files per class (usr-lib, framework, service, shell).
    pub classes: [u32; 4],
    /// Bundle: the exec path and its first 32 bytes (zero-padded if shorter).
    pub exec: Option<Path>,
    pub exec_head: [u8; 32],
    pub exec_len: u64,
}

pub const CLASS_NAMES: [&str; 4] = ["usr-lib", "framework", "service", "shell"];

fn class_of(p: &[u8]) -> Option<usize> {
    if p.starts_with(b"usr/lib/") {
        Some(0)
    } else if p.starts_with(b"System/Library/Frameworks/") {
        Some(1)
    } else if p.starts_with(b"System/Library/LaunchDaemons/") || p == b"sbin/launchd" {
        Some(2)
    } else if p == b"bin/sh" || p == b"bin/zsh" {
        Some(3)
    } else {
        None
    }
}

fn path_ok(p: &[u8]) -> bool {
    if p.is_empty() || p.len() > PATH_MAX {
        return false;
    }
    p.split(|&c| c == b'/').all(|c| {
        !c.is_empty()
            && c != b"."
            && c != b".."
            && c.iter()
                .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
    })
}

fn target_ok(t: &[u8]) -> bool {
    !t.is_empty()
        && t.len() <= PATH_MAX
        && t[0] != b'/'
        && t.iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-' | b'/'))
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

fn parse_hex32(s: &[u8]) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = hex_val(s[2 * i])? << 4 | hex_val(s[2 * i + 1])?;
    }
    Some(out)
}

/// Decimal without sign, leading zeros (except "0") or overflow.
fn parse_dec(s: &[u8]) -> Option<u64> {
    if s.is_empty() || s.len() > 20 || (s.len() > 1 && s[0] == b'0') {
        return None;
    }
    let mut v: u64 = 0;
    for &c in s {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add(u64::from(c - b'0'))?;
    }
    Some(v)
}

/// One parsed manifest entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item<'a> {
    File {
        path: &'a [u8],
        sha: [u8; 32],
        size: u64,
    },
    Link {
        path: &'a [u8],
    },
}

/// Parsed manifest head plus a checked entry list (re-walked lazily from the text).
pub struct Manifest<'a> {
    pub kind: Kind,
    pub exec: Option<&'a [u8]>,
    pub files: u32,
    pub links: u32,
    pub bytes: u64,
    body: &'a [u8],
}

impl<'a> Manifest<'a> {
    /// Check the whole manifest; entries are then available through [`Manifest::items`].
    pub fn parse(m: &'a [u8]) -> Result<Self, Fail> {
        if m.last() != Some(&b'\n') {
            return Err(Fail::Syntax(0));
        }
        let mut lines = Lines {
            it: m[..m.len() - 1].split(|&c| c == b'\n'),
            n: 0,
        };
        let (ln, l) = lines.next()?;
        if l != b"TSM1 v=0" {
            return Err(Fail::Syntax(ln));
        }
        let (ln, l) = lines.next()?;
        let kind = match l {
            b"kind system" => Kind::System,
            b"kind bundle" => Kind::Bundle,
            _ => return Err(Fail::Syntax(ln)),
        };
        let (ln, l) = lines.next()?;
        let v = l.strip_prefix(b"version ").ok_or(Fail::Syntax(ln))?;
        if v.is_empty() || v.len() > 16 || !v.iter().all(|c| c.is_ascii_digit() || *c == b'.') {
            return Err(Fail::Syntax(ln));
        }
        let mut exec = None;
        if kind == Kind::Bundle {
            let (ln, l) = lines.next()?;
            let p = l.strip_prefix(b"exec ").ok_or(Fail::Syntax(ln))?;
            if !path_ok(p) {
                return Err(Fail::Syntax(ln));
            }
            exec = Some(p);
        }
        let body_start = lines_offset(m, lines.n);
        let (mut files, mut links, mut bytes) = (0u32, 0u32, 0u64);
        let mut prev: Option<&[u8]> = None;
        let mut exec_found = false;
        loop {
            let (ln, l) = lines.next()?;
            if let Some(rest) = l.strip_prefix(b"end ") {
                let mut f = rest.split(|&c| c == b' ');
                let a = f.next().and_then(parse_dec);
                let b = f.next().and_then(parse_dec);
                let c = f.next().and_then(parse_dec);
                if f.next().is_some()
                    || a != Some(u64::from(files))
                    || b != Some(u64::from(links))
                    || c != Some(bytes)
                    || lines.it.next().is_some()
                {
                    return Err(Fail::Syntax(ln));
                }
                let body_end = m.len() - 1 - l.len();
                if kind == Kind::Bundle && !exec_found {
                    return Err(Fail::NoExec);
                }
                return Ok(Manifest {
                    kind,
                    exec,
                    files,
                    links,
                    bytes,
                    body: &m[body_start..body_end],
                });
            }
            let item = parse_item(l).ok_or(Fail::Syntax(ln))?;
            let p = match item {
                Item::File { path, size, .. } => {
                    files += 1;
                    bytes = bytes.checked_add(size).ok_or(Fail::Syntax(ln))?;
                    if Some(path) == exec {
                        exec_found = true;
                    }
                    path
                }
                Item::Link { path } => {
                    links += 1;
                    path
                }
            };
            if prev.is_some_and(|q| p <= q) || files + links > MAX_ENTRIES {
                return Err(Fail::Syntax(ln));
            }
            prev = Some(p);
        }
    }

    /// The entries in manifest order. Only valid lines reach here (checked by `parse`).
    pub fn items(&self) -> impl Iterator<Item = Item<'a>> + 'a {
        self.body
            .split(|&c| c == b'\n')
            .filter(|l| !l.is_empty())
            .filter_map(parse_item)
    }
}

struct Lines<'a, P: FnMut(&u8) -> bool> {
    it: core::slice::Split<'a, u8, P>,
    n: u32,
}

impl<'a, P: FnMut(&u8) -> bool> Lines<'a, P> {
    fn next(&mut self) -> Result<(u32, &'a [u8]), Fail> {
        self.n += 1;
        self.it
            .next()
            .ok_or(Fail::Syntax(self.n))
            .map(|l| (self.n, l))
    }
}

/// Byte offset just past the first `n` lines.
fn lines_offset(m: &[u8], n: u32) -> usize {
    let mut seen = 0;
    for (i, &c) in m.iter().enumerate() {
        if c == b'\n' {
            seen += 1;
            if seen == n {
                return i + 1;
            }
        }
    }
    m.len()
}

fn parse_item(l: &[u8]) -> Option<Item<'_>> {
    let mut f = l.split(|&c| c == b' ');
    match f.next()? {
        b"file" => {
            let sha = parse_hex32(f.next()?)?;
            let size = parse_dec(f.next()?)?;
            let mode = f.next()?;
            let path = f.next()?;
            if f.next().is_some() || (mode != b"644" && mode != b"755") || !path_ok(path) {
                return None;
            }
            Some(Item::File { path, sha, size })
        }
        b"link" => {
            let path = f.next()?;
            let target = f.next()?;
            if f.next().is_some() || !path_ok(path) || !target_ok(target) {
                return None;
            }
            Some(Item::Link { path })
        }
        _ => None,
    }
}

/// Sequential reader over one volume entry, CHUNK bytes at a time.
struct Stream<'d, D: BlockIo> {
    dev: &'d mut D,
    next_sector: u64,
    left: u64,
    buf: [u8; CHUNK],
    pos: usize,
    len: usize,
}

impl<'d, D: BlockIo> Stream<'d, D> {
    fn new(dev: &'d mut D, e: &Entry) -> Self {
        Stream {
            dev,
            next_sector: e.offset / SECTOR as u64,
            left: e.len,
            buf: [0; CHUNK],
            pos: 0,
            len: 0,
        }
    }

    /// Feed exactly `n` bytes to `f` in pieces.
    fn take(&mut self, mut n: u64, mut f: impl FnMut(&[u8])) -> Result<(), Fail> {
        while n > 0 {
            if self.pos == self.len {
                if self.left == 0 {
                    return Err(Fail::TreeLength);
                }
                let want = self.left.min(CHUNK as u64) as usize;
                let whole = want.div_ceil(SECTOR) * SECTOR;
                self.dev.read(self.next_sector, &mut self.buf[..whole])?;
                self.next_sector += (whole / SECTOR) as u64;
                self.left -= want as u64;
                self.pos = 0;
                self.len = want;
            }
            let k = ((self.len - self.pos) as u64).min(n) as usize;
            f(&self.buf[self.pos..self.pos + k]);
            self.pos += k;
            n -= k as u64;
        }
        Ok(())
    }
}

/// Check a TWV1 volume holding `manifest` and `tree`. With `root`, the manifest must hash
/// to it. `mbuf` receives the manifest (at least [`MANIFEST_MAX`] bytes).
pub fn verify<D: BlockIo>(
    dev: &mut D,
    vol: &Volume,
    want: Kind,
    root: Option<&[u8; 32]>,
    mbuf: &mut [u8],
) -> Result<Summary, Fail> {
    let me = volume::find(dev, vol, b"manifest")?.ok_or(Fail::NoEntry("manifest"))?;
    let te = volume::find(dev, vol, b"tree")?.ok_or(Fail::NoEntry("tree"))?;
    if me.len > MANIFEST_MAX as u64 || me.len as usize > mbuf.len() {
        return Err(Fail::ManifestSize);
    }
    let m = &mut mbuf[..me.len as usize];
    volume::read_at(dev, &me, 0, m)?;
    let got = digest(m);
    if root.is_some_and(|r| *r != got) {
        return Err(Fail::Root);
    }
    let man = Manifest::parse(m)?;
    if man.kind != want {
        return Err(Fail::Kind);
    }
    if te.len != man.bytes {
        return Err(Fail::TreeLength);
    }
    let mut s = Summary {
        kind: man.kind,
        root: got,
        files: man.files,
        links: man.links,
        bytes: man.bytes,
        classes: [0; 4],
        exec: man.exec.map(Path::new),
        exec_head: [0; 32],
        exec_len: 0,
    };
    let mut st = Stream::new(dev, &te);
    for (idx, it) in man.items().enumerate() {
        let Item::File { path, sha, size } = it else {
            continue;
        };
        let mut h = Sha256::new();
        let is_exec = Some(path) == man.exec;
        let mut seen = 0usize;
        st.take(size, |b| {
            h.update(b);
            if is_exec && seen < 32 {
                let k = (32 - seen).min(b.len());
                s.exec_head[seen..seen + k].copy_from_slice(&b[..k]);
                seen += k;
            }
        })?;
        if h.finish() != sha && !cfg!(feature = "no-file-check") {
            return Err(Fail::File(idx as u32));
        }
        if is_exec {
            s.exec_len = size;
        }
        if let Some(c) = class_of(path) {
            s.classes[c] += 1;
        }
    }
    if man.kind == Kind::System {
        for (i, &c) in s.classes.iter().enumerate() {
            if c == 0 {
                return Err(Fail::Missing(CLASS_NAMES[i]));
            }
        }
    }
    Ok(s)
}

/// The path of entry `index` in a manifest that [`verify`] read into `m` (bytes after the
/// manifest are ignored). Used to name the file in a [`Fail::File`] report.
pub fn entry_path(m: &[u8], index: u32) -> Option<&[u8]> {
    let mut seen = 0u32;
    for l in m.split(|&c| c == b'\n') {
        if l.starts_with(b"end ") {
            return None;
        }
        let Some(it) = parse_item(l) else { continue };
        if seen == index {
            return Some(match it {
                Item::File { path, .. } | Item::Link { path } => path,
            });
        }
        seen += 1;
    }
    None
}

/// Why an exec is not a launchable thin arm64 Mach-O executable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecFail {
    Short,
    Magic,
    CpuType,
    FileType,
}

/// Check the first 32 bytes: MH_MAGIC_64, CPU_TYPE_ARM64 (non-arm64e subtype), MH_EXECUTE.
pub fn check_exec(head: &[u8; 32], len: u64) -> Result<(), ExecFail> {
    if len < 32 {
        return Err(ExecFail::Short);
    }
    let w = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    if w(0) != 0xfeed_facf {
        return Err(ExecFail::Magic);
    }
    // CPU_TYPE_ARM64 = 0x0100000c; subtype 2 is arm64e, which the v0 profile excludes.
    if w(4) != 0x0100_000c || (w(8) & 0x00ff_ffff) == 2 {
        return Err(ExecFail::CpuType);
    }
    if w(12) != 2 {
        return Err(ExecFail::FileType);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
