//! HFS+ and HFSX volumes, read only, from the public Apple Technical Note TN1150 layout.
//!
//! Supported: the volume header at byte 1024, a catalog B-tree whose file fork fits its
//! eight in-header extents, folder and file records, data forks in at most eight extents.
//! Lookups scan the leaf chain and compare names code unit by code unit (no case folding,
//! no Unicode normalization), so they never depend on the volume's key order.
//!
//! Refused: journaled or not cleanly unmounted volumes, forks that need the extents
//! overflow file, hard links (file and folder), HFS+ compressed files, special files, and
//! symbolic links anywhere on a looked-up path (they could leave the bundle or volume).
use crate::bytes::{be16, be32, be64, field, Source};
use crate::{Error, Result};

/// Largest B-tree node accepted.
pub const MAX_NODE: usize = 8192;
pub const ROOT_FOLDER: u32 = 2;
const HEADER_OFF: u64 = 1024;
const UNMOUNTED: u32 = 1 << 8;
const INCONSISTENT: u32 = 1 << 11;
const JOURNALED: u32 = 1 << 13;
const BIG_KEYS: u32 = 2;
const UF_COMPRESSED: u8 = 0x20;
const S_IFMT: u16 = 0xf000;
const S_IFREG: u16 = 0x8000;
const S_IFDIR: u16 = 0x4000;
const S_IFLNK: u16 = 0xa000;

/// One fork (file contents): logical size and up to eight (start block, block count) extents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fork {
    pub size: u64,
    pub blocks: u32,
    pub extents: [(u32, u32); 8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    Symlink,
}

/// A catalog folder or file record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub cnid: u32,
    pub kind: Kind,
    pub mode: u16,
    pub data: Fork,
}

pub struct Volume<'a, S: Source + ?Sized> {
    src: &'a S,
    block: u32,
    total: u32,
    hfsx: bool,
    catalog: Fork,
    node_size: usize,
    first_leaf: u32,
    total_nodes: u32,
    leaf_records: u32,
}

impl Fork {
    fn parse(b: &[u8], off: usize, vol_blocks: u32, block: u32) -> Result<Fork> {
        let f = field(b, off, 80, "fork")?;
        let mut fork = Fork {
            size: be64(f, 0)?,
            blocks: be32(f, 12)?,
            extents: [(0, 0); 8],
        };
        let mut sum: u64 = 0;
        let mut ended = false;
        for i in 0..8 {
            let (start, count) = (be32(f, 16 + 8 * i)?, be32(f, 20 + 8 * i)?);
            if count == 0 {
                if start != 0 {
                    return Err(Error::Malformed("empty extent with start"));
                }
                ended = true;
                continue;
            }
            if ended {
                return Err(Error::Malformed("extent after empty extent"));
            }
            if u64::from(start) + u64::from(count) > u64::from(vol_blocks) {
                return Err(Error::Size("extent outside volume"));
            }
            sum += u64::from(count);
            fork.extents[i] = (start, count);
        }
        if sum < u64::from(fork.blocks) {
            return Err(Error::Unsupported("extents overflow"));
        }
        if sum > u64::from(fork.blocks) {
            return Err(Error::Size("fork blocks"));
        }
        if fork.size > u64::from(fork.blocks) * u64::from(block) {
            return Err(Error::Size("fork logical size"));
        }
        Ok(fork)
    }
}

/// Record `i` of a node, after checking the offset table.
fn record(node: &[u8], i: usize, n: usize) -> Result<&[u8]> {
    let ns = node.len();
    let off = |k: usize| be16(node, ns - 2 * (k + 1)).map(usize::from);
    let (s, e) = (off(i)?, off(i + 1)?);
    if s < 14 || e < s || e > ns - 2 * (n + 1) {
        return Err(Error::Malformed("record offsets"));
    }
    Ok(&node[s..e])
}

