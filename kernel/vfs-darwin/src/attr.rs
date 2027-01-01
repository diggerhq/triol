//! `getattrlist`, `fgetattrlist`, `setattrlist` and `getattrlistbulk`.
//!
//! Record layout (public getattrlist(2) interface): a `u32` total length, then
//! `ATTR_CMN_RETURNED_ATTRS` (an `attribute_set_t`, 20 bytes) when requested, then the fixed
//! part of every returned attribute in group order (common, volume, directory, file) and bit
//! order, each 4-byte aligned, then variable data (names, paths), each 4-byte aligned and
//! referenced by an `attrreference_t {i32 offset from the reference, u32 length incl. NUL}`.
//! Directory attributes are not returned, and take no space, for non-directories, and file
//! attributes likewise for directories, with or without FSOPT_PACK_INVAL_ATTRS.
//!
//! Observed on macOS 27.2.1 (vectors/darwin.out), and modelled here:
//! - ATTR_CMN_ACCESSMASK carries the file-type bits (S_IFMT) as well as the permissions.
//! - ATTR_CMN_BKUPTIME set with setattrlist does not read back; it reads as 0.
//! - getattrlist without FSOPT_PACK_INVAL_ATTRS on a directory or symlink with no Finder info
//!   does not return ATTR_CMN_FNDRINFO; its 32 bytes stay reserved, zero, at the end of the
//!   fixed part, so variable data starts where the requested layout puts it.
//! - getattrlistbulk reports ATTR_FILE_TOTALSIZE as the data fork only; getattrlist adds the
//!   resource fork.
//! - The length word is the full record length even when the buffer truncates it.
//!
//! Attributes in a group's valid mask that this layer does not model return
//! `Error::Unsupported("attr_<group>_<hex bit>")`, which the guest traps as T0 UNSUPPORTED.

use crate::err::{err, Errno, Error, Result};
use crate::fs::{Case, DProc, DarwinFs, Found, PathBuf};
use crate::xattr::{FINDER_INFO, FINDER_INFO_LEN};
use tirol_vfs::consts::{AT_FDCWD, NAME_MAX, PATH_MAX, S_IFDIR, S_IFLNK, S_IFMT, S_IFREG};
use tirol_vfs::stat::Timespec;
use tirol_vfs::{Kind, Stat};

pub const ATTR_BIT_MAP_COUNT: u16 = 5;
pub const ATTRLIST_SIZE: usize = 24;

pub const FSOPT_NOFOLLOW: u32 = 0x1;
pub const FSOPT_NOINMEMUPDATE: u32 = 0x2;
pub const FSOPT_REPORT_FULLSIZE: u32 = 0x4;
pub const FSOPT_PACK_INVAL_ATTRS: u32 = 0x8;
pub const FSOPT_ATTR_CMN_EXTENDED: u32 = 0x20;
pub const FSOPT_NOFOLLOW_ANY: u32 = 0x800;

pub const ATTR_CMN_NAME: u32 = 0x1;
pub const ATTR_CMN_OBJTYPE: u32 = 0x8;
pub const ATTR_CMN_CRTIME: u32 = 0x200;
pub const ATTR_CMN_MODTIME: u32 = 0x400;
pub const ATTR_CMN_CHGTIME: u32 = 0x800;
pub const ATTR_CMN_ACCTIME: u32 = 0x1000;
pub const ATTR_CMN_BKUPTIME: u32 = 0x2000;
pub const ATTR_CMN_FNDRINFO: u32 = 0x4000;
pub const ATTR_CMN_OWNERID: u32 = 0x8000;
pub const ATTR_CMN_GRPID: u32 = 0x10000;
pub const ATTR_CMN_ACCESSMASK: u32 = 0x20000;
pub const ATTR_CMN_FLAGS: u32 = 0x40000;
pub const ATTR_CMN_FILEID: u32 = 0x2000000;
pub const ATTR_CMN_FULLPATH: u32 = 0x8000000;
pub const ATTR_CMN_ERROR: u32 = 0x20000000;
pub const ATTR_CMN_RETURNED_ATTRS: u32 = 0x80000000;
/// Attributes setattrlist accepts at all (others are EINVAL).
pub const ATTR_CMN_SETMASK: u32 = 0x51C7_FF00;

