#!/usr/bin/env python3
"""F01 host model: replay vectors/ops.txt on a real host directory and print one result line per op.

Usage: python3 -I host_model.py OPS_TXT [--keep DIR]

Builds the tree in a fresh temporary directory, chdirs into it and runs every `op` line with the
host's own libc through `os`. `host-skip` lines are printed as `<id> skipped host` and never run, so
nothing leaves the case directory. Output is the portable result grammar shared with the Rust
replay (see README.md). Python 3.9+ (the reference Mac ships 3.9.6). Original Tirol code, Apache-2.0.
"""
import ctypes
import ctypes.util
import errno
import os
import platform
import stat as st
import sys
import tempfile

LIBC = ctypes.CDLL(ctypes.util.find_library("c"), use_errno=True)


def unescape(tok):
    if tok == '""':
        return b""
    out = bytearray()
    raw = tok.encode("utf-8")
    i = 0
    while i < len(raw):
        if raw[i : i + 2] == b"\\x":
            out.append(int(raw[i + 2 : i + 4], 16))
            i += 4
        else:
            out.append(raw[i])
            i += 1
    return bytes(out)


def esc(b):
    """Bytes to printable token: ASCII graphic stays, everything else is \\xNN."""
    return "".join(chr(c) if 0x21 <= c < 0x7F and c != 0x5C else "\\x%02x" % c for c in b) or '""'


def num(tok):
    return int(tok, 0)


# Darwin flag values the reference Mac's Python 3.9 does not export (sys/fcntl.h, public interface).
DARWIN_FALLBACK = {"O_SYMLINK": 0x200000}


def flags(tok):
    v = 0
    for name in tok.split("|"):
        f = getattr(os, name, None)
        if f is None and sys.platform == "darwin":
            f = DARWIN_FALLBACK.get(name)
        if f is None:
            raise Unsupported(name)
        v |= f
    return v


WHENCE = {"SEEK_SET": 0, "SEEK_CUR": 1, "SEEK_END": 2}


class Unsupported(Exception):
    pass


def kind(mode):
    for test, name in ((st.S_ISREG, "reg"), (st.S_ISDIR, "dir"), (st.S_ISLNK, "lnk")):
        if test(mode):
            return name
    return "other"


