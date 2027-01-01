//! Read-only FAT32 reader for the EFI system partition (Microsoft FAT specification, 2005, and
//! UEFI 2.10 section 13.3). 8.3 names only; long-name entries are skipped.
//!
//! A file is read in two passes: the cluster chain is walked and checked against the directory
//! size first, and only then is any byte delivered. A chain that ends early, runs on, loops or
//! leaves the data area is an error before the first byte, so a short file is never returned
//! as data.

use crate::nvme::Error as IoError;
use crate::BlockIo;

const BUF: usize = 4096;
const EOC: u32 = 0x0fff_fff8;
const BAD: u32 = 0x0fff_fff7;
const ATTR_LFN: u8 = 0x0f;
const ATTR_VOLUME: u8 = 0x08;
pub const ATTR_DIR: u8 = 0x10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Io(IoError),
    NotFat,
    /// Sector size differs from the device block size.
    SectorSize,
    /// FAT12 or FAT16 (cluster count below 65525).
    NotFat32,
    /// The volume claims more sectors than its partition holds.
    Truncated,
    /// A cluster number outside the data area, free, or marked bad.
    BadCluster(u32),
    /// The chain ends after `have` clusters but the size needs `want`.
    ShortChain {
        have: u32,
        want: u32,
    },
    /// The chain is longer than the size needs (or loops).
    LongChain {
        want: u32,
    },
    NotFound,
    NotADirectory,
    IsADirectory,
    BadName,
}

