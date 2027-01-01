//! UDIF disk images, read-only subset: the `koly` trailer, the XML resource plist, one
//! `blkx` (`mish`) table describing the whole disk, and chunks of type raw (1), zero fill (0)
//! and ignored (2, read as zeros), with comments (0x7ffffffe) and the terminator
//! (0xffffffff). Everything else is refused: compressed chunks (ADC, zlib, bzip2, LZFSE,
//! LZMA), encrypted images (`encrcdsa`/`cdsaencr`), segmented images, resource forks,
//! partition maps (more than one `blkx`), and checksum types other than none (0) and CRC-32 (2).
//!
//! Layout facts come from public descriptions of the format (see PROVENANCE.json); fields
//! are big-endian. A [`Udif`] maps logical disk bytes to image bytes; it never copies the
//! whole disk.
use crate::bytes::{be32, be64, field, Crc32, Source};
use crate::plist::{Kind, Plist};
use crate::{Error, Result};

pub const SECTOR: u64 = 512;
pub const KOLY_LEN: usize = 512;
/// Most chunks one `mish` table may hold.
pub const MAX_CHUNKS: usize = 256;
/// Largest XML resource plist accepted.
pub const MAX_XML: usize = 64 * 1024;
const MISH_HEADER: usize = 204;
const CHUNK_LEN: usize = 40;
const MISH_CAP: usize = MISH_HEADER + MAX_CHUNKS * CHUNK_LEN;

const T_ZERO: u32 = 0;
const T_RAW: u32 = 1;
const T_IGNORE: u32 = 2;
const T_COMMENT: u32 = 0x7fff_fffe;
const T_END: u32 = 0xffff_ffff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkKind {
    Zero,
    Raw,
}

/// One run of sectors: `[start, start + count)` on the disk.
#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub kind: ChunkKind,
    pub start: u64,
    pub count: u64,
    /// Absolute image offset of a raw chunk's bytes.
    pub image_off: u64,
}

/// A validated image: the disk it describes, readable through [`Source`].
pub struct Udif<'a, S: Source + ?Sized> {
    img: &'a S,
    chunks: [Chunk; MAX_CHUNKS],
    n: usize,
    sectors: u64,
}

fn checksum(buf: &[u8], off: usize) -> Result<Option<u32>> {
    let ty = be32(buf, off)?;
    let bits = be32(buf, off + 4)?;
    match (ty, bits) {
        (0, _) => Ok(None),
        (2, 32) => Ok(Some(be32(buf, off + 8)?)),
        (2, _) => Err(Error::Malformed("crc32 checksum size")),
        _ => Err(Error::Unsupported("checksum type")),
    }
}

fn crc_range<S: Source + ?Sized>(img: &S, off: u64, len: u64) -> Result<u32> {
    let mut c = Crc32::new();
    let mut buf = [0u8; 4096];
    let mut done = 0;
    while done < len {
        let n = (len - done).min(buf.len() as u64) as usize;
        img.read_at(off + done, &mut buf[..n])?;
        c.update(&buf[..n]);
        done += n as u64;
    }
    Ok(c.finish())
}

