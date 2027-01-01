#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a temporary copy of the crate and require the
tests to fail. Most mutants put back the Linux (or naive) behavior the Darwin capture ruled out.

Run: python3 kernel/vfs/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
V = "src/vfs.rs"

MUTANTS = [
    # Darwin-observed rules (darwin.out) with the Linux or naive alternative.
    ("unlink dir is EISDIR (Linux)", V, "if self.kind(n) == Kind::Dir {\n            return err(Errno::EPERM);",
     "if self.kind(n) == Kind::Dir {\n            return err(Errno::EISDIR);"),
    ("rmdir x/.. is ENOTEMPTY (Linux)", V, "Last::DotDot => return err(Errno::EINVAL),", "Last::DotDot => return err(Errno::ENOTEMPTY),"),
    ("rename x/. is EBUSY (Linux)", V, "_ => return err(Errno::EINVAL),\n        }\n        let Last::Name(tname)",
     "_ => return err(Errno::EBUSY),\n        }\n        let Last::Name(tname)"),
    ("create with trailing slash is EISDIR (Linux)", V, "if flags & O_CREAT == 0 || l.slash {\n                    return err(Errno::ENOENT);",
     "if flags & O_CREAT == 0 {\n                    return err(Errno::ENOENT);\n                }\n                if l.slash {\n                    return err(Errno::EISDIR);"),
    ("pwrite honors O_APPEND (Linux)", V, "let off = u64::try_from(off).map_err(|_| Error::Errno(Errno::EINVAL))?;\n        self.write_at(n, off, src)?;",
     "let mut off = u64::try_from(off).map_err(|_| Error::Errno(Errno::EINVAL))?;\n        if self.ofds[i].flags & O_APPEND != 0 {\n            off = self.node(n).size;\n        }\n        self.write_at(n, off, src)?;"),
    ("link does not follow a symlink (Linux)", V, "self.linkat(p, AT_FDCWD, from, AT_FDCWD, to, AT_SYMLINK_FOLLOW)", "self.linkat(p, AT_FDCWD, from, AT_FDCWD, to, 0)"),
    ("symlink mode ignores umask (Linux 0777)", V, "Kind::Symlink, 0o777 & !p.umask", "Kind::Symlink, 0o777"),
    ("directory size is a fixed 4096 (ext4)", V, "(S_IFDIR, (e + 2) as u16, 32 * (e + 2), 0)", "(S_IFDIR, (e + 2) as u16, 4096, 8)"),
    ("holes count as blocks", V, "self.alloc_units(n) * 8", "node.size.div_ceil(4096) as i64 * 8"),
    ("read on O_SYMLINK fd unsupported", V, "Kind::Symlink if !write => err(Errno::EPERM),", "Kind::Symlink if !write => Err(Error::Unsupported(\"read_symlink\")),"),
    ("O_RDONLY|O_TRUNC does not truncate", V, "if flags & O_TRUNC != 0 && self.kind(n) == Kind::File {", "if flags & O_TRUNC != 0 && write && self.kind(n) == Kind::File {"),
    ("F_GETPATH keeps the first name", V, "if l.ent != NONE {\n                    self.nodes[n as usize].name = l.ent;", "if false {\n                    self.nodes[n as usize].name = l.ent;"),
    ("ftruncate read-only is EBADF", V, "if len < 0 || !o.writable() || self.kind(o.node) != Kind::File {\n            return err(Errno::EINVAL);",
     "if !o.writable() {\n            return err(Errno::EBADF);\n        }\n        if len < 0 || self.kind(o.node) != Kind::File {\n            return err(Errno::EINVAL);"),
    ("rename between hard links removes one", V, "if dst == src {\n                return Ok(());\n            }", ""),
    # Containment and limits.
    ("absolute path starts at cwd", V, "let mut cur = if buf[0] == b'/' { ROOT } else { start };", "let mut cur = start;"),
    ("absolute symlink target starts at cwd", V, "if buf[0] == b'/' {\n                    cur = ROOT;\n                }", ""),
    ("33 symlink hops allowed", V, "if hops > MAXSYMLINKS {", "if hops > MAXSYMLINKS + 1 {"),
    ("path of PATH_MAX bytes accepted", V, "if path.len() >= PATH_MAX {\n            return err(Errno::ENAMETOOLONG);", "if path.len() > PATH_MAX {\n            return err(Errno::ENAMETOOLONG);"),
    ("O_EXCL follows a symlink", V, "let follow = flags & (O_NOFOLLOW | O_SYMLINK) == 0 && !excl;", "let follow = flags & (O_NOFOLLOW | O_SYMLINK) == 0;"),
    ("premature pipe EOF", "src/vfs/pipe.rs", "node.size == 0 && node.refs == 2", "node.size == 0 && node.refs == 1"),
    ("ignore final reader close", "src/vfs/pipe.rs", "if node.refs == 1 {", "if node.refs == 0 {"),
    ("partial atomic pipe write", "src/vfs/pipe.rs", "src.len() <= PIPE_BUF", "src.len() < PIPE_BUF"),
    # Descriptors and bytes.
    ("read does not advance the shared offset", V, "self.ofds[i].offset += k as u64;", ""),
    ("dup keeps FD_CLOEXEC", V, "let to = Self::free_fd(p, 0)?;\n        self.dup_into(p, fd, to, false)", "let to = Self::free_fd(p, 0)?;\n        self.dup_into(p, fd, to, true)"),
    ("truncate leaves old bytes in the tail", V, "self.data[b as usize][len as usize % BLOCK..].fill(0);", ""),
    ("partial write on ENOSPC", V, "if self.used.iter().filter(|u| !**u).count() < need {\n            return err(Errno::ENOSPC);\n        }", ""),
    ("exit keeps the cwd reference", V, "if cwd != NONE {\n            self.unref(cwd);\n        }", ""),
    ("unsupported flags tolerated", V, "if flags & !OPEN_MODELED != 0 {", "if false {"),
    # B05 pre-integration (tests/b05.rs).
    ("exit closes only B05's 8 descriptors", V, "let mut n = 0;\n        for i in 0..FDS {\n            if p.fds[i] != Slot::Free {", "let mut n = 0;\n        for i in 0..8 {\n            if p.fds[i] != Slot::Free {"),
    ("console streams start at fd 1", V, "*s = Slot::Console(i as u8);", "*s = Slot::Console(i as u8 + 1);"),
    ("stat size at wrong offset", "src/stat.rs", "pub const SIZE: usize = 96;", "pub const SIZE: usize = 100;"),
]