class Model:
    def __init__(self, root):
        self.root = os.path.realpath(root)
        self.fds = {}
        self.inos = {}
        probe = os.open(os.devnull, os.O_RDONLY)
        os.close(probe)
        self.base = probe

    def ino(self, s):
        key = (s.st_dev, s.st_ino)
        return self.inos.setdefault(key, "I%d" % (len(self.inos) + 1))

    def stat_line(self, s):
        return "type=%s perm=%04o nlink=%d size=%d ino=%s blocks=%d blksize=%d" % (
            kind(s.st_mode), st.S_IMODE(s.st_mode), s.st_nlink, s.st_size, self.ino(s),
            s.st_blocks, s.st_blksize)

    def fd(self, label):
        return self.fds[label]

    def rel(self, fdnum):
        return "fd=%d" % (fdnum - self.base)

    def run(self, call, a):
        if call == "open":
            fd = os.open(unescape(a[1]), flags(a[2]), num(a[3]))
            self.fds[a[0]] = fd
            return self.rel(fd)
        if call == "close":
            os.close(self.fd(a[0]))
            return ""
        if call == "closefd":
            os.close(self.base + num(a[0]))
            return ""
        if call == "read":
            b = os.read(self.fd(a[0]), num(a[1]))
            return "n=%d data=%s" % (len(b), b.hex())
        if call == "pread":
            b = os.pread(self.fd(a[0]), num(a[1]), num(a[2]))
            return "n=%d data=%s" % (len(b), b.hex())
        if call == "write":
            return "n=%d" % os.write(self.fd(a[0]), bytes.fromhex(a[1]))
        if call == "pwrite":
            return "n=%d" % os.pwrite(self.fd(a[0]), bytes.fromhex(a[1]), num(a[2]))
        if call == "lseek":
            wh = WHENCE.get(a[2])
            return "off=%d" % os.lseek(self.fd(a[0]), num(a[1]), num(a[2]) if wh is None else wh)
        if call == "dup":
            fd = os.dup(self.fd(a[0]))
            self.fds[a[1]] = fd
            return self.rel(fd)
        if call == "dup2":
            fd = os.dup2(self.fd(a[0]), self.base + num(a[2]))
            self.fds[a[1]] = fd
            return self.rel(fd)
        if call == "fstat":
            return self.stat_line(os.fstat(self.fd(a[0])))
        if call == "stat":
            return self.stat_line(os.stat(unescape(a[0])))
        if call == "lstat":
            return self.stat_line(os.lstat(unescape(a[0])))
        if call == "mkdir":
            os.mkdir(unescape(a[0]), num(a[1]))
            return ""
        if call == "rmdir":
            os.rmdir(unescape(a[0]))
            return ""
        if call == "unlink":
            os.unlink(unescape(a[0]))
            return ""
        if call == "rename":
            os.rename(unescape(a[0]), unescape(a[1]))
            return ""
        if call == "link":
            # link(2) itself: os.link is linkat(AT_SYMLINK_FOLLOW), which would hide the
            # host's own choice for a symlink source.
            if LIBC.link(unescape(a[0]), unescape(a[1])) != 0:
                e = ctypes.get_errno()
                raise OSError(e, os.strerror(e))
            return ""
        if call == "symlink":
            os.symlink(unescape(a[0]), unescape(a[1]))
            return ""
        if call == "readlink":
            # os.readlink grows its buffer; emulate readlink(2) truncation to the caller's size.
            b = os.readlink(unescape(a[0]))[: num(a[1])]
            return "n=%d data=%s" % (len(b), esc(b))
        if call == "ftruncate":
            os.ftruncate(self.fd(a[0]), num(a[1]))
            return ""
        if call == "chdir":
            os.chdir(unescape(a[0]))
            return ""
        if call == "readdir":
            return "names=" + ",".join(esc(n) for n in sorted(os.listdir(unescape(a[0]))))
        if call == "getpath":
            import fcntl

            if not hasattr(fcntl, "F_GETPATH"):
                raise Unsupported("F_GETPATH")
            p = fcntl.fcntl(self.fd(a[0]), fcntl.F_GETPATH, bytes(1024)).split(b"\0", 1)[0]
            root = os.fsencode(self.root)
            if p == root or p.startswith(root + b"/"):
                p = p[len(root) :] or b"/"
            else:
                p = b"OUTSIDE:" + p
            return "path=%s" % esc(p)
        raise ValueError("unknown call " + call)


def build_tree(lines):
    for w in lines:
        k, path = w[1], unescape(w[2])
        if k == "dir":
            os.mkdir(path, 0o755)
        elif k == "file":
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
            os.write(fd, bytes.fromhex(w[3]))
            os.close(fd)
        elif k == "symlink":
            os.symlink(unescape(w[3]), path)
        elif k == "hardlink":
            os.link(unescape(w[3]), path)
        else:
            raise ValueError(w)


def parse(path):
    with open(path, "rb") as f:
        for raw in f.read().decode("utf-8").splitlines():
            if raw.strip() and not raw.startswith("#"):
                yield raw.split(" ")


def main(argv):
    ops = list(parse(argv[1]))
    keep = argv[3] if len(argv) > 3 and argv[2] == "--keep" else None
    root = keep or tempfile.mkdtemp(prefix="f01-")
    os.umask(0o022)
    os.chdir(root)
    build_tree(w for w in ops if w[0] == "tree")
    m = Model(root)
    print("# host %s %s %s python %s" % (platform.system(), platform.release(), platform.machine(),
                                         platform.python_version()))
    for w in ops:
        if w[0] == "tree":
            continue
        oid, call, args = w[1], w[2], w[3:]
        if w[0] == "host-skip":
            print("%s skipped host" % oid)
            continue
        try:
            r = m.run(call, args)
            print(("%s ok %s" % (oid, r)).rstrip())
        except Unsupported as e:
            print("%s unsupported %s" % (oid, e))
        except KeyError as e:
            print("%s unsupported no-fd-%s" % (oid, e.args[0]))
        except OSError as e:
            print("%s err %s" % (oid, errno.errorcode.get(e.errno, str(e.errno))))
    os.umask(0o022)


if __name__ == "__main__":
    main(sys.argv)