impl<'a, S: Source + ?Sized> Udif<'a, S> {
    /// Validate `img` as a supported UDIF image. `xml` is scratch for the resource plist.
    pub fn open(img: &'a S, xml: &mut [u8]) -> Result<Self> {
        let len = img.len();
        let mut head = [0u8; 8];
        if len >= 8 {
            img.read_at(0, &mut head)?;
            if &head == b"encrcdsa" {
                return Err(Error::Unsupported("encrypted image"));
            }
        }
        if len < KOLY_LEN as u64 {
            return Err(Error::Unsupported("no koly trailer"));
        }
        let mut k = [0u8; KOLY_LEN];
        img.read_at(len - KOLY_LEN as u64, &mut k)?;
        if &k[..8] == b"cdsaencr" {
            return Err(Error::Unsupported("encrypted image"));
        }
        if &k[..4] != b"koly" {
            return Err(Error::Unsupported("no koly trailer"));
        }
        if be32(&k, 4)? != 4 {
            return Err(Error::Unsupported("koly version"));
        }
        if be32(&k, 8)? != KOLY_LEN as u32 {
            return Err(Error::Size("koly header size"));
        }
        let body = len - KOLY_LEN as u64;
        let running = be64(&k, 16)?;
        let (df_off, df_len) = (be64(&k, 24)?, be64(&k, 32)?);
        let (rf_off, rf_len) = (be64(&k, 40)?, be64(&k, 48)?);
        let (seg_n, seg_count) = (be32(&k, 56)?, be32(&k, 60)?);
        let (xml_off, xml_len) = (be64(&k, 216)?, be64(&k, 224)?);
        let sectors = be64(&k, 492)?;
        if seg_count > 1 || seg_n > 1 || running != 0 {
            return Err(Error::Unsupported("segmented image"));
        }
        if rf_len != 0 || rf_off != 0 {
            return Err(Error::Unsupported("resource fork"));
        }
        let within = |o: u64, l: u64| o.checked_add(l).is_some_and(|e| e <= body);
        if !within(df_off, df_len) {
            return Err(Error::Size("data fork"));
        }
        if xml_len == 0 {
            return Err(Error::Unsupported("no xml plist"));
        }
        if !within(xml_off, xml_len) {
            return Err(Error::Size("xml plist"));
        }
        if xml_off < df_off + df_len && df_off < xml_off + xml_len {
            return Err(Error::Size("xml overlaps data fork"));
        }
        if xml_len > MAX_XML as u64 || xml_len > xml.len() as u64 {
            return Err(Error::Capacity("xml plist"));
        }
        if let Some(want) = checksum(&k, 80)? {
            if crc_range(img, df_off, df_len)? != want {
                return Err(Error::Checksum("data fork"));
            }
        }
        let xml = &mut xml[..xml_len as usize];
        img.read_at(xml_off, xml)?;
        let plist = Plist::parse(xml)?;
        let blkx = plist
            .root()
            .get("resource-fork")
            .and_then(|r| r.get("blkx"))
            .filter(|b| b.kind() == Kind::Array)
            .ok_or(Error::Malformed("no blkx table"))?;
        let mut parts = blkx.items();
        let part = parts.next().ok_or(Error::Malformed("no blkx table"))?.1;
        if parts.next().is_some() {
            return Err(Error::Unsupported("partition map"));
        }
        let mut mish = [0u8; MISH_CAP];
        let mish = match part.get("Data") {
            Some(d) => d.data(&mut mish).map_err(|e| match e {
                Error::Capacity(_) => Error::Capacity("blkx chunks"),
                e => e,
            })?,
            None => return Err(Error::Malformed("blkx without Data")),
        };
        let mut u = Udif {
            img,
            chunks: [Chunk {
                kind: ChunkKind::Zero,
                start: 0,
                count: 0,
                image_off: 0,
            }; MAX_CHUNKS],
            n: 0,
            sectors,
        };
        u.load_mish(mish, df_off, df_len)?;
        Ok(u)
    }