pub const ATTR_VOL_NAME: u32 = 0x2000;
pub const ATTR_VOL_CAPABILITIES: u32 = 0x20000;
pub const ATTR_VOL_INFO: u32 = 0x8000_0000;

pub const ATTR_DIR_ENTRYCOUNT: u32 = 0x2;
pub const ATTR_DIR_VALIDMASK: u32 = 0x3F;
pub const ATTR_FILE_TOTALSIZE: u32 = 0x2;
pub const ATTR_FILE_DATALENGTH: u32 = 0x200;
pub const ATTR_FILE_RSRCLENGTH: u32 = 0x1000;
pub const ATTR_FILE_VALIDMASK: u32 = 0x37FF;

// Object types (`fsobj_type_t`).
pub const VREG: u32 = 1;
pub const VDIR: u32 = 2;
pub const VLNK: u32 = 5;

// Volume capabilities, format word.
pub const VOL_CAP_FMT_PERSISTENTOBJECTIDS: u32 = 0x1;
pub const VOL_CAP_FMT_SYMBOLICLINKS: u32 = 0x2;
pub const VOL_CAP_FMT_HARDLINKS: u32 = 0x4;
pub const VOL_CAP_FMT_CASE_SENSITIVE: u32 = 0x100;
pub const VOL_CAP_FMT_CASE_PRESERVING: u32 = 0x200;
pub const VOL_CAP_FMT_FAST_STATFS: u32 = 0x400;
pub const VOL_CAP_FMT_2TB_FILESIZE: u32 = 0x800;
pub const VOL_CAP_FMT_HIDDEN_FILES: u32 = 0x2000;
pub const VOL_CAP_FMT_64BIT_OBJECT_IDS: u32 = 0x20000;
// Interfaces word.
pub const VOL_CAP_INT_ATTRLIST: u32 = 0x2;
pub const VOL_CAP_INT_EXTENDED_ATTR: u32 = 0x4000;
pub const VOL_CAP_INT_CLONE: u32 = 0x10000;

/// Attribute groups, in packing order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Cmn,
    Vol,
    Dir,
    File,
}

/// How an attribute is laid out in a record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// Not a defined attribute of the group (EINVAL when requested).
    Invalid,
    /// Fixed bytes.
    Fixed(usize),
    /// An `attrreference_t` to variable data.
    Ref,
    /// Timespec (16 bytes on arm64).
    Time,
}

/// Layout of bit `b` (0..32) in group `g`. Shared by the packer and the comparison walker.
pub fn shape(g: Group, b: u32) -> Shape {
    use Shape::*;
    match g {
        Group::Cmn => match b {
            0 | 22 | 27 => Ref,
            1 | 3 | 4 | 8 | 15..=21 | 29 | 30 => Fixed(4),
            2 | 5 | 6 | 7 | 25 | 26 => Fixed(8),
            9..=13 | 28 => Time,
            14 => Fixed(32),
            23 | 24 => Fixed(16),
            31 => Fixed(20),
            _ => Invalid,
        },
        Group::Vol => match b {
            0 | 1 | 7..=11 | 14 | 21 => Fixed(4),
            2..=6 | 16 | 23 | 28 | 29 => Fixed(8),
            12 | 13 | 15 | 20 => Ref,
            17 => Fixed(32),
            18 => Fixed(16),
            30 => Fixed(40),
            31 => Fixed(0),
            _ => Invalid,
        },
        Group::Dir => match b {
            0 | 1 | 2 | 4 => Fixed(4),
            3 | 5 => Fixed(8),
            _ => Invalid,
        },
        Group::File => match b {
            0 | 3..=7 => Fixed(4),
            1 | 2 | 9 | 10 | 12 | 13 => Fixed(8),
            8 => Ref,
            _ => Invalid,
        },
    }
}

