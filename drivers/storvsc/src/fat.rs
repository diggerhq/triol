//! Read-only FAT32 (Microsoft FAT specification, public): BPB checks, cluster chains with
//! bounds and loop checks, 8.3 path lookup and streaming file reads. Long names are skipped
//! (a path component must be 8.3); FAT12/16 are reported unsupported.

use crate::{get_u16, get_u32, BlockDevice, Error};

const EOC_MIN: u32 = 0x0fff_fff8;
const BAD: u32 = 0x0fff_fff7;
const ATTR_LFN: u8 = 0x0f;
const ATTR_VOLUME: u8 = 0x08;
const ATTR_DIR: u8 = 0x10;
/// Bound on the clusters walked in one directory.
const MAX_DIR_CLUSTERS: u32 = 4096;
const SECTOR: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: [u8; 11],
    pub first_cluster: u32,
    pub size: u32,
    pub dir: bool,
}

pub struct Fat32<'a> {
    dev: &'a mut dyn BlockDevice,
    spc: u32,
    fat_start: u64,
    fat_sectors: u64,
    data_start: u64,
    clusters: u32,
    root: u32,
    cached: Option<u64>,
    fat_buf: [u8; SECTOR],
}

/// `KERNEL.ELF` -> `KERNEL  ELF`. Components that are not plain 8.3 are unsupported.
pub fn short_name(s: &str) -> Result<[u8; 11], Error> {
    let b = s.as_bytes();
    let (base, ext) = match b.iter().rposition(|&c| c == b'.') {
        Some(i) => (&b[..i], &b[i + 1..]),
        None => (b, &b[b.len()..]),
    };
    if base.is_empty() || base.len() > 8 || ext.len() > 3 {
        return Err(Error::Unsupported("fat_long_name"));
    }
    let mut n = [b' '; 11];
    for (i, &c) in base.iter().enumerate() {
        n[i] = fat_char(c)?;
    }
    for (i, &c) in ext.iter().enumerate() {
        n[8 + i] = fat_char(c)?;
    }
    Ok(n)
}

fn fat_char(c: u8) -> Result<u8, Error> {
    let c = c.to_ascii_uppercase();
    if c.is_ascii_alphanumeric() || b"$%'-_@~`!(){}^#&".contains(&c) {
        Ok(c)
    } else {
        Err(Error::Unsupported("fat_long_name"))
    }
}

impl<'a> Fat32<'a> {
    pub fn open(dev: &'a mut dyn BlockDevice) -> Result<Self, Error> {
        if dev.block_size() as usize != SECTOR {
            return Err(Error::Unsupported("fat_block_size"));
        }
        let mut b = [0u8; SECTOR];
        dev.read(0, &mut b)?;
        if b[510] != 0x55 || b[511] != 0xaa {
            return Err(Error::Corrupt("fat: no boot signature"));
        }
        if get_u16(&b, 11) as usize != SECTOR {
            return Err(Error::Unsupported("fat_sector_size"));
        }
        let spc = b[13] as u32;
        let rsvd = get_u16(&b, 14) as u64;
        let nfats = b[16] as u64;
        if spc == 0 || !spc.is_power_of_two() || rsvd == 0 || nfats == 0 {
            return Err(Error::Corrupt("fat: bpb"));
        }
        if get_u16(&b, 17) != 0 || get_u16(&b, 22) != 0 {
            return Err(Error::Unsupported("fat12_16"));
        }
        let tot = match get_u16(&b, 19) {
            0 => get_u32(&b, 32) as u64,
            n => n as u64,
        };
        let fat_sectors = get_u32(&b, 36) as u64;
        let root = get_u32(&b, 44);
        let data_start = rsvd + nfats * fat_sectors;
        if fat_sectors == 0 || data_start >= tot {
            return Err(Error::Corrupt("fat: layout"));
        }
        if tot > dev.blocks() {
            return Err(Error::Corrupt("fat: larger than partition"));
        }
        let clusters = ((tot - data_start) / spc as u64).min(0x0fff_fff0) as u32;
        if clusters < 65525 {
            return Err(Error::Unsupported("fat12_16"));
        }
        if fat_sectors * (SECTOR as u64 / 4) < clusters as u64 + 2 {
            return Err(Error::Corrupt("fat: table too small"));
        }
        let f = Fat32 {
            dev,
            spc,
            fat_start: rsvd,
            fat_sectors,
            data_start,
            clusters,
            root,
            cached: None,
            fat_buf: [0; SECTOR],
        };
        f.cluster_ok(root)?;
        Ok(f)
    }

