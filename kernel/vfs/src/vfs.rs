//! The in-memory filesystem: nodes, directory entries, file bytes, open file descriptions and
//! per-process descriptor tables. Fixed capacities, no allocation, no host access: every path
//! resolves inside this tree, and `..` at the root stays at the root.

mod pipe;

use crate::consts::*;
use crate::errno::{Errno, Error, Result};
use crate::stat::{Stat, Timespec};

pub type NodeId = u16;
const NONE: u16 = u16::MAX;
pub const ROOT: NodeId = 0;
/// Inode number of the root (APFS also uses 2 for a volume root; nothing depends on it).
pub const ROOT_INO: u64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Free,
    File,
    Dir,
    Symlink,
}

#[derive(Clone, Copy)]
struct Node {
    kind: Kind,
    perm: u16,
    /// Directory entries naming this node.
    links: u16,
    /// Open file descriptions and process working directories holding it.
    refs: u16,
    ino: u64,
    size: u64,
    /// Directories: number of entries (excluding `.` and `..`, which are not stored).
    entries: u16,
    /// Directories: the containing directory (the root is its own parent).
    parent: NodeId,
    /// Dirent of the name last used to reach it (F_GETPATH), NONE once that name is gone.
    name: u16,
    blocks: [u16; FILE_BLOCKS],
    /// Only anonymous pipes have a ring head. Their size is the queued byte count.
    pipe_head: Option<u16>,
    mtime: u64,
    ctime: u64,
    birth: u64,
}

impl Node {
    const FREE: Node = Node {
        kind: Kind::Free,
        perm: 0,
        links: 0,
        refs: 0,
        ino: 0,
        size: 0,
        entries: 0,
        parent: NONE,
        name: NONE,
        blocks: [NONE; FILE_BLOCKS],
        pipe_head: None,
        mtime: 0,
        ctime: 0,
        birth: 0,
    };
}

#[derive(Clone, Copy)]
struct Dirent {
    /// Containing directory, NONE when the slot is free.
    dir: NodeId,
    node: NodeId,
    len: u8,
    name: [u8; NAME_MAX],
    seq: u32,
}

impl Dirent {
    const FREE: Dirent = Dirent {
        dir: NONE,
        node: NONE,
        len: 0,
        name: [0; NAME_MAX],
        seq: 0,
    };
    fn name(&self) -> &[u8] {
        &self.name[..self.len as usize]
    }
}

/// An open file description: shared by every descriptor `dup`ed from one `open`.
#[derive(Clone, Copy)]
struct Ofd {
    node: NodeId,
    flags: u32,
    offset: u64,
    refs: u16,
}

impl Ofd {
    const FREE: Ofd = Ofd {
        node: NONE,
        flags: 0,
        offset: 0,
        refs: 0,
    };
    fn readable(&self) -> bool {
        self.flags & O_ACCMODE != O_WRONLY
    }
    fn writable(&self) -> bool {
        matches!(self.flags & O_ACCMODE, O_WRONLY | O_RDWR)
    }
}

/// One descriptor slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Free,
    /// A console stream the BSD layer serves (v0: fd 0 stdin, 1 stdout, 2 stderr).
    Console(u8),
    File {
        ofd: u16,
        cloexec: bool,
    },
}

/// Per-process file state. The task owner (B05) embeds one per task and calls
/// [`Vfs::exit_proc`] when the task ends.
pub struct Proc {
    fds: [Slot; FDS],
    // Console slots identify the stream. Exec flags belong to the descriptor.
    console_cloexec: [bool; FDS],
    cwd: NodeId,
    umask: u16,
}

impl Proc {
    pub fn slot(&self, fd: i32) -> Slot {
        usize::try_from(fd)
            .ok()
            .and_then(|i| self.fds.get(i).copied())
            .unwrap_or(Slot::Free)
    }
    pub fn umask(&self) -> u16 {
        self.umask
    }
    /// Sets the mask and returns the old one, as `umask(2)`.
    pub fn set_umask(&mut self, m: u16) -> u16 {
        core::mem::replace(&mut self.umask, m & 0o777)
    }
    /// Open descriptors, console streams included.
    pub fn live_fds(&self) -> usize {
        self.fds.iter().filter(|s| **s != Slot::Free).count()
    }
}

/// A component name (≤ NAME_MAX bytes).
#[derive(Clone, Copy)]
struct Name {
    len: u8,
    b: [u8; NAME_MAX],
}

impl Name {
    fn new(s: &[u8]) -> Name {
        let mut b = [0; NAME_MAX];
        b[..s.len()].copy_from_slice(s);
        Name {
            len: s.len() as u8,
            b,
        }
    }
    fn get(&self) -> &[u8] {
        &self.b[..self.len as usize]
    }
}

/// Lives only on the stack during one call; no heap in `no_std`, so the name stays inline.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy)]
enum Last {
    Name(Name),
    Dot,
    DotDot,
    /// The path was only slashes after its start (`/`, or a symlink to `/`).
    Root,
}

struct Lookup {
    /// Directory holding the last component.
    parent: NodeId,
    last: Last,
    node: Option<NodeId>,
    /// Dirent that named `node` (only for `Last::Name` hits).
    ent: u16,
    /// The path ended in one or more slashes.
    slash: bool,
}

pub struct Vfs {
    nodes: [Node; MAX_NODES],
    dirents: [Dirent; MAX_DIRENTS],
    data: [[u8; BLOCK]; MAX_BLOCKS],
    used: [bool; MAX_BLOCKS],
    ofds: [Ofd; MAX_OPEN],
    next_ino: u64,
    seq: u32,
    clock: u64,
}

impl Default for Vfs {
    fn default() -> Self {
        Self::new()
    }
}

fn err<T>(e: Errno) -> Result<T> {
    Err(Error::Errno(e))
}