/// Whether this layer produces a value for bit `b` of group `g`.
fn modelled(g: Group, b: u32) -> bool {
    match g {
        // Not modelled: SCRIPT-free set is all but EXTENDED_SECURITY (22).
        Group::Cmn => b != 22,
        Group::Vol => matches!(b, 7..=10 | 12 | 13 | 17 | 20 | 21 | 31),
        Group::Dir => true,
        Group::File => matches!(b, 0..=3 | 5 | 9 | 10 | 12 | 13),
    }
}

fn group_name(g: Group) -> &'static str {
    match g {
        Group::Cmn => "cmn",
        Group::Vol => "vol",
        Group::Dir => "dir",
        Group::File => "file",
    }
}

/// `Unsupported` names must be static: one per group, with the bit in the log line.
fn unsupported(g: Group, _b: u32) -> Error {
    Error::Unsupported(match g {
        Group::Cmn => "attr_cmn",
        Group::Vol => "attr_vol",
        Group::Dir => "attr_dir",
        Group::File => "attr_file",
    })
}

/// `struct attrlist`, decoded from its 24 bytes.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct AttrList {
    pub bitmapcount: u16,
    pub common: u32,
    pub vol: u32,
    pub dir: u32,
    pub file: u32,
    pub fork: u32,
}

impl AttrList {
    pub fn new(common: u32, vol: u32, dir: u32, file: u32) -> AttrList {
        AttrList {
            bitmapcount: ATTR_BIT_MAP_COUNT,
            common,
            vol,
            dir,
            file,
            fork: 0,
        }
    }
    pub fn decode(b: &[u8]) -> Result<AttrList> {
        if b.len() < ATTRLIST_SIZE {
            return err(Errno::EFAULT);
        }
        let w = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Ok(AttrList {
            bitmapcount: u16::from_le_bytes([b[0], b[1]]),
            common: w(4),
            vol: w(8),
            dir: w(12),
            file: w(16),
            fork: w(20),
        })
    }
    pub fn mask(&self, g: Group) -> u32 {
        match g {
            Group::Cmn => self.common,
            Group::Vol => self.vol,
            Group::Dir => self.dir,
            Group::File => self.file,
        }
    }
}

const GROUPS: [Group; 4] = [Group::Cmn, Group::Vol, Group::Dir, Group::File];

/// EINVAL for undefined bits; Unsupported for defined but unmodelled ones.
fn check(al: &AttrList, opts: u32) -> Result<()> {
    if al.bitmapcount != ATTR_BIT_MAP_COUNT {
        return err(Errno::EINVAL);
    }
    if opts & FSOPT_NOFOLLOW_ANY != 0 {
        return Err(Error::Unsupported("fsopt_nofollow_any"));
    }
    if al.fork != 0 {
        // Fork attributes, or ATTR_CMNEXT_* under FSOPT_ATTR_CMN_EXTENDED.
        return Err(Error::Unsupported("attr_fork"));
    }
    for g in GROUPS {
        let m = al.mask(g);
        for b in 0..32 {
            if m & (1 << b) == 0 {
                continue;
            }
            if shape(g, b) == Shape::Invalid {
                return err(Errno::EINVAL);
            }
        }
    }
    for g in GROUPS {
        let m = al.mask(g);
        for b in 0..32 {
            if m & (1 << b) != 0 && !modelled(g, b) {
                return Err(unsupported(g, b));
            }
        }
    }
    if al.vol != 0 && (al.vol & ATTR_VOL_INFO == 0 || al.dir != 0 || al.file != 0) {
        return err(Errno::EINVAL);
    }
    Ok(())
}

pub const REC_MAX: usize = 4096;