    fn load_mish(&mut self, m: &[u8], df_off: u64, df_len: u64) -> Result<()> {
        if field(m, 0, 4, "mish")? != b"mish" {
            return Err(Error::Malformed("mish signature"));
        }
        if be32(m, 4)? != 1 {
            return Err(Error::Unsupported("mish version"));
        }
        let (first, count, data_off) = (be64(m, 8)?, be64(m, 16)?, be64(m, 24)?);
        if first != 0 || count != self.sectors {
            return Err(Error::Size("blkx sectors"));
        }
        let nchunks = be32(m, 200)? as usize;
        if m.len() != MISH_HEADER + nchunks * CHUNK_LEN {
            return Err(Error::Size("mish length"));
        }
        let crc = checksum(m, 64)?;
        let mut next = 0u64; // next expected sector
        let mut ended = false;
        for i in 0..nchunks {
            let c = &m[MISH_HEADER + i * CHUNK_LEN..][..CHUNK_LEN];
            let (ty, start, cnt) = (be32(c, 0)?, be64(c, 8)?, be64(c, 16)?);
            let (coff, clen) = (be64(c, 24)?, be64(c, 32)?);
            if ended {
                return Err(Error::Malformed("chunk after terminator"));
            }
            let kind = match ty {
                T_COMMENT => continue,
                T_END => {
                    if start != count || cnt != 0 {
                        return Err(Error::Size("terminator"));
                    }
                    ended = true;
                    continue;
                }
                T_RAW => ChunkKind::Raw,
                T_ZERO | T_IGNORE => ChunkKind::Zero,
                0x8000_0004..=0x8000_0008 => return Err(Error::Unsupported("compressed chunk")),
                _ => return Err(Error::Unsupported("chunk type")),
            };
            if start != next || cnt == 0 {
                return Err(Error::Size("chunk sectors"));
            }
            next = start.checked_add(cnt).ok_or(Error::Size("chunk sectors"))?;
            if next > count {
                return Err(Error::Size("chunk sectors"));
            }
            let bytes = cnt.checked_mul(SECTOR).ok_or(Error::Size("chunk length"))?;
            let image_off = match kind {
                ChunkKind::Raw => {
                    if clen != bytes {
                        return Err(Error::Size("raw chunk length"));
                    }
                    let rel = data_off.checked_add(coff).ok_or(Error::Size("raw chunk"))?;
                    if rel.checked_add(clen).is_none_or(|e| e > df_len) {
                        return Err(Error::Size("raw chunk outside data fork"));
                    }
                    df_off + rel
                }
                ChunkKind::Zero => {
                    if clen != 0 {
                        return Err(Error::Size("zero chunk length"));
                    }
                    0
                }
            };
            if self.n == MAX_CHUNKS {
                return Err(Error::Capacity("blkx chunks"));
            }
            self.chunks[self.n] = Chunk {
                kind,
                start,
                count: cnt,
                image_off,
            };
            self.n += 1;
        }
        if !ended || next != count {
            return Err(Error::Size("chunks do not cover the disk"));
        }
        if let Some(want) = crc {
            let mut c = Crc32::new();
            let mut buf = [0u8; 4096];
            let mut off = 0;
            while off < self.len() {
                let n = (self.len() - off).min(buf.len() as u64) as usize;
                self.read_at(off, &mut buf[..n])?;
                c.update(&buf[..n]);
                off += n as u64;
            }
            if c.finish() != want {
                return Err(Error::Checksum("blkx"));
            }
        }
        Ok(())
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks[..self.n]
    }
}

impl<S: Source + ?Sized> Source for Udif<'_, S> {
    fn len(&self) -> u64 {
        self.sectors * SECTOR
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<()> {
        let end = off
            .checked_add(buf.len() as u64)
            .ok_or(Error::Size("read"))?;
        if end > self.len() {
            return Err(Error::Size("read"));
        }
        let mut pos = off;
        let mut out = 0usize;
        // Chunks are sorted and contiguous: find the first that ends after `pos`.
        let mut i = self
            .chunks()
            .partition_point(|c| (c.start + c.count) * SECTOR <= pos);
        while out < buf.len() {
            let c = self.chunks[i];
            let c_end = (c.start + c.count) * SECTOR;
            let n = ((c_end - pos) as usize).min(buf.len() - out);
            let dst = &mut buf[out..out + n];
            match c.kind {
                ChunkKind::Zero => dst.fill(0),
                ChunkKind::Raw => self
                    .img
                    .read_at(c.image_off + (pos - c.start * SECTOR), dst)?,
            }
            out += n;
            pos += n as u64;
            i += 1;
        }
        Ok(())
    }
}