/// Walk a validated name and compare with on-disk UTF-16BE units. HFS+ stores a POSIX
/// `:` as `/`; the query never contains `/` (see [`check_name`]).
fn name_eq(disk: &[u8], name: &str) -> bool {
    let mut i = 0;
    for u in name.encode_utf16() {
        let u = if u == u16::from(b':') {
            u16::from(b'/')
        } else {
            u
        };
        if i + 2 > disk.len() || u16::from_be_bytes([disk[i], disk[i + 1]]) != u {
            return false;
        }
        i += 2;
    }
    i == disk.len()
}

/// A path component that cannot leave its folder.
pub fn check_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(Error::Escape("empty path component"));
    }
    if name == "." || name == ".." {
        return Err(Error::Escape("dot path component"));
    }
    if name.contains('/') {
        return Err(Error::Escape("slash in path component"));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(Error::Escape("control character in name"));
    }
    if name.encode_utf16().count() > 255 {
        return Err(Error::Size("name length"));
    }
    Ok(())
}

impl<'a, S: Source + ?Sized> Volume<'a, S> {
    pub fn open(src: &'a S) -> Result<Self> {
        if src.len() < HEADER_OFF + 512 {
            return Err(Error::Size("partition too small"));
        }
        let mut h = [0u8; 512];
        src.read_at(HEADER_OFF, &mut h)?;
        let hfsx = match (&h[..2], be16(&h, 2)?) {
            (b"H+", 4) => false,
            (b"HX", 5) => true,
            (b"H+", _) | (b"HX", _) => return Err(Error::Unsupported("hfs+ version")),
            (b"BD", _) => return Err(Error::Unsupported("hfs standard volume")),
            _ => return Err(Error::Unsupported("filesystem")),
        };
        let attr = be32(&h, 4)?;
        if attr & JOURNALED != 0 {
            return Err(Error::Unsupported("journaled volume"));
        }
        if attr & UNMOUNTED == 0 || attr & INCONSISTENT != 0 {
            return Err(Error::Unsupported("volume not cleanly unmounted"));
        }
        let block = be32(&h, 40)?;
        let total = be32(&h, 44)?;
        if !block.is_power_of_two() || !(512..=65536).contains(&block) {
            return Err(Error::Malformed("block size"));
        }
        if u64::from(total) * u64::from(block) > src.len() {
            return Err(Error::Size("volume larger than disk"));
        }
        if be32(&h, 48)? > total {
            return Err(Error::Size("free blocks"));
        }
        let catalog = Fork::parse(&h, 272, total, block)?;
        let mut v = Volume {
            src,
            block,
            total,
            hfsx,
            catalog,
            node_size: 512,
            first_leaf: 0,
            total_nodes: 1,
            leaf_records: 0,
        };
        if catalog.size < 512 {
            return Err(Error::Size("catalog file"));
        }
        let mut first = [0u8; 512];
        v.read_fork(&catalog, 0, &mut first)?;
        let ns = usize::from(be16(&first, 32)?);
        if !ns.is_power_of_two() || !(512..=32768).contains(&ns) {
            return Err(Error::Malformed("catalog node size"));
        }
        if ns > MAX_NODE {
            return Err(Error::Unsupported("catalog node size"));
        }
        v.node_size = ns;
        let mut node = [0u8; MAX_NODE];
        let node = &mut node[..ns];
        v.read_fork(&catalog, 0, node)?;
        if node[8] != 1 || be16(node, 10)? != 3 {
            return Err(Error::Malformed("catalog header node"));
        }
        let hr = record(node, 0, 3)?;
        if hr.len() < 106 {
            return Err(Error::Malformed("catalog header record"));
        }
        let depth = be16(hr, 0)?;
        v.leaf_records = be32(hr, 6)?;
        v.first_leaf = be32(hr, 10)?;
        v.total_nodes = be32(hr, 22)?;
        let key_cmp = hr[37];
        if be32(hr, 38)? & BIG_KEYS == 0 {
            return Err(Error::Unsupported("catalog without big keys"));
        }
        if hfsx && key_cmp != 0xbc && key_cmp != 0xcf {
            return Err(Error::Malformed("hfsx key compare type"));
        }
        if u64::from(v.total_nodes) * ns as u64 > catalog.size {
            return Err(Error::Size("catalog nodes"));
        }
        if depth == 0 || v.leaf_records == 0 || v.first_leaf == 0 || v.first_leaf >= v.total_nodes {
            return Err(Error::Malformed("empty catalog"));
        }
        Ok(v)
    }