/// A record being built: fixed part, then variable data, then references patched.
struct Rec {
    fixed: [u8; 512],
    flen: usize,
    var: [u8; 2 * PATH_MAX + 512],
    vlen: usize,
    refs: [(usize, usize, usize); 8], // (fixed position, var offset, length)
    nrefs: usize,
}

impl Rec {
    fn new() -> Rec {
        Rec {
            fixed: [0; 512],
            flen: 0,
            var: [0; 2 * PATH_MAX + 512],
            vlen: 0,
            refs: [(0, 0, 0); 8],
            nrefs: 0,
        }
    }
    fn put(&mut self, v: &[u8]) {
        self.fixed[self.flen..self.flen + v.len()].copy_from_slice(v);
        self.flen += v.len();
    }
    fn u32(&mut self, v: u32) {
        self.put(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.put(&v.to_le_bytes());
    }
    fn time(&mut self, t: Timespec) {
        self.put(&t.sec.to_le_bytes());
        self.put(&t.nsec.to_le_bytes());
    }
    fn zeros(&mut self, n: usize) {
        self.flen += n; // already zero
    }
    /// A reference to `s` plus a NUL (length 0 and offset 0 for "no data").
    fn string(&mut self, s: &[u8]) {
        let at = self.flen;
        self.zeros(8);
        let voff = self.vlen;
        self.var[voff..voff + s.len()].copy_from_slice(s);
        let len = s.len() + 1;
        self.vlen = (voff + len + 3) & !3;
        self.refs[self.nrefs] = (at, voff, len);
        self.nrefs += 1;
    }
    /// Writes `len | fixed | var` into `out` (which is REC_MAX); returns the full length.
    fn finish(&mut self, out: &mut [u8; REC_MAX], align: usize) -> usize {
        let var_base = 4 + self.flen;
        for &(at, voff, len) in &self.refs[..self.nrefs] {
            let rel = (var_base + voff - (4 + at)) as i32;
            self.fixed[at..at + 4].copy_from_slice(&rel.to_le_bytes());
            self.fixed[at + 4..at + 8].copy_from_slice(&(len as u32).to_le_bytes());
        }
        let total = (var_base + self.vlen + align - 1) & !(align - 1);
        out[..total].fill(0);
        out[..4].copy_from_slice(&(total as u32).to_le_bytes());
        out[4..var_base].copy_from_slice(&self.fixed[..self.flen]);
        out[var_base..var_base + self.vlen].copy_from_slice(&self.var[..self.vlen]);
        total
    }
}

fn obj_type(st: &Stat) -> u32 {
    match st.mode & S_IFMT {
        S_IFDIR => VDIR,
        S_IFLNK => VLNK,
        S_IFREG => VREG,
        _ => 0,
    }
}

/// Volume capabilities `[format, interfaces, 0, 0]` and their valid masks.
pub fn vol_caps(case: Case) -> ([u32; 4], [u32; 4]) {
    let cs = if case == Case::Sensitive {
        VOL_CAP_FMT_CASE_SENSITIVE
    } else {
        0
    };
    let fmt = VOL_CAP_FMT_PERSISTENTOBJECTIDS
        | VOL_CAP_FMT_SYMBOLICLINKS
        | VOL_CAP_FMT_HARDLINKS
        | cs
        | VOL_CAP_FMT_CASE_PRESERVING
        | VOL_CAP_FMT_FAST_STATFS
        | VOL_CAP_FMT_HIDDEN_FILES
        | VOL_CAP_FMT_64BIT_OBJECT_IDS;
    let int = VOL_CAP_INT_ATTRLIST | VOL_CAP_INT_EXTENDED_ATTR | VOL_CAP_INT_CLONE;
    let fmt_valid = fmt | VOL_CAP_FMT_CASE_SENSITIVE | VOL_CAP_FMT_2TB_FILESIZE;
    ([fmt, int, 0, 0], [fmt_valid, int, 0, 0])
}

impl DarwinFs {
    fn parent_ino(&self, p: &DProc, path: &PathBuf) -> u64 {
        if path.as_bytes() == b"/" {
            return 1;
        }
        self.vfs
            .stat(&p.p, AT_FDCWD, path.parent().as_bytes(), false)
            .map_or(0, |s| s.ino)
    }

