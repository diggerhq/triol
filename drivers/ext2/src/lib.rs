//! One-group ext2 probe for trusted, disposable, exclusively owned images.
#![no_std]
#![forbid(unsafe_code)]
use tirol_virtio::{BlockIo, SECTOR};
const BS: usize = 4096;
const DIRECT: usize = 8;
pub const MAX_FILE: usize = DIRECT * BS;
type Pointers = [u32; DIRECT];
const SECTORS: u64 = (BS / SECTOR) as u64;
type Block = [u8; BS];
#[derive(Debug, PartialEq)]
pub enum Error {
    Device(tirol_virtio::blk::Error),
    Layout,
    Inode,
    Directory,
    Missing,
    Exists,
    Full,
    Length,
    ReadOnly,
}
type Result<T> = core::result::Result<T, Error>;

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

fn half(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn read(dev: &mut impl BlockIo, n: u32, b: &mut Block) -> Result<()> {
    dev.read(u64::from(n) * SECTORS, b).map_err(Error::Device)
}

fn allocated(map: &Block, n: u32) -> bool {
    map[n as usize / 8] & (1 << (n % 8)) != 0
}

fn record_bounds(rest: &[u8]) -> Result<(usize, usize)> {
    if rest.len() < 8 {
        return Err(Error::Directory);
    }
    let span = half(rest, 4) as usize;
    let end = 8 + rest[6] as usize;
    if span < end || span & 3 != 0 || span > rest.len() {
        return Err(Error::Directory);
    }
    Ok((span, end))
}

struct Layout {
    blocks: u32,
    inodes: u32,
    data: u32,
    used: Block,
    live: Block,
}

impl Layout {
    fn load(dev: &mut impl BlockIo) -> Result<Self> {
        let mut b = [0; BS];
        read(dev, 0, &mut b)?;
        let s = &b[1024..];
        let blocks = word(s, 4);
        let inodes = word(s, 0);
        // Dynamic revision, clean, 4KiB, no optional features except directory file types.
        if half(s, 56) != 0xef53
            || half(s, 58) != 1
            || word(s, 76) != 1
            || half(s, 88) != 256
            || word(s, 20) != 0
            || word(s, 24) != 2
            || word(s, 28) != 2
            || word(s, 92) != 0
            || word(s, 96) != 2
            || word(s, 100) != 0
            || !(12..=32768).contains(&inodes)
            || word(s, 40) != inodes
            || word(s, 32) > 32768
            || blocks > word(s, 32)
            || u64::from(blocks) * SECTORS != dev.sectors()
        {
            return Err(Error::Layout);
        }
        read(dev, 1, &mut b)?;
        // Restrict both bitmaps and the entire inode table to a known contiguous prefix.
        let data = 4 + inodes.div_ceil(16);
        if word(&b, 0) != 2 || word(&b, 4) != 3 || word(&b, 8) != 4 || data >= blocks {
            return Err(Error::Layout);
        }
        let mut used = [0; BS];
        let mut live = [0; BS];
        read(dev, 2, &mut used)?;
        read(dev, 3, &mut live)?;
        Ok(Self {
            blocks,
            inodes,
            data,
            used,
            live,
        })
    }

    fn inode_record(&self, dev: &mut impl BlockIo, n: u32) -> Result<[u8; 256]> {
        if n == 0 || n > self.inodes || !allocated(&self.live, n - 1) {
            return Err(Error::Inode);
        }
        let mut b = [0; BS];
        read(dev, 4 + (n - 1) / 16, &mut b)?;
        let start = ((n - 1) % 16) as usize * 256;
        Ok(b[start..start + 256].try_into().unwrap())
    }

    fn inode(&self, dev: &mut impl BlockIo, n: u32, kind: u16) -> Result<(Pointers, usize)> {
        let i = &self.inode_record(dev, n)?[..];
        let size = word(i, 4) as usize;
        let count = size.div_ceil(BS);
        if half(i, 0) & 0xf000 != kind
            || size > MAX_FILE
            || (kind == 0x4000 && size != BS)
            || word(i, 20) != 0
            || word(i, 28) != (count as u32) * SECTORS as u32
            || word(i, 32) != 0
            || i[40 + 4 * count..100].iter().any(|&v| v != 0)
            || word(i, 104) != 0
            || word(i, 108) != 0
        {
            return Err(Error::Inode);
        }
        let mut blocks = [0; DIRECT];
        for index in 0..count {
            let block = word(i, 40 + 4 * index);
            if !(self.data..self.blocks).contains(&block)
                || !allocated(&self.used, block)
                || blocks[..index].contains(&block)
            {
                return Err(Error::Inode);
            }
            blocks[index] = block;
        }
        Ok((blocks, size))
    }

    fn root(&self, dev: &mut impl BlockIo) -> Result<u32> {
        let (blocks, _) = self.inode(dev, 2, 0x4000)?;
        Ok(blocks[0])
    }

    fn lookup(&self, dev: &mut impl BlockIo, name: &[u8]) -> Result<(u32, Pointers, usize)> {
        let root = self.root(dev)?;
        if name.is_empty() || name.contains(&b'/') || name.contains(&0) {
            return Err(Error::Directory);
        }
        let mut b = [0; BS];
        read(dev, root, &mut b)?;
        let mut rest = &b[..];
        let mut found = None;
        while !rest.is_empty() {
            let (span, end) = record_bounds(rest)?;
            let n = word(rest, 0);
            if n != 0 && &rest[8..end] == name {
                if n < 11 || rest[7] != 1 || found.is_some() {
                    return Err(Error::Directory);
                }
                found = Some(n);
            }
            rest = &rest[span..];
        }
        let ino = found.ok_or(Error::Missing)?;
        let file = self.inode(dev, ino, 0x8000)?;
        if file.0.contains(&root) {
            return Err(Error::Inode);
        }
        Ok((ino, file.0, file.1))
    }
}

/// Read an existing root file. The buffer must match the on-disk length.
pub fn read_file(dev: &mut impl BlockIo, name: &[u8], out: &mut [u8]) -> Result<()> {
    read_into(dev, name, out, true).map(|_| ())
}

/// Load a complete root file and return its size. Leave any unused suffix alone.
pub fn load_file(dev: &mut impl BlockIo, name: &[u8], out: &mut [u8]) -> Result<usize> {
    read_into(dev, name, out, false)
}

fn read_into(dev: &mut impl BlockIo, name: &[u8], out: &mut [u8], exact: bool) -> Result<usize> {
    let (_, blocks, len) = Layout::load(dev)?.lookup(dev, name)?;
    if out.len() < len || (exact && out.len() != len) {
        return Err(Error::Length);
    }
    let mut b = [0; BS];
    for (chunk, block) in out[..len].chunks_mut(BS).zip(blocks) {
        read(dev, block, &mut b)?;
        chunk.copy_from_slice(&b[..chunk.len()]);
    }
    Ok(len)
}

/// Overwrite file contents only. A flush failure leaves durability unknown.
pub fn overwrite(dev: &mut impl BlockIo, name: &[u8], bytes: &[u8]) -> Result<()> {
    if dev.read_only() {
        return Err(Error::ReadOnly);
    }
    let (_, blocks, len) = Layout::load(dev)?.lookup(dev, name)?;
    if len != bytes.len() {
        return Err(Error::Length);
    }
    if len == 0 {
        return Ok(());
    }
    let mut b = [0; BS];
    for (chunk, block) in bytes.chunks(BS).zip(blocks) {
        if chunk.len() < BS {
            read(dev, block, &mut b)?;
        }
        b[..chunk.len()].copy_from_slice(chunk);
        dev.write(u64::from(block) * SECTORS, &b)
            .map_err(Error::Device)?;
    }
    dev.flush().map_err(Error::Device)
}

mod create;
pub use create::{create_file, replace_file};

mod driver;
pub use driver::Ext2;