impl Vfs {
    /// An empty tree holding only the root directory (0755). `const` so a kernel can place
    /// it in a static without copying it through the stack.
    pub const fn new() -> Vfs {
        let mut nodes = [Node::FREE; MAX_NODES];
        nodes[ROOT as usize].kind = Kind::Dir;
        nodes[ROOT as usize].perm = 0o755;
        nodes[ROOT as usize].links = 1;
        nodes[ROOT as usize].ino = ROOT_INO;
        nodes[ROOT as usize].parent = ROOT;
        Vfs {
            nodes,
            dirents: [Dirent::FREE; MAX_DIRENTS],
            data: [[0; BLOCK]; MAX_BLOCKS],
            used: [false; MAX_BLOCKS],
            ofds: [Ofd::FREE; MAX_OPEN],
            next_ino: ROOT_INO + 1,
            seq: 0,
            clock: 1,
        }
    }

    /// A process with the console on fds 0-2, cwd at the root and umask 022.
    pub fn new_proc(&mut self) -> Proc {
        let mut fds = [Slot::Free; FDS];
        for (i, s) in fds.iter_mut().take(3).enumerate() {
            *s = Slot::Console(i as u8);
        }
        self.nodes[ROOT as usize].refs += 1;
        Proc {
            fds,
            console_cloexec: [false; FDS],
            cwd: ROOT,
            umask: 0o022,
        }
    }

    /// Copy descriptor slots, retaining shared open descriptions and cwd.
    /// The parent must be live in this VFS. Check capacity before taking refs.
    pub fn fork_proc(&mut self, parent: &Proc) -> Result<Proc> {
        if parent.cwd == NONE || self.nodes[parent.cwd as usize].refs == u16::MAX {
            return err(Errno::ENFILE);
        }
        // Kqueues belong to one process. Never inherit their aliases.
        let mut fds = parent.fds;
        for slot in &mut fds {
            if let Slot::File { ofd, .. } = *slot {
                if self.is_kqueue(ofd) {
                    *slot = Slot::Free;
                }
            }
        }
        for slot in fds {
            if let Slot::File { ofd, .. } = slot {
                if self.ofds[ofd as usize].refs > u16::MAX - FDS as u16 {
                    return err(Errno::ENFILE);
                }
            }
        }
        for slot in fds {
            if let Slot::File { ofd, .. } = slot {
                self.ofds[ofd as usize].refs += 1;
            }
        }
        self.nodes[parent.cwd as usize].refs += 1;
        Ok(Proc {
            fds,
            console_cloexec: parent.console_cloexec,
            cwd: parent.cwd,
            umask: parent.umask,
        })
    }

    /// Task exit: closes every descriptor and drops the cwd. Returns descriptors closed.
    pub fn exit_proc(&mut self, p: &mut Proc) -> usize {
        let mut n = 0;
        for i in 0..FDS {
            if p.fds[i] != Slot::Free {
                let _ = self.close(p, i as i32);
                n += 1;
            }
        }
        let cwd = core::mem::replace(&mut p.cwd, NONE);
        if cwd != NONE {
            self.unref(cwd);
        }
        n
    }

    /// Exec closes marked descriptors and process-confined kqueues,
    /// including aliases with FD_CLOEXEC cleared. Returns how many.
    pub fn close_on_exec(&mut self, p: &mut Proc) -> usize {
        let mut n = 0;
        for i in 0..FDS {
            if matches!(p.fds[i], Slot::File { ofd, cloexec } if cloexec || self.is_kqueue(ofd))
                || p.console_cloexec[i]
            {
                let _ = self.close(p, i as i32);
                n += 1;
            }
        }
        n
    }

    // ----- accounting (CLEAN deltas, leak tests)