    fn entry_count(&self, p: &DProc, path: &PathBuf) -> u32 {
        let mut n = 0;
        let _ = self
            .vfs
            .for_each_entry(&p.p, path.as_bytes(), |_, _| n += 1);
        n
    }

    /// Packs the record for `f` into `out`; returns its full length.
    fn pack(
        &self,
        p: &DProc,
        f: &Found,
        al: &AttrList,
        opts: u32,
        bulk: bool,
        out: &mut [u8; REC_MAX],
    ) -> Result<usize> {
        let st = f.stat;
        let is_dir = st.mode & S_IFMT == S_IFDIR;
        let inval = opts & FSOPT_PACK_INVAL_ATTRS != 0;
        let dir_ret = if is_dir { al.dir } else { 0 };
        let file_ret = if is_dir { 0 } else { al.file };
        // Finder info that getattrlist leaves out (see the module notes).
        let no_finder = !bulk
            && !inval
            && al.common & ATTR_CMN_FNDRINFO != 0
            && st.mode & S_IFMT != S_IFREG
            && self.xattrs.finder_info(st.ino) == [0u8; FINDER_INFO_LEN];
        let common_ret = if no_finder {
            al.common & !ATTR_CMN_FNDRINFO
        } else {
            al.common
        };
        let mut r = Rec::new();
        if al.common & ATTR_CMN_RETURNED_ATTRS != 0 {
            r.u32(common_ret);
            r.u32(al.vol);
            r.u32(dir_ret);
            r.u32(file_ret);
            r.u32(0);
        }
        let name: &[u8] = if f.path.as_bytes() == b"/" {
            self.vol.name
        } else {
            f.path.name()
        };
        for b in 0..31 {
            if common_ret & (1 << b) == 0 {
                continue;
            }
            match b {
                0 => r.string(name),
                1 => r.u32(st.dev as u32),
                2 => {
                    r.u32(self.vol.fsid[0] as u32);
                    r.u32(self.vol.fsid[1] as u32);
                }
                3 => r.u32(obj_type(&st)),
                4 => r.u32(0),
                5 | 6 => {
                    r.u32(st.ino as u32);
                    r.u32(0);
                }
                7 => {
                    r.u32(self.parent_ino(p, &f.path) as u32);
                    r.u32(0);
                }
                8 => r.u32(0x7E),
                9 => r.time(st.birthtime),
                10 => r.time(st.mtime),
                11 => r.time(st.ctime),
                12 => r.time(st.atime),
                13 => r.time(Timespec::default()),
                14 => r.put(&self.xattrs.finder_info(st.ino)),
                15 => r.u32(st.uid),
                16 => r.u32(st.gid),
                17 => r.u32(u32::from(st.mode)),
                18 => r.u32(st.flags),
                19 | 20 => r.u32(0),
                21 => r.u32(7),
                23 | 24 => r.zeros(16),
                25 => r.u64(st.ino),
                26 => r.u64(self.parent_ino(p, &f.path)),
                27 => r.string(f.path.as_bytes()),
                28 => r.time(st.birthtime),
                29 | 30 => r.u32(0),
                _ => return Err(unsupported(Group::Cmn, b)),
            }
        }
        if al.vol != 0 {
            let (caps, valid) = vol_caps(self.case());
            let (mut files, mut dirs) = (0u32, 0u32);
            self.walk(&mut |s| match s.mode & S_IFMT {
                S_IFDIR => dirs += 1,
                _ => files += 1,
            });
            for b in 0..31 {
                if al.vol & (1 << b) == 0 {
                    continue;
                }
                match b {
                    7 => r.u32(tirol_vfs::consts::BLKSIZE as u32),
                    8 => r.u32(files + dirs),
                    9 => r.u32(files),
                    10 => r.u32(dirs),
                    12 => r.string(self.vol.mount_on),
                    13 => r.string(self.vol.name),
                    17 => {
                        for w in caps.iter().chain(valid.iter()) {
                            r.u32(*w);
                        }
                    }
                    20 => r.string(crate::statfs::FSTYPENAME),
                    21 => r.u32(crate::statfs::fssubtype(self.case())),
                    _ => return Err(unsupported(Group::Vol, b)),
                }
            }
        }
        for b in 0..32 {
            if al.dir & (1 << b) == 0 {
                continue;
            }
            if dir_ret & (1 << b) == 0 {
                continue;
            }
            match b {
                0 => r.u32(u32::from(st.nlink)),
                1 => r.u32(self.entry_count(p, &f.path)),
                2 => r.u32(0),
                3 => r.u64((st.blocks * 512) as u64),
                4 => r.u32(st.blksize as u32),
                5 => r.u64(st.size as u64),
                _ => return Err(unsupported(Group::Dir, b)),
            }
        }
        let rsrc = self.xattrs.rsrc_len(st.ino);
        for b in 0..32 {
            if al.file & (1 << b) == 0 {
                continue;
            }
            if file_ret & (1 << b) == 0 {
                continue;
            }
            let alloc = (st.blocks * 512) as u64;
            let rsrc_alloc = (rsrc + 4095) & !4095;
            match b {
                0 => r.u32(u32::from(st.nlink)),
                1 if bulk => r.u64(st.size as u64),
                1 => r.u64(st.size as u64 + rsrc),
                2 => r.u64(alloc + rsrc_alloc),
                3 => r.u32(st.blksize as u32),
                5 => r.u32(st.rdev as u32),
                9 => r.u64(st.size as u64),
                10 => r.u64(alloc),
                12 => r.u64(rsrc),
                13 => r.u64(rsrc_alloc),
                _ => return Err(unsupported(Group::File, b)),
            }
        }
        if no_finder {
            r.zeros(FINDER_INFO_LEN);
        }
        // Bulk records are 8-byte aligned, getattrlist records 4.
        Ok(r.finish(out, if bulk { 8 } else { 4 }))
    }

