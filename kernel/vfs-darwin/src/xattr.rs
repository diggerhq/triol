//! Extended attributes, keyed by inode number (F01 never reuses inode numbers, so a stale
//! entry can never attach to a new file). Fixed capacity, no allocation.
//!
//! Darwin rules modelled: names are 1..=127 bytes (ENAMETOOLONG beyond, EINVAL when empty);
//! XATTR_CREATE on an existing name is EEXIST and XATTR_REPLACE on a missing one ENOATTR;
//! a non-zero position is only valid for `com.apple.ResourceFork`; `com.apple.FinderInfo`
//! is exactly 32 bytes. Listing is in insertion order (APFS order is not specified).

use crate::err::{err, Errno, Result};

pub const XATTR_NOFOLLOW: u32 = 0x1;
pub const XATTR_CREATE: u32 = 0x2;
pub const XATTR_REPLACE: u32 = 0x4;
pub const XATTR_NOSECURITY: u32 = 0x8;
pub const XATTR_NODEFAULT: u32 = 0x10;
pub const XATTR_SHOWCOMPRESSION: u32 = 0x20;
/// Options this layer accepts; NOSECURITY and NODEFAULT have no effect without ACLs.
pub const XATTR_MODELED: u32 =
    XATTR_NOFOLLOW | XATTR_CREATE | XATTR_REPLACE | XATTR_NOSECURITY | XATTR_NODEFAULT;
pub const XATTR_MAXNAMELEN: usize = 127;

pub const RESOURCE_FORK: &[u8] = b"com.apple.ResourceFork";
pub const FINDER_INFO: &[u8] = b"com.apple.FinderInfo";
pub const QUARANTINE: &[u8] = b"com.apple.quarantine";
pub const FINDER_INFO_LEN: usize = 32;

/// Entries across all files.
pub const MAX_XATTRS: usize = 64;
/// Value bytes across all files.
pub const POOL: usize = 16 * 1024;
/// Largest single value (a resource fork included).
pub const MAX_VALUE: usize = 8 * 1024;

#[derive(Clone, Copy)]
struct Entry {
    ino: u64,
    nlen: u8,
    name: [u8; XATTR_MAXNAMELEN],
    off: u32,
    len: u32,
    seq: u32,
}

impl Entry {
    const FREE: Entry = Entry {
        ino: 0,
        nlen: 0,
        name: [0; XATTR_MAXNAMELEN],
        off: 0,
        len: 0,
        seq: 0,
    };
    fn name(&self) -> &[u8] {
        &self.name[..self.nlen as usize]
    }
}

pub struct Xattrs {
    ents: [Entry; MAX_XATTRS],
    pool: [u8; POOL],
    used: usize,
    seq: u32,
}

impl Default for Xattrs {
    fn default() -> Self {
        Self::new()
    }
}

/// Checks a name: EINVAL when empty, ENAMETOOLONG above 127 bytes.
pub fn check_name(name: &[u8]) -> Result<()> {
    if name.is_empty() {
        return err(Errno::EINVAL);
    }
    if name.len() > XATTR_MAXNAMELEN {
        return err(Errno::ENAMETOOLONG);
    }
    Ok(())
}

impl Xattrs {
    pub const fn new() -> Xattrs {
        Xattrs {
            ents: [Entry::FREE; MAX_XATTRS],
            pool: [0; POOL],
            used: 0,
            seq: 0,
        }
    }

    fn find(&self, ino: u64, name: &[u8]) -> Option<usize> {
        self.ents
            .iter()
            .position(|e| e.nlen != 0 && e.ino == ino && e.name() == name)
    }

    pub fn get(&self, ino: u64, name: &[u8]) -> Option<&[u8]> {
        self.find(ino, name).map(|i| {
            let e = &self.ents[i];
            &self.pool[e.off as usize..(e.off + e.len) as usize]
        })
    }

    /// Length of the resource fork (0 when absent).
    pub fn rsrc_len(&self, ino: u64) -> u64 {
        self.get(ino, RESOURCE_FORK).map_or(0, |v| v.len() as u64)
    }

    /// The 32 Finder info bytes (zeros when absent).
    pub fn finder_info(&self, ino: u64) -> [u8; FINDER_INFO_LEN] {
        let mut out = [0; FINDER_INFO_LEN];
        if let Some(v) = self.get(ino, FINDER_INFO) {
            out.copy_from_slice(&v[..FINDER_INFO_LEN]);
        }
        out
    }

    /// Calls `f` with each name of `ino` in insertion order.
    pub fn for_each(&self, ino: u64, mut f: impl FnMut(&[u8])) {
        let mut idx = [0u8; MAX_XATTRS];
        let mut k = 0;
        for (i, e) in self.ents.iter().enumerate() {
            if e.nlen != 0 && e.ino == ino {
                idx[k] = i as u8;
                k += 1;
            }
        }
        idx[..k].sort_unstable_by_key(|i| self.ents[*i as usize].seq);
        for i in &idx[..k] {
            f(self.ents[*i as usize].name());
        }
    }

