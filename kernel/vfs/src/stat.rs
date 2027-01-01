//! `struct stat` for Darwin arm64 (64-bit inode variant, the only one on arm64), encoded
//! field by field into little-endian bytes. Never a cast of a host struct.

use crate::consts::S_IFMT;

pub const STAT_SIZE: usize = 144;

/// Field offsets in the 144-byte record. Checked against the reference Mac by
/// `tools/stat_layout.c` (see evidence/capture.md).
pub mod off {
    pub const DEV: usize = 0; // i32
    pub const MODE: usize = 4; // u16
    pub const NLINK: usize = 6; // u16
    pub const INO: usize = 8; // u64
    pub const UID: usize = 16; // u32
    pub const GID: usize = 20; // u32
    pub const RDEV: usize = 24; // i32, then 4 bytes padding
    pub const ATIME: usize = 32; // timespec {i64 sec, i64 nsec}
    pub const MTIME: usize = 48;
    pub const CTIME: usize = 64;
    pub const BIRTHTIME: usize = 80;
    pub const SIZE: usize = 96; // i64
    pub const BLOCKS: usize = 104; // i64
    pub const BLKSIZE: usize = 112; // i32
    pub const FLAGS: usize = 116; // u32
    pub const GEN: usize = 120; // u32
    pub const LSPARE: usize = 124; // i32
    pub const QSPARE: usize = 128; // 2 x i64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timespec {
    pub sec: i64,
    pub nsec: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stat {
    pub dev: i32,
    pub mode: u16,
    pub nlink: u16,
    pub ino: u64,
    pub uid: u32,
    pub gid: u32,
    pub rdev: i32,
    pub atime: Timespec,
    pub mtime: Timespec,
    pub ctime: Timespec,
    pub birthtime: Timespec,
    pub size: i64,
    pub blocks: i64,
    pub blksize: i32,
    pub flags: u32,
    pub gen: u32,
}

fn put(b: &mut [u8; STAT_SIZE], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

impl Stat {
    pub fn file_type(&self) -> u16 {
        self.mode & S_IFMT
    }
    pub fn perm(&self) -> u16 {
        self.mode & 0o7777
    }

    /// The exact bytes `stat(2)` copies out. Padding and spare fields are zero.
    pub fn encode(&self) -> [u8; STAT_SIZE] {
        let mut b = [0u8; STAT_SIZE];
        put(&mut b, off::DEV, &self.dev.to_le_bytes());
        put(&mut b, off::MODE, &self.mode.to_le_bytes());
        put(&mut b, off::NLINK, &self.nlink.to_le_bytes());
        put(&mut b, off::INO, &self.ino.to_le_bytes());
        put(&mut b, off::UID, &self.uid.to_le_bytes());
        put(&mut b, off::GID, &self.gid.to_le_bytes());
        put(&mut b, off::RDEV, &self.rdev.to_le_bytes());
        for (at, t) in [
            (off::ATIME, self.atime),
            (off::MTIME, self.mtime),
            (off::CTIME, self.ctime),
            (off::BIRTHTIME, self.birthtime),
        ] {
            put(&mut b, at, &t.sec.to_le_bytes());
            put(&mut b, at + 8, &t.nsec.to_le_bytes());
        }
        put(&mut b, off::SIZE, &self.size.to_le_bytes());
        put(&mut b, off::BLOCKS, &self.blocks.to_le_bytes());
        put(&mut b, off::BLKSIZE, &self.blksize.to_le_bytes());
        put(&mut b, off::FLAGS, &self.flags.to_le_bytes());
        put(&mut b, off::GEN, &self.gen.to_le_bytes());
        b
    }
}