    /// Copies what fits; the length word stays the full length, with or without
    /// FSOPT_REPORT_FULLSIZE (observed).
    fn copy_out(rec: &[u8; REC_MAX], full: usize, buf: &mut [u8]) -> Result<usize> {
        if buf.len() < 4 {
            return err(Errno::ERANGE);
        }
        let n = full.min(buf.len());
        buf[..n].copy_from_slice(&rec[..n]);
        Ok(n)
    }

    fn vol_root_check(&self, f: &Found, al: &AttrList) -> Result<()> {
        if al.vol != 0 && f.path.as_bytes() != b"/" {
            return err(Errno::EINVAL);
        }
        Ok(())
    }

    /// `getattrlist(2)`. Returns the number of bytes written to `buf`.
    pub fn getattrlist(
        &self,
        p: &DProc,
        path: &[u8],
        al: &AttrList,
        buf: &mut [u8],
        opts: u32,
    ) -> Result<usize> {
        check(al, opts)?;
        let f = self.find(p, AT_FDCWD, path, opts & FSOPT_NOFOLLOW == 0)?;
        self.vol_root_check(&f, al)?;
        let mut rec = [0u8; REC_MAX];
        let full = self.pack(p, &f, al, opts, false, &mut rec)?;
        Self::copy_out(&rec, full, buf)
    }

    /// `fgetattrlist(2)`.
    pub fn fgetattrlist(
        &self,
        p: &DProc,
        fd: i32,
        al: &AttrList,
        buf: &mut [u8],
        opts: u32,
    ) -> Result<usize> {
        check(al, opts)?;
        let mut path = [0u8; PATH_MAX];
        let n = self.getpath(p, fd, &mut path)?;
        let f = Found {
            path: PathBuf::from_bytes(&path[..n])?,
            stat: self.fstat(p, fd)?,
        };
        self.vol_root_check(&f, al)?;
        let mut rec = [0u8; REC_MAX];
        let full = self.pack(p, &f, al, opts, false, &mut rec)?;
        Self::copy_out(&rec, full, buf)
    }