    fn cluster_ok(&self, c: u32) -> Result<(), Error> {
        if c < 2 || c - 2 >= self.clusters {
            return Err(Error::Corrupt("fat: cluster out of range"));
        }
        Ok(())
    }

    /// Next cluster in the chain, `None` at end of chain.
    fn next(&mut self, c: u32) -> Result<Option<u32>, Error> {
        self.cluster_ok(c)?;
        let off = c as u64 * 4;
        let sec = off / SECTOR as u64;
        if sec >= self.fat_sectors {
            return Err(Error::Corrupt("fat: entry outside table"));
        }
        if self.cached != Some(sec) {
            self.cached = None;
            self.dev.read(self.fat_start + sec, &mut self.fat_buf)?;
            self.cached = Some(sec);
        }
        let v = get_u32(&self.fat_buf, (off % SECTOR as u64) as usize) & 0x0fff_ffff;
        if v >= EOC_MIN {
            return Ok(None);
        }
        if v == BAD {
            return Err(Error::Corrupt("fat: bad cluster in chain"));
        }
        self.cluster_ok(v)?;
        Ok(Some(v))
    }

    fn read_sector(&mut self, c: u32, i: u32, out: &mut [u8; SECTOR]) -> Result<(), Error> {
        self.cluster_ok(c)?;
        let lba = self.data_start + (c as u64 - 2) * self.spc as u64 + i as u64;
        self.dev.read(lba, out)
    }

    fn find_in(&mut self, dir: u32, name: &[u8; 11]) -> Result<Entry, Error> {
        let mut c = dir;
        let mut s = [0u8; SECTOR];
        for _ in 0..MAX_DIR_CLUSTERS {
            for i in 0..self.spc {
                self.read_sector(c, i, &mut s)?;
                for e in s.chunks_exact(32) {
                    match e[0] {
                        0 => return Err(Error::NotFound),
                        0xe5 => continue,
                        _ => {}
                    }
                    let attr = e[11];
                    if attr & ATTR_LFN == ATTR_LFN || attr & ATTR_VOLUME != 0 {
                        continue;
                    }
                    if &e[0..11] == name {
                        let mut n = [0u8; 11];
                        n.copy_from_slice(&e[0..11]);
                        return Ok(Entry {
                            name: n,
                            first_cluster: (get_u16(e, 20) as u32) << 16 | get_u16(e, 26) as u32,
                            size: get_u32(e, 28),
                            dir: attr & ATTR_DIR != 0,
                        });
                    }
                }
            }
            match self.next(c)? {
                Some(n) => c = n,
                None => return Err(Error::NotFound),
            }
        }
        Err(Error::Corrupt("fat: directory chain too long"))
    }

    /// Look up a `/`-separated path of 8.3 components from the root.
    pub fn lookup(&mut self, path: &str) -> Result<Entry, Error> {
        let mut cur = Entry {
            name: *b"/          ",
            first_cluster: self.root,
            size: 0,
            dir: true,
        };
        for comp in path.split('/').filter(|c| !c.is_empty()) {
            if !cur.dir {
                return Err(Error::NotFound);
            }
            if cur.first_cluster == 0 {
                return Err(Error::Corrupt("fat: directory without clusters"));
            }
            cur = self.find_in(cur.first_cluster, &short_name(comp)?)?;
        }
        Ok(cur)
    }

    /// Stream the file's bytes to `sink`. The chain must cover exactly the file size.
    pub fn read_file(&mut self, e: &Entry, sink: &mut dyn FnMut(&[u8])) -> Result<u64, Error> {
        if e.dir {
            return Err(Error::NotFound);
        }
        let mut left = e.size as u64;
        if left == 0 {
            return Ok(0);
        }
        let mut c = e.first_cluster;
        let mut s = [0u8; SECTOR];
        loop {
            for i in 0..self.spc {
                self.read_sector(c, i, &mut s)?;
                let n = left.min(SECTOR as u64) as usize;
                sink(&s[..n]);
                left -= n as u64;
                if left == 0 {
                    break;
                }
            }
            let nx = self.next(c)?;
            match (left, nx) {
                (0, None) => return Ok(e.size as u64),
                (0, Some(_)) => return Err(Error::Corrupt("fat: chain longer than file")),
                (_, None) => return Err(Error::Corrupt("fat: chain shorter than file")),
                (_, Some(n)) => c = n,
            }
        }
    }
}
