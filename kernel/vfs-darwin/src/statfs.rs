//! `statfs(2)` / `fstatfs(2)`: the 64-bit-inode `struct statfs` of Darwin arm64, encoded
//! field by field (2168 bytes). Offsets are public interface facts, pending a Mac layout
//! check (tools/attrprobe.c `layout`).

use crate::err::Result;
use crate::fs::{Case, DProc, DarwinFs};
use tirol_vfs::consts::{AT_FDCWD, BLKSIZE, BLOCK, MAX_BLOCKS, MAX_NODES};

pub const STATFS_SIZE: usize = 2168;
pub const MFSTYPENAMELEN: usize = 16;
pub const MAXPATHLEN: usize = 1024;

pub mod off {
    pub const BSIZE: usize = 0; // u32
    pub const IOSIZE: usize = 4; // i32
    pub const BLOCKS: usize = 8; // u64
    pub const BFREE: usize = 16; // u64
    pub const BAVAIL: usize = 24; // u64
    pub const FILES: usize = 32; // u64
    pub const FFREE: usize = 40; // u64
    pub const FSID: usize = 48; // 2 x i32
    pub const OWNER: usize = 56; // uid_t
    pub const TYPE: usize = 60; // u32
    pub const FLAGS: usize = 64; // u32
    pub const FSSUBTYPE: usize = 68; // u32
    pub const FSTYPENAME: usize = 72; // [u8; 16]
    pub const MNTONNAME: usize = 88; // [u8; 1024]
    pub const MNTFROMNAME: usize = 1112; // [u8; 1024]
    pub const FLAGS_EXT: usize = 2136; // u32
    pub const RESERVED: usize = 2140; // 7 x u32
}

/// Honest file-system type name: this is not APFS.
pub const FSTYPENAME: &[u8] = b"tirolfs";
/// `f_type` value for this file system (an index in the kernel's table; ours is fixed).
pub const FSTYPE: u32 = 0x74;

pub const MNT_RDONLY: u32 = 0x1;
pub const MNT_LOCAL: u32 = 0x1000;
pub const MNT_ROOTFS: u32 = 0x4000;
pub const MNT_DOVOLFS: u32 = 0x8000;

/// Subtype: 0 for the case-insensitive variant, 1 for the case-sensitive one.
pub fn fssubtype(case: Case) -> u32 {
    u32::from(case == Case::Sensitive)
}

fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

fn put_str(b: &mut [u8], at: usize, cap: usize, s: &[u8]) {
    let n = s.len().min(cap - 1);
    b[at..at + n].copy_from_slice(&s[..n]);
}

/// Encode an F01 volume without constructing a second filesystem.
/// Only mounts supporting volume-relative object lookup advertise DOVOLFS.
pub fn encode_volume(
    vfs: &tirol_vfs::Vfs,
    vol: crate::VolInfo,
    case: Case,
    volfs: bool,
) -> [u8; STATFS_SIZE] {
    let mut b = [0u8; STATFS_SIZE];
    let bs = BLKSIZE as u64;
    let total = (MAX_BLOCKS * BLOCK) as u64 / bs;
    let free = ((MAX_BLOCKS - vfs.live_blocks()) * BLOCK) as u64 / bs;
    put(&mut b, off::BSIZE, &(bs as u32).to_le_bytes());
    put(&mut b, off::IOSIZE, &(BLKSIZE).to_le_bytes());
    put(&mut b, off::BLOCKS, &total.to_le_bytes());
    put(&mut b, off::BFREE, &free.to_le_bytes());
    put(&mut b, off::BAVAIL, &free.to_le_bytes());
    put(&mut b, off::FILES, &(MAX_NODES as u64).to_le_bytes());
    let ffree = (MAX_NODES - vfs.live_nodes()) as u64;
    put(&mut b, off::FFREE, &ffree.to_le_bytes());
    put(&mut b, off::FSID, &vol.fsid[0].to_le_bytes());
    put(&mut b, off::FSID + 4, &vol.fsid[1].to_le_bytes());
    put(&mut b, off::OWNER, &0u32.to_le_bytes());
    put(&mut b, off::TYPE, &FSTYPE.to_le_bytes());
    let mut flags = MNT_LOCAL;
    if volfs {
        flags |= MNT_DOVOLFS;
    }
    if vol.root {
        flags |= MNT_ROOTFS;
    }
    put(&mut b, off::FLAGS, &flags.to_le_bytes());
    put(&mut b, off::FSSUBTYPE, &fssubtype(case).to_le_bytes());
    put_str(&mut b, off::FSTYPENAME, MFSTYPENAMELEN, FSTYPENAME);
    put_str(&mut b, off::MNTONNAME, MAXPATHLEN, vol.mount_on);
    put_str(&mut b, off::MNTFROMNAME, MAXPATHLEN, vol.mount_from);
    b
}

impl DarwinFs {
    /// The encoded record for this volume.
    pub fn statfs_record(&self) -> [u8; STATFS_SIZE] {
        encode_volume(&self.vfs, self.vol, self.case(), true)
    }

    pub fn statfs(&self, p: &DProc, path: &[u8]) -> Result<[u8; STATFS_SIZE]> {
        self.find(p, AT_FDCWD, path, true)?;
        Ok(self.statfs_record())
    }

    pub fn fstatfs(&self, p: &DProc, fd: i32) -> Result<[u8; STATFS_SIZE]> {
        self.fstat(p, fd)?;
        Ok(self.statfs_record())
    }
}