    /// `getattrlistbulk(2)`: packs records for the entries of directory `dirfd` from its
    /// current offset (an entry index kept in the open file's offset); returns how many.
    /// 0 at the end. EINVAL without ATTR_CMN_RETURNED_ATTRS or with volume attributes.
    /// Each record's length is rounded up to 8 bytes.
    pub fn getattrlistbulk(
        &mut self,
        p: &mut DProc,
        dirfd: i32,
        al: &AttrList,
        buf: &mut [u8],
        opts: u32,
    ) -> Result<usize> {
        check(al, opts)?;
        if al.common & ATTR_CMN_RETURNED_ATTRS == 0 || al.vol != 0 {
            return err(Errno::EINVAL);
        }
        let st = self.fstat(p, dirfd)?;
        if st.mode & S_IFMT != S_IFDIR {
            return err(Errno::ENOTDIR);
        }
        let mut dpath = [0u8; PATH_MAX];
        let n = self.getpath(p, dirfd, &mut dpath)?;
        let dir = PathBuf::from_bytes(&dpath[..n])?;
        let start = self
            .vfs
            .lseek(&mut p.p, dirfd, 0, tirol_vfs::consts::SEEK_CUR)? as usize;
        let mut at = 0;
        let mut count = 0;
        let mut idx = start;
        loop {
            // The idx-th entry name.
            let mut name = [0u8; NAME_MAX];
            let mut nlen = None;
            let mut i = 0;
            let _ = self
                .vfs
                .for_each_entry(&p.p, dir.as_bytes(), |nm, _k: Kind| {
                    if i == idx {
                        name[..nm.len()].copy_from_slice(nm);
                        nlen = Some(nm.len());
                    }
                    i += 1;
                });
            let Some(nlen) = nlen else { break };
            let mut child = dir;
            child.push(&name[..nlen])?;
            let cst = self.vfs.stat(&p.p, AT_FDCWD, child.as_bytes(), false)?;
            let f = Found {
                path: child,
                stat: self.merge(cst),
            };
            let mut rec = [0u8; REC_MAX];
            let full = self.pack(p, &f, al, opts, true, &mut rec)?;
            if at + full > buf.len() {
                if count == 0 {
                    return err(Errno::ERANGE);
                }
                break;
            }
            buf[at..at + full].copy_from_slice(&rec[..full]);
            at += full;
            count += 1;
            idx += 1;
        }
        self.vfs
            .lseek(&mut p.p, dirfd, idx as i64, tirol_vfs::consts::SEEK_SET)?;
        Ok(count)
    }