    pub fn count(&self, ino: u64) -> usize {
        self.ents
            .iter()
            .filter(|e| e.nlen != 0 && e.ino == ino)
            .count()
    }

    /// Calls `f` with the inode of every entry (repeats possible).
    pub fn each_ino(&self, mut f: impl FnMut(u64)) {
        for e in self.ents.iter().filter(|e| e.nlen != 0) {
            f(e.ino);
        }
    }

    pub fn live(&self) -> usize {
        self.ents.iter().filter(|e| e.nlen != 0).count()
    }

    /// Removes one entry and compacts the pool.
    fn drop_entry(&mut self, i: usize) {
        let e = self.ents[i];
        let (off, len) = (e.off as usize, e.len as usize);
        self.pool.copy_within(off + len..self.used, off);
        self.used -= len;
        for o in self.ents.iter_mut() {
            if o.nlen != 0 && o.off as usize > off {
                o.off -= len as u32;
            }
        }
        self.ents[i] = Entry::FREE;
    }

    pub fn remove(&mut self, ino: u64, name: &[u8]) -> Result<()> {
        check_name(name)?;
        match self.find(ino, name) {
            Some(i) => {
                self.drop_entry(i);
                Ok(())
            }
            None => err(Errno::ENOATTR),
        }
    }

    /// Drops every attribute of `ino` (the file is gone). Returns how many.
    pub fn forget(&mut self, ino: u64) -> usize {
        let mut n = 0;
        while let Some(i) = self.ents.iter().position(|e| e.nlen != 0 && e.ino == ino) {
            self.drop_entry(i);
            n += 1;
        }
        n
    }

    /// `setxattr`. `position` is only valid for the resource fork, where it writes at that
    /// offset (zero-filling any gap) and keeps bytes beyond the write.
    pub fn set(
        &mut self,
        ino: u64,
        name: &[u8],
        value: &[u8],
        position: u32,
        options: u32,
    ) -> Result<()> {
        check_name(name)?;
        if options & (XATTR_CREATE | XATTR_REPLACE) == XATTR_CREATE | XATTR_REPLACE {
            return err(Errno::EINVAL);
        }
        let rsrc = name == RESOURCE_FORK;
        if position != 0 && !rsrc {
            return err(Errno::EINVAL);
        }
        if name == FINDER_INFO && value.len() != FINDER_INFO_LEN {
            return err(Errno::ERANGE);
        }
        let old = self.find(ino, name);
        match (old, options) {
            (Some(_), o) if o & XATTR_CREATE != 0 => return err(Errno::EEXIST),
            (None, o) if o & XATTR_REPLACE != 0 => return err(Errno::ENOATTR),
            _ => {}
        }
        // New value: for a resource fork write at `position` over the old bytes.
        let pos = position as usize;
        let end = pos.checked_add(value.len()).ok_or(Errno::E2BIG)?;
        let old_len = old.map_or(0, |i| self.ents[i].len as usize);
        let new_len = if rsrc { end.max(old_len) } else { value.len() };
        if new_len > MAX_VALUE {
            return err(Errno::E2BIG);
        }
        let free_after = POOL - self.used + old_len;
        if new_len > free_after || (old.is_none() && !self.ents.iter().any(|e| e.nlen == 0)) {
            return err(Errno::ENOSPC);
        }
        // Build the new value on the side, drop the old entry, then append.
        let mut tmp = [0u8; MAX_VALUE];
        if rsrc {
            if let Some(i) = old {
                let e = self.ents[i];
                tmp[..old_len]
                    .copy_from_slice(&self.pool[e.off as usize..(e.off + e.len) as usize]);
            }
        }
        tmp[pos..end].copy_from_slice(value);
        if let Some(i) = old {
            self.drop_entry(i);
        }
        let at = self.used;
        self.pool[at..at + new_len].copy_from_slice(&tmp[..new_len]);
        self.commit(ino, name, at, new_len)
    }

    fn commit(&mut self, ino: u64, name: &[u8], at: usize, len: usize) -> Result<()> {
        let slot = self
            .ents
            .iter()
            .position(|e| e.nlen == 0)
            .ok_or(Errno::ENOSPC)?;
        self.seq += 1;
        let mut e = Entry {
            ino,
            nlen: name.len() as u8,
            off: at as u32,
            len: len as u32,
            seq: self.seq,
            ..Entry::FREE
        };
        e.name[..name.len()].copy_from_slice(name);
        self.ents[slot] = e;
        self.used += len;
        Ok(())
    }