    pub fn is_hfsx(&self) -> bool {
        self.hfsx
    }

    pub fn block_size(&self) -> u32 {
        self.block
    }

    /// Bytes `[off, off + buf.len())` of a fork, which must lie within its logical size.
    pub fn read_fork(&self, f: &Fork, off: u64, buf: &mut [u8]) -> Result<()> {
        let end = off
            .checked_add(buf.len() as u64)
            .ok_or(Error::Size("fork read"))?;
        if end > f.size {
            return Err(Error::Size("fork read"));
        }
        let bs = u64::from(self.block);
        let (mut pos, mut out) = (off, 0usize);
        let mut ext_start = 0u64; // fork offset of the current extent
        for &(start, count) in &f.extents {
            let ext_len = u64::from(count) * bs;
            while out < buf.len() && pos < ext_start + ext_len {
                let within = pos - ext_start;
                let n = ((ext_len - within) as usize).min(buf.len() - out);
                let disk = u64::from(start) * bs + within;
                debug_assert!(u64::from(start) + u64::from(count) <= u64::from(self.total));
                self.src.read_at(disk, &mut buf[out..out + n])?;
                out += n;
                pos += n as u64;
            }
            ext_start += ext_len;
        }
        if out != buf.len() {
            return Err(Error::Size("fork read"));
        }
        Ok(())
    }

    /// Call `f(parent, name_utf16be, record_data)` for every catalog leaf record, in chain
    /// order, checking the chain and the record count. `f` returning `Ok(false)` stops.
    fn scan(&self, mut f: impl FnMut(u32, &[u8], &[u8]) -> Result<bool>) -> Result<()> {
        let mut buf = [0u8; MAX_NODE];
        let node = &mut buf[..self.node_size];
        let (mut n, mut prev, mut seen, mut records) = (self.first_leaf, 0u32, 0u32, 0u32);
        while n != 0 {
            if n >= self.total_nodes {
                return Err(Error::Size("leaf node number"));
            }
            seen += 1;
            if seen > self.total_nodes {
                return Err(Error::Malformed("leaf chain loop"));
            }
            self.read_fork(&self.catalog, u64::from(n) * self.node_size as u64, node)?;
            if node[8] != 0xff || node[9] != 1 {
                return Err(Error::Malformed("leaf node kind"));
            }
            if be32(node, 4)? != prev {
                return Err(Error::Malformed("leaf chain back link"));
            }
            let count = usize::from(be16(node, 10)?);
            for i in 0..count {
                let r = record(node, i, count)?;
                let klen = usize::from(be16(r, 0)?);
                let nlen = usize::from(be16(r, 6)?);
                if klen < 6 || nlen > 255 || klen != 6 + 2 * nlen || 2 + klen + 2 > r.len() {
                    return Err(Error::Malformed("catalog key"));
                }
                records += 1;
                if !f(be32(r, 2)?, &r[8..8 + 2 * nlen], &r[2 + klen..])? {
                    return Ok(());
                }
            }
            prev = n;
            n = be32(node, 0)?;
        }
        if records != self.leaf_records {
            return Err(Error::Size("leaf record count"));
        }
        Ok(())
    }