    /// `setattrlist(2)`: attribute values packed in bit order, 4-byte aligned, with no
    /// length word. Modelled: CRTIME, MODTIME, ACCTIME, BKUPTIME, FNDRINFO (all zeros removes
    /// the Finder info attribute), OWNERID, GRPID, ACCESSMASK, FLAGS.
    pub fn setattrlist(
        &mut self,
        p: &DProc,
        path: &[u8],
        al: &AttrList,
        data: &[u8],
        opts: u32,
    ) -> Result<()> {
        if al.bitmapcount != ATTR_BIT_MAP_COUNT {
            return err(Errno::EINVAL);
        }
        if al.common & !ATTR_CMN_SETMASK != 0
            || al.vol & !(ATTR_VOL_NAME | ATTR_VOL_INFO) != 0
            || al.dir != 0
            || al.file & !0x20 != 0
            || al.fork != 0
        {
            return err(Errno::EINVAL);
        }
        if al.vol != 0 {
            return Err(Error::Unsupported("setattr_vol"));
        }
        if al.file != 0 {
            return Err(Error::Unsupported("setattr_file_devtype"));
        }
        const SET: u32 = ATTR_CMN_CRTIME
            | ATTR_CMN_MODTIME
            | ATTR_CMN_ACCTIME
            | ATTR_CMN_BKUPTIME
            | ATTR_CMN_FNDRINFO
            | ATTR_CMN_OWNERID
            | ATTR_CMN_GRPID
            | ATTR_CMN_ACCESSMASK
            | ATTR_CMN_FLAGS;
        if al.common & !SET != 0 {
            return Err(Error::Unsupported("setattr_cmn"));
        }
        let f = self.find(p, AT_FDCWD, path, opts & FSOPT_NOFOLLOW == 0)?;
        // Decode everything first so a short buffer changes nothing.
        let mut at = 0;
        let mut take = |n: usize| -> Result<&[u8]> {
            let s = data.get(at..at + n).ok_or(Error::Errno(Errno::EINVAL))?;
            at += (n + 3) & !3;
            Ok(s)
        };
        let t = |s: &[u8]| Timespec {
            sec: i64::from_le_bytes(s[..8].try_into().unwrap()),
            nsec: i64::from_le_bytes(s[8..16].try_into().unwrap()),
        };
        let w = |s: &[u8]| u32::from_le_bytes(s[..4].try_into().unwrap());
        let mut v = SetVals::default();
        for b in 0..32 {
            if al.common & (1 << b) == 0 {
                continue;
            }
            match b {
                9 => v.cr = Some(t(take(16)?)),
                10 => v.md = Some(t(take(16)?)),
                12 => v.ac = Some(t(take(16)?)),
                13 => v.bk = Some(t(take(16)?)),
                14 => {
                    let mut fi = [0u8; FINDER_INFO_LEN];
                    fi.copy_from_slice(take(FINDER_INFO_LEN)?);
                    v.fi = Some(fi);
                }
                15 => v.uid = Some(w(take(4)?)),
                16 => v.gid = Some(w(take(4)?)),
                17 => v.mode = Some(w(take(4)?)),
                18 => v.flags = Some(w(take(4)?)),
                _ => return Err(unsupported(Group::Cmn, b)),
            }
        }
        let ino = f.stat.ino;
        if let Some(fi) = v.fi {
            if fi == [0; FINDER_INFO_LEN] {
                match self.xattrs.remove(ino, FINDER_INFO) {
                    Ok(()) | Err(Error::Errno(Errno::ENOATTR)) => {}
                    Err(e) => return Err(e),
                }
            } else {
                self.xattrs.set(ino, FINDER_INFO, &fi, 0, 0)?;
            }
        }
        let raw = self.vfs.stat(&p.p, AT_FDCWD, f.path.as_bytes(), false)?;
        self.set_meta(
            ino,
            |m, raw| {
                if let Some(x) = v.cr {
                    m.crtime = Some(x);
                }
                if let Some(x) = v.md {
                    m.mtime = Some((x, raw.mtime.sec));
                }
                if let Some(x) = v.ac {
                    m.atime = Some(x);
                }
                // Accepted, not kept: BKUPTIME does not read back (observed).
                let _ = v.bk;
                if let Some(x) = v.uid {
                    m.uid = x;
                }
                if let Some(x) = v.gid {
                    m.gid = x;
                }
                if let Some(x) = v.mode {
                    m.perm = Some((x & 0o7777) as u16);
                }
                if let Some(x) = v.flags {
                    m.flags = x;
                }
            },
            &raw,
        )
    }
}

#[derive(Default)]
struct SetVals {
    cr: Option<Timespec>,
    md: Option<Timespec>,
    ac: Option<Timespec>,
    bk: Option<Timespec>,
    fi: Option<[u8; FINDER_INFO_LEN]>,
    uid: Option<u32>,
    gid: Option<u32>,
    mode: Option<u32>,
    flags: Option<u32>,
}

pub fn group_label(g: Group) -> &'static str {
    group_name(g)
}