impl From<IoError> for Error {
    fn from(e: IoError) -> Self {
        Error::Io(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fat32 {
    bps: usize,
    spc: u32,
    fat_start: u64,
    data_start: u64,
    clusters: u32,
    root: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: [u8; 11],
    pub attr: u8,
    pub cluster: u32,
    pub size: u32,
}

fn le16(b: &[u8], o: usize) -> u32 {
    u32::from(u16::from_le_bytes([b[o], b[o + 1]]))
}
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// `NAME.EXT` as the 11-byte padded upper-case directory form.
pub fn short_name(c: &[u8]) -> Result<[u8; 11], Error> {
    let mut n = [b' '; 11];
    let (base, ext) = match c.iter().position(|&x| x == b'.') {
        Some(i) => (&c[..i], &c[i + 1..]),
        None => (c, &c[..0]),
    };
    if base.is_empty() || base.len() > 8 || ext.len() > 3 || ext.contains(&b'.') {
        return Err(Error::BadName);
    }
    for (i, &x) in base.iter().chain(ext.iter()).enumerate() {
        if !(x.is_ascii_alphanumeric() || b"_-~$".contains(&x)) {
            return Err(Error::BadName);
        }
        let at = if i < base.len() {
            i
        } else {
            8 + i - base.len()
        };
        n[at] = x.to_ascii_uppercase();
    }
    Ok(n)
}

impl Fat32 {
    pub fn mount<D: BlockIo>(d: &mut D) -> Result<Self, Error> {
        let bs = d.block_size();
        let mut b = [0u8; BUF];
        d.read(0, &mut b[..bs])?;
        if !(b[0] == 0xeb || b[0] == 0xe9) || b[510] != 0x55 || b[511] != 0xaa {
            return Err(Error::NotFat);
        }
        let bps = le16(&b, 11) as usize;
        let spc = u32::from(b[13]);
        let reserved = le16(&b, 14);
        let nfats = u32::from(b[16]);
        let root_entries = le16(&b, 17);
        let tot16 = le16(&b, 19);
        let fat16 = le16(&b, 22);
        let tot32 = le32(&b, 32);
        let fat32 = le32(&b, 36);
        let root = le32(&b, 44);
        if bps != bs {
            return Err(Error::SectorSize);
        }
        if spc == 0 || !spc.is_power_of_two() || reserved == 0 || nfats == 0 {
            return Err(Error::NotFat);
        }
        if root_entries != 0 || fat16 != 0 || fat32 == 0 || tot16 != 0 {
            return Err(Error::NotFat32);
        }
        let total = u64::from(tot32);
        if total > d.blocks() {
            return Err(Error::Truncated);
        }
        let fat_start = u64::from(reserved);
        let data_start = fat_start + u64::from(nfats) * u64::from(fat32);
        if data_start >= total {
            return Err(Error::NotFat);
        }
        let clusters = ((total - data_start) / u64::from(spc)) as u32;
        if clusters < 65525 {
            return Err(Error::NotFat32);
        }
        // The FAT must hold an entry for every cluster.
        if u64::from(fat32) * bs as u64 / 4 < u64::from(clusters) + 2 {
            return Err(Error::NotFat);
        }
        let f = Fat32 {
            bps,
            spc,
            fat_start,
            data_start,
            clusters,
            root,
        };
        f.check_cluster(root)?;
        Ok(f)
    }

    fn check_cluster(&self, c: u32) -> Result<(), Error> {
        if c < 2 || c >= self.clusters + 2 {
            return Err(Error::BadCluster(c));
        }
        Ok(())
    }

    pub fn cluster_bytes(&self) -> u32 {
        self.spc * self.bps as u32
    }

    fn next<D: BlockIo>(&self, d: &mut D, c: u32) -> Result<u32, Error> {
        let off = u64::from(c) * 4;
        let sector = self.fat_start + off / self.bps as u64;
        let mut b = [0u8; BUF];
        d.read(sector, &mut b[..self.bps])?;
        Ok(le32(&b, (off % self.bps as u64) as usize) & 0x0fff_ffff)
    }

    /// Walk a chain from `first`, checking every link, for at most `max` clusters.
    /// Returns the chain length.
    fn chain_len<D: BlockIo>(&self, d: &mut D, first: u32, max: u32) -> Result<u32, Error> {
        let mut c = first;
        let mut n = 0u32;
        loop {
            self.check_cluster(c)?;
            n += 1;
            let nx = self.next(d, c)?;
            if nx >= EOC {
                return Ok(n);
            }
            if nx == BAD || nx == 0 {
                return Err(Error::BadCluster(nx));
            }
            if n >= max {
                return Err(Error::LongChain { want: max });
            }
            c = nx;
        }
    }

    fn cluster_lba(&self, c: u32) -> u64 {
        self.data_start + u64::from(c - 2) * u64::from(self.spc)
    }

    /// Call `f` for each entry of the directory starting at `cluster` until it returns true.
    fn scan<D: BlockIo>(
        &self,
        d: &mut D,
        cluster: u32,
        mut f: impl FnMut(&Entry) -> bool,
    ) -> Result<Option<Entry>, Error> {
        let mut c = cluster;
        let mut b = [0u8; BUF];
        for _ in 0..self.clusters {
            self.check_cluster(c)?;
            for s in 0..u64::from(self.spc) {
                d.read(self.cluster_lba(c) + s, &mut b[..self.bps])?;
                for e in b[..self.bps].chunks(32) {
                    if e[0] == 0 {
                        return Ok(None);
                    }
                    if e[0] == 0xe5 || e[11] == ATTR_LFN || e[11] & ATTR_VOLUME != 0 {
                        continue;
                    }
                    let mut name = [0u8; 11];
                    name.copy_from_slice(&e[..11]);
                    let ent = Entry {
                        name,
                        attr: e[11],
                        cluster: (le16(e, 20) << 16) | le16(e, 26),
                        size: le32(e, 28),
                    };
                    if f(&ent) {
                        return Ok(Some(ent));
                    }
                }
            }
            let nx = self.next(d, c)?;
            if nx >= EOC {
                return Ok(None);
            }
            c = nx;
        }
        Err(Error::LongChain {
            want: self.clusters,
        })
    }

    /// Look up an absolute path of 8.3 components, e.g. `/TIROL/KERNEL.ELF`.
    pub fn lookup<D: BlockIo>(&self, d: &mut D, path: &[u8]) -> Result<Entry, Error> {
        let mut dir = Entry {
            name: *b"/          ",
            attr: ATTR_DIR,
            cluster: self.root,
            size: 0,
        };
        for comp in path.split(|&x| x == b'/').filter(|c| !c.is_empty()) {
            if dir.attr & ATTR_DIR == 0 {
                return Err(Error::NotADirectory);
            }
            let want = short_name(comp)?;
            dir = self
                .scan(d, dir.cluster, |e| e.name == want)?
                .ok_or(Error::NotFound)?;
        }
        Ok(dir)
    }

    /// Check that the chain of `e` is exactly as long as its size needs, every link valid.
    pub fn check_chain<D: BlockIo>(&self, d: &mut D, e: &Entry) -> Result<(), Error> {
        if e.attr & ATTR_DIR != 0 {
            return Err(Error::IsADirectory);
        }
        let want = e.size.div_ceil(self.cluster_bytes());
        if want == 0 {
            return if e.cluster == 0 {
                Ok(())
            } else {
                Err(Error::LongChain { want: 0 })
            };
        }
        let have = match self.chain_len(d, e.cluster, want) {
            Ok(n) => n,
            Err(Error::BadCluster(0)) => return Err(Error::ShortChain { have: 0, want }),
            Err(x) => return Err(x),
        };
        if have < want {
            return Err(Error::ShortChain { have, want });
        }
        Ok(())
    }

    /// Check the whole chain of `e` against its size, then deliver its bytes to `sink` in
    /// order. Nothing reaches `sink` unless the chain is exactly as long as the size needs.
    pub fn read_file<D: BlockIo>(
        &self,
        d: &mut D,
        e: &Entry,
        mut sink: impl FnMut(&[u8]),
    ) -> Result<u64, Error> {
        self.check_chain(d, e)?;
        let mut left = u64::from(e.size);
        let mut c = e.cluster;
        let mut b = [0u8; BUF];
        while left > 0 {
            for s in 0..u64::from(self.spc) {
                if left == 0 {
                    break;
                }
                d.read(self.cluster_lba(c) + s, &mut b[..self.bps])?;
                let n = left.min(self.bps as u64) as usize;
                sink(&b[..n]);
                left -= n as u64;
            }
            if left > 0 {
                c = self.next(d, c)?;
                self.check_cluster(c)?;
            }
        }
        Ok(u64::from(e.size))
    }
}