    fn entry(&self, d: &[u8]) -> Result<Option<Entry>> {
        let ty = be16(d, 0)?;
        match ty {
            1 => {
                if d.len() < 88 {
                    return Err(Error::Size("folder record"));
                }
                let mode = be16(d, 42)?;
                if mode & S_IFMT != 0 && mode & S_IFMT != S_IFDIR {
                    return Err(Error::Malformed("folder mode"));
                }
                Ok(Some(Entry {
                    cnid: be32(d, 8)?,
                    kind: Kind::Folder,
                    mode,
                    data: Fork::default(),
                }))
            }
            2 => {
                if d.len() < 248 {
                    return Err(Error::Size("file record"));
                }
                let mode = be16(d, 42)?;
                let (ftype, creator) = (
                    field(d, 48, 4, "finder info")?,
                    field(d, 52, 4, "finder info")?,
                );
                if (ftype == b"hlnk" && creator == b"hfs+")
                    || (ftype == b"fdrp" && creator == b"MACS")
                {
                    return Err(Error::Unsupported("hard link"));
                }
                if d[41] & UF_COMPRESSED != 0 {
                    return Err(Error::Unsupported("compressed file"));
                }
                let kind = match mode & S_IFMT {
                    0 | S_IFREG => Kind::File,
                    S_IFLNK => Kind::Symlink,
                    _ => return Err(Error::Unsupported("special file")),
                };
                Ok(Some(Entry {
                    cnid: be32(d, 8)?,
                    kind,
                    mode,
                    data: Fork::parse(d, 88, self.total, self.block)?,
                }))
            }
            3 | 4 => Ok(None),
            _ => Err(Error::Malformed("catalog record type")),
        }
    }

    /// The record named `name` in folder `parent`. Fails if absent or present twice.
    pub fn child(&self, parent: u32, name: &str) -> Result<Entry> {
        check_name(name)?;
        let mut found: Option<Entry> = None;
        let mut err = None;
        self.scan(|p, n, d| {
            if p == parent && name_eq(n, name) {
                match self.entry(d) {
                    Ok(Some(e)) if found.is_none() => found = Some(e),
                    Ok(Some(_)) => {
                        err = Some(Error::Malformed("duplicate catalog key"));
                        return Ok(false);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        err = Some(e);
                        return Ok(false);
                    }
                }
            }
            Ok(true)
        })?;
        if let Some(e) = err {
            return Err(e);
        }
        found.ok_or(Error::NotFound("no such file"))
    }

    /// Call `f(name_utf16be, entry)` for each folder or file directly in `parent`.
    pub fn children(
        &self,
        parent: u32,
        mut f: impl FnMut(&[u8], &Entry) -> Result<()>,
    ) -> Result<()> {
        self.scan(|p, n, d| {
            if p == parent {
                if let Some(e) = self.entry(d)? {
                    f(n, &e)?;
                }
            }
            Ok(true)
        })
    }

    /// Resolve `path` component by component from `start`. Every component is checked with
    /// [`check_name`]; a symbolic link anywhere on the path is refused as an escape.
    pub fn resolve(&self, start: u32, path: &[&str]) -> Result<Entry> {
        let mut cur = Entry {
            cnid: start,
            kind: Kind::Folder,
            mode: S_IFDIR,
            data: Fork::default(),
        };
        for name in path {
            if cur.kind != Kind::Folder {
                return Err(Error::NotFound("not a folder"));
            }
            cur = self.child(cur.cnid, name)?;
            if cur.kind == Kind::Symlink {
                return Err(Error::Escape("symbolic link"));
            }
        }
        Ok(cur)
    }

    /// The whole data fork of a regular file, copied into `buf`.
    pub fn read_file<'b>(&self, e: &Entry, buf: &'b mut [u8]) -> Result<&'b [u8]> {
        if e.kind != Kind::File {
            return Err(Error::NotFound("not a file"));
        }
        let n = usize::try_from(e.data.size).map_err(|_| Error::Capacity("file"))?;
        if n > buf.len() {
            return Err(Error::Capacity("file"));
        }
        self.read_fork(&e.data, 0, &mut buf[..n])?;
        Ok(&buf[..n])
    }
}