def main():
    tmp = tempfile.mkdtemp(prefix="tirol-f01-mutants-")
    try:
        # Copy the sibling crates too: tests/b05.rs uses ../tasks (and its path deps).
        kernel = os.path.join(tmp, "kernel")
        shutil.copytree(os.path.dirname(HERE), kernel, ignore=shutil.ignore_patterns("target"))
        crate = os.path.join(kernel, "vfs")
        env = dict(os.environ, CARGO_TARGET_DIR=os.path.join(tmp, "target"))
        run = lambda: subprocess.run(["cargo", "test", "--quiet", "--locked"], cwd=crate, env=env,
                                     capture_output=True)
        base = run()
        if base.returncode != 0:
            sys.exit("unmutated tests fail:\n" + base.stderr.decode()[-2000:])
        survivors = []
        for name, path, old, new in MUTANTS:
            p = os.path.join(crate, path)
            src = open(p).read()
            if src.count(old) != 1:
                sys.exit(f"mutant '{name}': pattern found {src.count(old)} times in {path}")
            open(p, "w").write(src.replace(old, new))
            r = run()
            open(p, "w").write(src)
            status = "killed" if r.returncode != 0 else "SURVIVED"
            print(f"{status:8} {name}")
            if r.returncode == 0:
                survivors.append(name)
        print(f"{len(MUTANTS) - len(survivors)}/{len(MUTANTS)} mutants killed")
        sys.exit(1 if survivors else 0)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