    /// Copies every attribute of `from` onto `to` (clonefile). All or nothing.
    pub fn copy_all(&mut self, from: u64, to: u64) -> Result<()> {
        let mut names = [[0u8; XATTR_MAXNAMELEN]; MAX_XATTRS];
        let mut lens = [0u8; MAX_XATTRS];
        let mut k = 0;
        self.for_each(from, |n| {
            names[k][..n.len()].copy_from_slice(n);
            lens[k] = n.len() as u8;
            k += 1;
        });
        for i in 0..k {
            let name = &names[i][..lens[i] as usize];
            let mut tmp = [0u8; MAX_VALUE];
            let v = self.get(from, name).unwrap_or(&[]);
            let l = v.len();
            tmp[..l].copy_from_slice(v);
            if let Err(e) = self.set(to, name, &tmp[..l], 0, 0) {
                self.forget(to);
                return Err(e);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_replace_remove() {
        let mut x = Xattrs::new();
        assert_eq!(
            x.set(5, b"user.a", b"one", 0, XATTR_REPLACE),
            err(Errno::ENOATTR)
        );
        x.set(5, b"user.a", b"one", 0, XATTR_CREATE).unwrap();
        assert_eq!(
            x.set(5, b"user.a", b"two", 0, XATTR_CREATE),
            err(Errno::EEXIST)
        );
        x.set(5, b"user.b", b"bee", 0, 0).unwrap();
        x.set(5, b"user.a", b"three", 0, XATTR_REPLACE).unwrap();
        assert_eq!(x.get(5, b"user.a"), Some(&b"three"[..]));
        assert_eq!(x.get(5, b"user.b"), Some(&b"bee"[..]));
        assert_eq!(x.get(6, b"user.a"), None);
        let mut names = [[0u8; 8]; 2];
        let mut k = 0;
        x.for_each(5, |n| {
            names[k][..n.len()].copy_from_slice(n);
            k += 1;
        });
        // Replacing keeps a new insertion order: b first.
        assert_eq!(&names[0][..6], b"user.b");
        x.remove(5, b"user.b").unwrap();
        assert_eq!(x.remove(5, b"user.b"), err(Errno::ENOATTR));
        assert_eq!(x.get(5, b"user.a"), Some(&b"three"[..]));
        assert_eq!(x.used, 5);
    }

    #[test]
    fn rules() {
        let mut x = Xattrs::new();
        assert_eq!(x.set(1, b"", b"v", 0, 0), err(Errno::EINVAL));
        assert_eq!(x.set(1, &[b'n'; 128], b"v", 0, 0), err(Errno::ENAMETOOLONG));
        x.set(1, &[b'n'; 127], b"v", 0, 0).unwrap();
        assert_eq!(x.set(1, b"user.p", b"v", 4, 0), err(Errno::EINVAL));
        assert_eq!(x.set(1, FINDER_INFO, &[1; 31], 0, 0), err(Errno::ERANGE));
        assert_eq!(
            x.set(1, b"a", b"v", 0, XATTR_CREATE | XATTR_REPLACE),
            err(Errno::EINVAL)
        );
        assert_eq!(
            x.set(1, b"big", &[0; MAX_VALUE + 1], 0, 0),
            err(Errno::E2BIG)
        );
    }

    #[test]
    fn resource_fork_positions() {
        let mut x = Xattrs::new();
        x.set(9, RESOURCE_FORK, b"abcd", 0, 0).unwrap();
        x.set(9, RESOURCE_FORK, b"XY", 6, 0).unwrap();
        assert_eq!(x.get(9, RESOURCE_FORK), Some(&b"abcd\0\0XY"[..]));
        x.set(9, RESOURCE_FORK, b"Q", 1, 0).unwrap();
        assert_eq!(x.get(9, RESOURCE_FORK), Some(&b"aQcd\0\0XY"[..]));
        assert_eq!(x.rsrc_len(9), 8);
    }

    #[test]
    fn full_pool_changes_nothing() {
        let mut x = Xattrs::new();
        x.set(1, b"a", &[1; MAX_VALUE], 0, 0).unwrap();
        x.set(1, b"b", &[2; MAX_VALUE - 10], 0, 0).unwrap();
        assert_eq!(x.set(1, b"c", &[3; 11], 0, 0), err(Errno::ENOSPC));
        // Replacing a large value in a nearly full pool still works.
        x.set(1, b"a", &[4; MAX_VALUE], 0, 0).unwrap();
        assert_eq!(x.get(1, b"a").unwrap(), &[4; MAX_VALUE][..]);
        assert_eq!(x.get(1, b"b").unwrap(), &[2; MAX_VALUE - 10][..]);
        x.copy_all(1, 2).unwrap_err();
        assert_eq!(x.count(2), 0);
    }
}