    pub fn live_nodes(&self) -> usize {
        self.nodes.iter().filter(|n| n.kind != Kind::Free).count()
    }
    pub fn live_open_files(&self) -> usize {
        self.ofds.iter().filter(|o| o.refs != 0).count()
    }
    pub fn live_blocks(&self) -> usize {
        self.used.iter().filter(|u| **u).count()
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    // ----- nodes and file bytes

    fn node(&self, n: NodeId) -> &Node {
        &self.nodes[n as usize]
    }
    fn kind(&self, n: NodeId) -> Kind {
        self.nodes[n as usize].kind
    }

    fn alloc_node(&mut self, kind: Kind, perm: u16) -> Result<NodeId> {
        let i = self
            .nodes
            .iter()
            .position(|n| n.kind == Kind::Free)
            .ok_or(Error::Errno(Errno::ENOSPC))?;
        let t = self.tick();
        let ino = self.next_ino;
        self.next_ino += 1;
        self.nodes[i] = Node {
            kind,
            perm,
            ino,
            mtime: t,
            ctime: t,
            birth: t,
            ..Node::FREE
        };
        Ok(i as NodeId)
    }

    fn maybe_free(&mut self, n: NodeId) {
        let node = self.nodes[n as usize];
        if n != ROOT && node.links == 0 && node.refs == 0 && node.kind != Kind::Free {
            for b in node.blocks {
                if b != NONE {
                    self.used[b as usize] = false;
                }
            }
            self.nodes[n as usize] = Node::FREE;
        }
    }

    fn unref(&mut self, n: NodeId) {
        self.nodes[n as usize].refs -= 1;
        self.maybe_free(n);
    }

    fn read_at(&self, n: NodeId, off: u64, out: &mut [u8]) -> usize {
        let node = self.node(n);
        if off >= node.size {
            return 0;
        }
        let len = core::cmp::min(out.len() as u64, node.size - off) as usize;
        let mut done = 0;
        while done < len {
            let pos = off as usize + done;
            let (bi, bo) = (pos / BLOCK, pos % BLOCK);
            let k = core::cmp::min(BLOCK - bo, len - done);
            let b = node.blocks[bi];
            if b == NONE {
                out[done..done + k].fill(0);
            } else {
                out[done..done + k].copy_from_slice(&self.data[b as usize][bo..bo + k]);
            }
            done += k;
        }
        len
    }

    /// Writes all of `src` at `off` or nothing: EFBIG past the per-file limit, ENOSPC when
    /// the block pool cannot hold the new blocks. Gaps read back as zeros.
    fn write_at(&mut self, n: NodeId, off: u64, src: &[u8]) -> Result<()> {
        if src.is_empty() {
            return Ok(());
        }
        let end = off
            .checked_add(src.len() as u64)
            .filter(|e| *e <= MAX_FILE)
            .ok_or(Error::Errno(Errno::EFBIG))?;
        let (first, last) = (
            (off / BLOCK as u64) as usize,
            ((end - 1) / BLOCK as u64) as usize,
        );
        let need = (first..=last)
            .filter(|i| self.nodes[n as usize].blocks[*i] == NONE)
            .count();
        if self.used.iter().filter(|u| !**u).count() < need {
            return err(Errno::ENOSPC);
        }
        for i in first..=last {
            if self.nodes[n as usize].blocks[i] == NONE {
                let b = self.used.iter().position(|u| !*u).expect("counted above");
                self.used[b] = true;
                self.data[b] = [0; BLOCK];
                self.nodes[n as usize].blocks[i] = b as u16;
            }
        }
        let mut done = 0;
        while done < src.len() {
            let pos = off as usize + done;
            let (bi, bo) = (pos / BLOCK, pos % BLOCK);
            let k = core::cmp::min(BLOCK - bo, src.len() - done);
            let b = self.nodes[n as usize].blocks[bi] as usize;
            self.data[b][bo..bo + k].copy_from_slice(&src[done..done + k]);
            done += k;
        }
        let t = self.tick();
        let node = &mut self.nodes[n as usize];
        node.size = node.size.max(end);
        node.mtime = t;
        node.ctime = t;
        Ok(())
    }

    fn truncate_node(&mut self, n: NodeId, len: u64) -> Result<()> {
        if len > MAX_FILE {
            return err(Errno::EFBIG);
        }
        let node = self.nodes[n as usize];
        if len < node.size {
            // Free whole blocks past the end and zero the tail of the last partial block, so a
            // later extension reads zeros.
            let keep = (len as usize).div_ceil(BLOCK);
            for i in keep..FILE_BLOCKS {
                let b = node.blocks[i];
                if b != NONE {
                    self.used[b as usize] = false;
                    self.nodes[n as usize].blocks[i] = NONE;
                }
            }
            if len as usize % BLOCK != 0 {
                let b = node.blocks[len as usize / BLOCK];
                if b != NONE {
                    self.data[b as usize][len as usize % BLOCK..].fill(0);
                }
            }
        }
        let t = self.tick();
        let node = &mut self.nodes[n as usize];
        node.size = len;
        node.mtime = t;
        node.ctime = t;
        Ok(())
    }

    // ----- directories

    fn find(&self, dir: NodeId, name: &[u8]) -> Option<u16> {
        self.dirents
            .iter()
            .position(|d| d.dir == dir && d.name() == name)
            .map(|i| i as u16)
    }

    fn add_entry(&mut self, dir: NodeId, name: &[u8], node: NodeId) -> Result<u16> {
        let i = self
            .dirents
            .iter()
            .position(|d| d.dir == NONE)
            .ok_or(Error::Errno(Errno::ENOSPC))?;
        self.seq += 1;
        let mut d = Dirent {
            dir,
            node,
            len: name.len() as u8,
            seq: self.seq,
            ..Dirent::FREE
        };
        d.name[..name.len()].copy_from_slice(name);
        self.dirents[i] = d;
        let t = self.tick();
        let p = &mut self.nodes[dir as usize];
        p.entries += 1;
        p.mtime = t;
        p.ctime = t;
        let c = &mut self.nodes[node as usize];
        c.links += 1;
        c.ctime = t;
        c.name = i as u16;
        if c.kind == Kind::Dir {
            c.parent = dir;
        }
        Ok(i as u16)
    }

    /// Removes a directory entry; the node lives on while descriptors or a cwd hold it.
    fn remove_entry(&mut self, ent: u16) {
        let d = self.dirents[ent as usize];
        self.dirents[ent as usize] = Dirent::FREE;
        let t = self.tick();
        let p = &mut self.nodes[d.dir as usize];
        p.entries -= 1;
        p.mtime = t;
        p.ctime = t;
        let c = &mut self.nodes[d.node as usize];
        c.links -= 1;
        c.ctime = t;
        if c.name == ent {
            c.name = NONE;
        }
        self.maybe_free(d.node);
    }

    /// Entry names of a directory in creation order (without `.` and `..`).
    pub fn for_each_entry(
        &self,
        p: &Proc,
        path: &[u8],
        mut f: impl FnMut(&[u8], Kind),
    ) -> Result<()> {
        let l = self.lookup(p.cwd, path, true)?;
        let n = l.node.ok_or(Error::Errno(Errno::ENOENT))?;
        if self.kind(n) != Kind::Dir {
            return err(Errno::ENOTDIR);
        }
        let mut idx = [0u16; MAX_DIRENTS];
        let mut k = 0;
        for (i, d) in self.dirents.iter().enumerate() {
            if d.dir == n {
                idx[k] = i as u16;
                k += 1;
            }
        }
        idx[..k].sort_unstable_by_key(|i| self.dirents[*i as usize].seq);
        for i in &idx[..k] {
            let d = &self.dirents[*i as usize];
            f(d.name(), self.kind(d.node));
        }
        Ok(())
    }

    // ----- path resolution

    fn lookup(&self, start: NodeId, path: &[u8], follow: bool) -> Result<Lookup> {
        if path.is_empty() {
            return err(Errno::ENOENT);
        }
        if path.len() >= PATH_MAX {
            return err(Errno::ENAMETOOLONG);
        }
        let mut buf = [0u8; PATH_MAX];
        let mut len = path.len();
        buf[..len].copy_from_slice(path);
        let mut pos = 0;
        let mut cur = if buf[0] == b'/' { ROOT } else { start };
        let mut hops = 0;
        loop {
            while pos < len && buf[pos] == b'/' {
                pos += 1;
            }
            if pos == len {
                return Ok(Lookup {
                    parent: cur,
                    last: Last::Root,
                    node: Some(cur),
                    ent: NONE,
                    slash: true,
                });
            }
            let s = pos;
            while pos < len && buf[pos] != b'/' {
                pos += 1;
            }
            let comp = s..pos;
            if comp.len() > NAME_MAX {
                return err(Errno::ENAMETOOLONG);
            }
            let mut q = pos;
            while q < len && buf[q] == b'/' {
                q += 1;
            }
            let last = q == len;
            let slash = pos < len;
            if self.kind(cur) != Kind::Dir {
                return err(Errno::ENOTDIR);
            }
            let c = &buf[comp.clone()];
            if c == b"." || c == b".." {
                let up = if c == b"." {
                    cur
                } else {
                    self.node(cur).parent
                };
                if last {
                    return Ok(Lookup {
                        parent: cur,
                        last: if c == b"." { Last::Dot } else { Last::DotDot },
                        node: Some(up),
                        ent: NONE,
                        slash,
                    });
                }
                cur = up;
                continue;
            }
            let ent = self.find(cur, c);
            let child = ent.map(|e| self.dirents[e as usize].node);
            let expand = match child {
                Some(ch) if self.kind(ch) == Kind::Symlink => !last || follow || slash,
                _ => false,
            };
            if expand {
                hops += 1;
                if hops > MAXSYMLINKS {
                    return err(Errno::ELOOP);
                }
                let ch = child.expect("matched");
                let tlen = self.node(ch).size as usize;
                if tlen == 0 {
                    return err(Errno::ENOENT);
                }
                let rest = len - pos;
                if tlen + rest >= PATH_MAX {
                    return err(Errno::ENAMETOOLONG);
                }
                let mut nb = [0u8; PATH_MAX];
                nb[tlen..tlen + rest].copy_from_slice(&buf[pos..len]);
                self.read_at(ch, 0, &mut nb[..tlen]);
                buf = nb;
                len = tlen + rest;
                pos = 0;
                if buf[0] == b'/' {
                    cur = ROOT;
                }
                continue;
            }
            if last {
                if let Some(ch) = child {
                    if slash && self.kind(ch) != Kind::Dir {
                        return err(Errno::ENOTDIR);
                    }
                }
                return Ok(Lookup {
                    parent: cur,
                    last: Last::Name(Name::new(c)),
                    node: child,
                    ent: ent.unwrap_or(NONE),
                    slash,
                });
            }
            match child {
                None => return err(Errno::ENOENT),
                Some(ch) => cur = ch,
            }
        }
    }

    fn start_dir(&self, p: &Proc, dirfd: i32, path: &[u8]) -> Result<NodeId> {
        if path.first() == Some(&b'/') || dirfd == AT_FDCWD {
            return Ok(p.cwd);
        }
        let n = self.file_node(p, dirfd)?;
        if self.kind(n) != Kind::Dir {
            return err(Errno::ENOTDIR);
        }
        Ok(n)
    }

    fn lookup_at(&self, p: &Proc, dirfd: i32, path: &[u8], follow: bool) -> Result<Lookup> {
        let start = self.start_dir(p, dirfd, path)?;
        self.lookup(start, path, follow)
    }

    // ----- descriptors

    /// Allocate an anonymous kqueue description. Its index is the event
    /// engine key until the last alias closes. No file node backs it.
    pub fn kqueue(&mut self, p: &mut Proc, limit: usize) -> Result<(i32, u16)> {
        let fd = Self::free_fd(p, 0)?;
        let mut live = [false; MAX_OPEN];
        for slot in p.fds {
            if let Slot::File { ofd, .. } = slot {
                live[ofd as usize] = self.is_kqueue(ofd);
            }
        }
        if live.iter().filter(|&&q| q).count() >= limit {
            return err(Errno::EMFILE);
        }
        let i = self
            .ofds
            .iter()
            .position(|o| o.refs == 0)
            .ok_or(Errno::ENFILE)?;
        self.ofds[i] = Ofd {
            refs: 1,
            flags: O_RDWR,
            ..Ofd::FREE
        };
        p.fds[fd] = Slot::File {
            ofd: i as u16,
            cloexec: true,
        };
        Ok((fd as i32, i as u16))
    }

    pub fn is_kqueue(&self, ofd: u16) -> bool {
        self.ofds
            .get(ofd as usize)
            .is_some_and(|o| o.refs != 0 && o.node == NONE)
    }

    fn ofd_index(&self, p: &Proc, fd: i32) -> Result<usize> {
        // Never index the node table with an anonymous queue description.
        match p.slot(fd) {
            Slot::File { ofd, .. } if self.is_kqueue(ofd) => err(Errno::EINVAL),
            Slot::File { ofd, .. } => Ok(ofd as usize),
            Slot::Console(c) => Err(Error::Console(c)),
            Slot::Free => err(Errno::EBADF),
        }
    }

    fn file_node(&self, p: &Proc, fd: i32) -> Result<NodeId> {
        self.ofd_index(p, fd).map(|i| self.ofds[i].node)
    }

    fn free_fd(p: &Proc, from: usize) -> Result<usize> {
        (from..FDS)
            .find(|i| p.fds[*i] == Slot::Free)
            .ok_or(Error::Errno(Errno::EMFILE))
    }

    // ----- calls

    /// `open(2)` / `openat(2)`. Returns the lowest free descriptor.
    pub fn open(
        &mut self,
        p: &mut Proc,
        dirfd: i32,
        path: &[u8],
        flags: u32,
        mode: u32,
    ) -> Result<i32> {
        if flags & !OPEN_MODELED != 0 {
            return Err(Error::Unsupported("open_flags"));
        }
        if flags & O_ACCMODE == O_ACCMODE {
            return err(Errno::EINVAL);
        }
        // The descriptor is reserved before the lookup, so a full table wins over ENOENT.
        let fd = Self::free_fd(p, 0)?;
        // Reserve both slots before O_CREAT or O_TRUNC can mutate the tree.
        let i = self
            .ofds
            .iter()
            .position(|o| o.refs == 0)
            .ok_or(Error::Errno(Errno::ENFILE))?;
        let excl = flags & (O_CREAT | O_EXCL) == O_CREAT | O_EXCL;
        let follow = flags & (O_NOFOLLOW | O_SYMLINK) == 0 && !excl;
        let l = self.lookup_at(p, dirfd, path, follow)?;
        let write = flags & O_ACCMODE != O_RDONLY;
        let node = match l.node {
            None => {
                if flags & O_CREAT == 0 || l.slash {
                    return err(Errno::ENOENT);
                }
                let Last::Name(name) = l.last else {
                    unreachable!("only named lookups miss")
                };
                let n = self.alloc_node(Kind::File, (mode as u16) & 0o7777 & !p.umask)?;
                if let Err(e) = self.add_entry(l.parent, name.get(), n) {
                    self.maybe_free(n);
                    return Err(e);
                }
                n
            }
            Some(n) => {
                if excl {
                    return err(Errno::EEXIST);
                }
                match self.kind(n) {
                    Kind::Symlink if flags & O_SYMLINK == 0 => return err(Errno::ELOOP),
                    Kind::Dir if write || flags & (O_CREAT | O_TRUNC) != 0 => {
                        return err(Errno::EISDIR)
                    }
                    _ => {}
                }
                if flags & O_DIRECTORY != 0 && self.kind(n) != Kind::Dir {
                    return err(Errno::ENOTDIR);
                }
                // Darwin truncates even with O_RDONLY (observed, misc.truncro).
                if flags & O_TRUNC != 0 && self.kind(n) == Kind::File {
                    self.truncate_node(n, 0)?;
                }
                if l.ent != NONE {
                    self.nodes[n as usize].name = l.ent;
                }
                n
            }
        };
        self.ofds[i] = Ofd {
            node,
            flags: flags & (O_ACCMODE | STATUS_FLAGS),
            offset: 0,
            refs: 1,
        };
        self.nodes[node as usize].refs += 1;
        let ofd = i as u16;
        p.fds[fd] = Slot::File {
            ofd,
            cloexec: flags & O_CLOEXEC != 0,
        };
        Ok(fd as i32)
    }

    pub fn close(&mut self, p: &mut Proc, fd: i32) -> Result<()> {
        let slot = p.slot(fd);
        if slot == Slot::Free {
            return err(Errno::EBADF);
        }
        p.fds[fd as usize] = Slot::Free;
        p.console_cloexec[fd as usize] = false;
        if let Slot::File { ofd, .. } = slot {
            let o = &mut self.ofds[ofd as usize];
            o.refs -= 1;
            if o.refs == 0 {
                let n = o.node;
                *o = Ofd::FREE;
                if n != NONE {
                    self.unref(n);
                }
            }
        }
        Ok(())
    }

    fn dup_into(&mut self, p: &mut Proc, fd: i32, to: usize, cloexec: bool) -> Result<i32> {
        let slot = p.slot(fd);
        match slot {
            Slot::Free => return err(Errno::EBADF),
            Slot::Console(_) => {
                p.fds[to] = slot;
                p.console_cloexec[to] = cloexec;
            }
            Slot::File { ofd, .. } => {
                self.ofds[ofd as usize].refs += 1;
                p.fds[to] = Slot::File { ofd, cloexec };
            }
        }
        Ok(to as i32)
    }

    pub fn dup(&mut self, p: &mut Proc, fd: i32) -> Result<i32> {
        if p.slot(fd) == Slot::Free {
            return err(Errno::EBADF);
        }
        let to = Self::free_fd(p, 0)?;
        self.dup_into(p, fd, to, false)
    }

    pub fn dup2(&mut self, p: &mut Proc, fd: i32, to: i32) -> Result<i32> {
        if p.slot(fd) == Slot::Free {
            return err(Errno::EBADF);
        }
        let t = usize::try_from(to)
            .ok()
            .filter(|t| *t < FDS)
            .ok_or(Error::Errno(Errno::EBADF))?;
        if fd == to {
            return Ok(to);
        }
        if p.fds[t] != Slot::Free {
            self.close(p, to)?;
        }
        self.dup_into(p, fd, t, false)
    }

    pub fn fcntl(&mut self, p: &mut Proc, fd: i32, cmd: i32, arg: u64) -> Result<u64> {
        let slot = p.slot(fd);
        if slot == Slot::Free {
            return err(Errno::EBADF);
        }
        match cmd {
            F_DUPFD | F_DUPFD_CLOEXEC => {
                let from = usize::try_from(arg as i32).map_err(|_| Error::Errno(Errno::EINVAL))?;
                if from >= FDS {
                    return err(Errno::EINVAL);
                }
                let to = Self::free_fd(p, from)?;
                self.dup_into(p, fd, to, cmd == F_DUPFD_CLOEXEC)
                    .map(|v| v as u64)
            }
            F_GETFD => Ok(match slot {
                Slot::File { cloexec: true, .. } => FD_CLOEXEC as u64,
                Slot::Console(_) if p.console_cloexec[fd as usize] => FD_CLOEXEC as u64,
                _ => 0,
            }),
            F_SETFD => {
                if let Slot::File { ofd, .. } = slot {
                    p.fds[fd as usize] = Slot::File {
                        ofd,
                        cloexec: arg as u32 & FD_CLOEXEC != 0,
                    };
                    Ok(0)
                } else {
                    p.console_cloexec[fd as usize] = arg as u32 & FD_CLOEXEC != 0;
                    Ok(0)
                }
            }
            F_GETFL | F_SETFL => {
                let i = match slot {
                    Slot::File { ofd, .. } => ofd as usize,
                    _ => self.ofd_index(p, fd)?,
                };
                let o = &mut self.ofds[i];
                if cmd == F_GETFL {
                    return Ok(o.flags as u64);
                }
                o.flags = (o.flags & !STATUS_FLAGS) | (arg as u32 & STATUS_FLAGS);
                Ok(0)
            }
            _ => Err(Error::Unsupported("fcntl_cmd")),
        }
    }

    /// `fcntl(F_GETPATH)`: the absolute path by the name last used for the file, into `out`
    /// with a NUL (MAXPATHLEN buffer). ENOENT once that name is gone.
    pub fn getpath(&self, p: &Proc, fd: i32, out: &mut [u8; PATH_MAX]) -> Result<usize> {
        let n = self.file_node(p, fd)?;
        self.path_of(n, out)
    }

    fn path_of(&self, n: NodeId, out: &mut [u8; PATH_MAX]) -> Result<usize> {
        if n == ROOT {
            out[0] = b'/';
            out[1] = 0;
            return Ok(1);
        }
        // Build right to left, then move to the front.
        let mut end = PATH_MAX - 1;
        let mut cur = n;
        while cur != ROOT {
            let e = self.node(cur).name;
            if e == NONE {
                return err(Errno::ENOENT);
            }
            let d = &self.dirents[e as usize];
            let need = d.len as usize + 1;
            if need > end {
                return err(Errno::ENAMETOOLONG);
            }
            out[end - d.len as usize..end].copy_from_slice(d.name());
            end -= need;
            out[end] = b'/';
            cur = d.dir;
        }
        let len = PATH_MAX - 1 - end;
        out.copy_within(end..PATH_MAX - 1, 0);
        out[len] = 0;
        Ok(len)
    }

    pub fn read(&mut self, p: &mut Proc, fd: i32, buf: &mut [u8]) -> Result<usize> {
        let i = self.ofd_index(p, fd)?;
        let o = self.ofds[i];
        if self.node(o.node).pipe_head.is_some() {
            let count = self.pipe_peek(p, fd, buf)?;
            self.pipe_consume(p, fd, count)?;
            return Ok(count);
        }
        let n = self.io_check(o, false, buf.len())?;
        let k = self.read_at(n, o.offset, buf);
        self.ofds[i].offset += k as u64;
        Ok(k)
    }

    pub fn pread(&mut self, p: &mut Proc, fd: i32, buf: &mut [u8], off: i64) -> Result<usize> {
        let i = self.ofd_index(p, fd)?;
        if self.node(self.ofds[i].node).pipe_head.is_some() {
            return err(Errno::ESPIPE);
        }
        let n = self.io_check(self.ofds[i], false, buf.len())?;
        let off = u64::try_from(off).map_err(|_| Error::Errno(Errno::EINVAL))?;
        Ok(self.read_at(n, off, buf))
    }

    pub fn write(&mut self, p: &mut Proc, fd: i32, src: &[u8]) -> Result<usize> {
        let i = self.ofd_index(p, fd)?;
        let o = self.ofds[i];
        if self.node(o.node).pipe_head.is_some() {
            return self.pipe_write(o, src);
        }
        let n = self.io_check(o, true, src.len())?;
        let off = if o.flags & O_APPEND != 0 {
            self.node(n).size
        } else {
            o.offset
        };
        self.write_at(n, off, src)?;
        self.ofds[i].offset = off + src.len() as u64;
        Ok(src.len())
    }

    /// Darwin `pwrite` writes at `off` even on an O_APPEND descriptor (observed, darwin.out).
    pub fn pwrite(&mut self, p: &mut Proc, fd: i32, src: &[u8], off: i64) -> Result<usize> {
        let i = self.ofd_index(p, fd)?;
        if self.node(self.ofds[i].node).pipe_head.is_some() {
            return err(Errno::ESPIPE);
        }
        let n = self.io_check(self.ofds[i], true, src.len())?;
        let off = u64::try_from(off).map_err(|_| Error::Errno(Errno::EINVAL))?;
        self.write_at(n, off, src)?;
        Ok(src.len())
    }

    fn io_check(&self, o: Ofd, write: bool, len: usize) -> Result<NodeId> {
        if len > i32::MAX as usize {
            return err(Errno::EINVAL);
        }
        if (write && !o.writable()) || (!write && !o.readable()) {
            return err(Errno::EBADF);
        }
        match self.kind(o.node) {
            Kind::Dir => err(Errno::EISDIR),
            // Reading an O_SYMLINK descriptor is EPERM (observed); writing one is unverified.
            Kind::Symlink if !write => err(Errno::EPERM),
            Kind::Symlink => Err(Error::Unsupported("write_symlink")),
            _ => Ok(o.node),
        }
    }

    pub fn lseek(&mut self, p: &mut Proc, fd: i32, off: i64, whence: i32) -> Result<i64> {
        let i = self.ofd_index(p, fd)?;
        let o = self.ofds[i];
        if self.node(o.node).pipe_head.is_some() {
            return err(Errno::ESPIPE);
        }
        let base: i64 = match whence {
            SEEK_SET => 0,
            SEEK_CUR => o.offset as i64,
            SEEK_END => self.stat_node(o.node).size,
            3 | 4 => return Err(Error::Unsupported("seek_hole_data")),
            _ => return err(Errno::EINVAL),
        };
        let new = base
            .checked_add(off)
            .filter(|v| *v >= 0)
            .ok_or(Error::Errno(Errno::EINVAL))?;
        self.ofds[i].offset = new as u64;
        Ok(new)
    }

    /// Darwin gives EINVAL (not EBADF) for a descriptor not open for writing (observed).
    pub fn ftruncate(&mut self, p: &mut Proc, fd: i32, len: i64) -> Result<()> {
        let i = self.ofd_index(p, fd)?;
        let o = self.ofds[i];
        if self.node(o.node).pipe_head.is_some() {
            return err(Errno::EINVAL);
        }
        if len < 0 || !o.writable() || self.kind(o.node) != Kind::File {
            return err(Errno::EINVAL);
        }
        self.truncate_node(o.node, len as u64)
    }

    fn stat_node(&self, n: NodeId) -> Stat {
        let node = self.node(n);
        let (ty, nlink, size, blocks) = match node.kind {
            // APFS-observed shape: size 32 * (entries + 2), nlink entries + 2, no blocks.
            Kind::Dir => {
                let e = node.entries as i64;
                (S_IFDIR, (e + 2) as u16, 32 * (e + 2), 0)
            }
            Kind::File if node.pipe_head.is_some() => (S_IFIFO, 0, node.size as i64, 0),
            Kind::Symlink => (S_IFLNK, node.links, node.size as i64, 0),
            // 512-byte units of the 4096-byte allocation units holding written data; holes
            // are not counted (observed: 20001 bytes with one byte written at 20000 is 8).
            _ => (
                S_IFREG,
                node.links,
                node.size as i64,
                self.alloc_units(n) * 8,
            ),
        };
        let ts = |t: u64| Timespec {
            sec: t as i64,
            nsec: 0,
        };
        Stat {
            dev: DEV,
            mode: ty | node.perm,
            nlink,
            ino: node.ino,
            uid: 0,
            gid: 0,
            rdev: 0,
            atime: ts(node.mtime),
            mtime: ts(node.mtime),
            ctime: ts(node.ctime),
            birthtime: ts(node.birth),
            size,
            blocks,
            blksize: BLKSIZE,
            flags: 0,
            gen: 0,
        }
    }

    fn alloc_units(&self, n: NodeId) -> i64 {
        const PER: usize = BLKSIZE as usize / BLOCK;
        self.node(n)
            .blocks
            .chunks(PER)
            .filter(|c| c.iter().any(|b| *b != NONE))
            .count() as i64
    }

    pub fn fstat(&self, p: &Proc, fd: i32) -> Result<Stat> {
        self.file_node(p, fd).map(|n| self.stat_node(n))
    }

    /// `stat` (follow) / `lstat` (no follow) / `fstatat` with AT_SYMLINK_NOFOLLOW.
    pub fn stat(&self, p: &Proc, dirfd: i32, path: &[u8], follow: bool) -> Result<Stat> {
        let l = self.lookup_at(p, dirfd, path, follow)?;
        l.node
            .map(|n| self.stat_node(n))
            .ok_or(Error::Errno(Errno::ENOENT))
    }

    pub fn mkdir(&mut self, p: &mut Proc, dirfd: i32, path: &[u8], mode: u32) -> Result<()> {
        let l = self.lookup_at(p, dirfd, path, false)?;
        let Last::Name(name) = l.last else {
            return err(Errno::EEXIST);
        };
        if l.node.is_some() {
            return err(Errno::EEXIST);
        }
        let n = self.alloc_node(Kind::Dir, (mode as u16) & 0o777 & !p.umask)?;
        if let Err(e) = self.add_entry(l.parent, name.get(), n) {
            self.maybe_free(n);
            return Err(e);
        }
        Ok(())
    }

    pub fn rmdir(&mut self, p: &mut Proc, dirfd: i32, path: &[u8]) -> Result<()> {
        let l = self.lookup_at(p, dirfd, path, false)?;
        match l.last {
            Last::Dot => return err(Errno::EINVAL),
            // `x/..` is EINVAL (observed); `/` itself is unverified on the reference Mac.
            Last::DotDot => return err(Errno::EINVAL),
            Last::Root => return err(Errno::EBUSY),
            Last::Name(_) => {}
        }
        let n = l.node.ok_or(Error::Errno(Errno::ENOENT))?;
        if self.kind(n) != Kind::Dir {
            return err(Errno::ENOTDIR);
        }
        if self.node(n).entries != 0 {
            return err(Errno::ENOTEMPTY);
        }
        self.remove_entry(l.ent);
        Ok(())
    }

    pub fn unlink(&mut self, p: &mut Proc, dirfd: i32, path: &[u8]) -> Result<()> {
        let l = self.lookup_at(p, dirfd, path, false)?;
        let n = l.node.ok_or(Error::Errno(Errno::ENOENT))?;
        if self.kind(n) == Kind::Dir {
            return err(Errno::EPERM);
        }
        self.remove_entry(l.ent);
        Ok(())
    }

    /// `unlinkat(2)`: AT_REMOVEDIR selects rmdir.
    pub fn unlinkat(&mut self, p: &mut Proc, dirfd: i32, path: &[u8], flag: u32) -> Result<()> {
        match flag {
            0 => self.unlink(p, dirfd, path),
            AT_REMOVEDIR => self.rmdir(p, dirfd, path),
            _ => err(Errno::EINVAL),
        }
    }

    pub fn rename(
        &mut self,
        p: &mut Proc,
        fromfd: i32,
        from: &[u8],
        tofd: i32,
        to: &[u8],
    ) -> Result<()> {
        let f = self.lookup_at(p, fromfd, from, false)?;
        let t = self.lookup_at(p, tofd, to, false)?;
        let src = f.node.ok_or(Error::Errno(Errno::ENOENT))?;
        match (f.last, t.last) {
            (Last::Root, _) | (_, Last::Root) => return err(Errno::EBUSY),
            (Last::Name(_), Last::Name(_)) => {}
            _ => return err(Errno::EINVAL),
        }
        let Last::Name(tname) = t.last else {
            unreachable!()
        };
        let src_dir = self.kind(src) == Kind::Dir;
        if src_dir {
            // A directory cannot move below itself.
            let mut c = t.parent;
            loop {
                if c == src {
                    return err(Errno::EINVAL);
                }
                if c == ROOT {
                    break;
                }
                c = self.node(c).parent;
            }
        }
        if let Some(dst) = t.node {
            if dst == src {
                return Ok(());
            }
            let dst_dir = self.kind(dst) == Kind::Dir;
            match (src_dir, dst_dir) {
                (true, false) => return err(Errno::ENOTDIR),
                (false, true) => return err(Errno::EISDIR),
                (true, true) if self.node(dst).entries != 0 => return err(Errno::ENOTEMPTY),
                _ => {}
            }
            self.remove_entry(t.ent);
        }
        // Move the entry in place so the node keeps its F_GETPATH name.
        let t_now = self.tick();
        let old_dir = self.dirents[f.ent as usize].dir;
        {
            let d = &mut self.dirents[f.ent as usize];
            d.dir = t.parent;
            d.len = tname.len;
            d.name = tname.b;
        }
        self.nodes[old_dir as usize].entries -= 1;
        self.nodes[old_dir as usize].mtime = t_now;
        self.nodes[t.parent as usize].entries += 1;
        self.nodes[t.parent as usize].mtime = t_now;
        let s = &mut self.nodes[src as usize];
        s.ctime = t_now;
        if src_dir {
            s.parent = t.parent;
        }
        Ok(())
    }

    /// `link(2)`. Darwin follows a symlink given as the existing name (observed).
    pub fn link(&mut self, p: &mut Proc, from: &[u8], to: &[u8]) -> Result<()> {
        self.linkat(p, AT_FDCWD, from, AT_FDCWD, to, AT_SYMLINK_FOLLOW)
    }

    pub fn linkat(
        &mut self,
        p: &mut Proc,
        fromfd: i32,
        from: &[u8],
        tofd: i32,
        to: &[u8],
        flag: u32,
    ) -> Result<()> {
        if flag & !AT_SYMLINK_FOLLOW != 0 {
            return err(Errno::EINVAL);
        }
        let f = self.lookup_at(p, fromfd, from, flag & AT_SYMLINK_FOLLOW != 0)?;
        let src = f.node.ok_or(Error::Errno(Errno::ENOENT))?;
        if self.kind(src) == Kind::Dir {
            return err(Errno::EPERM);
        }
        let t = self.lookup_at(p, tofd, to, false)?;
        let Last::Name(name) = t.last else {
            return err(Errno::EEXIST);
        };
        if t.node.is_some() {
            return err(Errno::EEXIST);
        }
        if self.node(src).links == u16::MAX {
            return err(Errno::EMLINK);
        }
        self.add_entry(t.parent, name.get(), src).map(|_| ())
    }

    /// `symlink(2)`. The link's mode is 0777 under the umask (observed 0755 with umask 022).
    /// An empty target is accepted, as on Darwin.
    pub fn symlink(&mut self, p: &mut Proc, target: &[u8], dirfd: i32, path: &[u8]) -> Result<()> {
        if target.len() >= PATH_MAX {
            return err(Errno::ENAMETOOLONG);
        }
        let l = self.lookup_at(p, dirfd, path, false)?;
        let Last::Name(name) = l.last else {
            return err(Errno::EEXIST);
        };
        if l.node.is_some() {
            return err(Errno::EEXIST);
        }
        let n = self.alloc_node(Kind::Symlink, 0o777 & !p.umask)?;
        let r = self
            .write_at(n, 0, target)
            .and_then(|_| self.add_entry(l.parent, name.get(), n));
        if let Err(e) = r {
            self.maybe_free(n);
            return Err(e);
        }
        Ok(())
    }

    /// `readlink(2)`: copies at most `buf.len()` bytes, no NUL.
    pub fn readlink(&self, p: &Proc, dirfd: i32, path: &[u8], buf: &mut [u8]) -> Result<usize> {
        let l = self.lookup_at(p, dirfd, path, false)?;
        let n = l.node.ok_or(Error::Errno(Errno::ENOENT))?;
        if self.kind(n) != Kind::Symlink {
            return err(Errno::EINVAL);
        }
        Ok(self.read_at(n, 0, buf))
    }

    pub fn chdir(&mut self, p: &mut Proc, path: &[u8]) -> Result<()> {
        let l = self.lookup(p.cwd, path, true)?;
        let n = l.node.ok_or(Error::Errno(Errno::ENOENT))?;
        self.set_cwd(p, n)
    }

    pub fn fchdir(&mut self, p: &mut Proc, fd: i32) -> Result<()> {
        let n = self.file_node(p, fd)?;
        self.set_cwd(p, n)
    }

    fn set_cwd(&mut self, p: &mut Proc, n: NodeId) -> Result<()> {
        if self.kind(n) != Kind::Dir {
            return err(Errno::ENOTDIR);
        }
        self.nodes[n as usize].refs += 1;
        let old = core::mem::replace(&mut p.cwd, n);
        self.unref(old);
        Ok(())
    }

    /// `access(2)` with F_OK only: permission bits are not enforced in this VFS.
    pub fn exists(&self, p: &Proc, path: &[u8]) -> Result<()> {
        self.stat(p, AT_FDCWD, path, true).map(|_| ())
    }
}
