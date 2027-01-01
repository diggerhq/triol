#!/usr/bin/env python3
"""L03 test-only model loader: a stand-in for L02's guest dyld, used until the guest
run exists. Original code, Apache-2.0. It is NOT a gate: it only binds names.

It reads the generated Mach-O files itself (header, LC_ID_DYLIB, LC_LOAD_DYLIB,
LC_REEXPORT_DYLIB, export trie from LC_DYLD_EXPORTS_TRIE or LC_DYLD_INFO) and, for
each app, loads every library the app loads (by install name, inside the layout
root, following symlinks without leaving it), checks the install name and the
compatibility version the app demands, then binds every (library, symbol) the
app binds two-level, following re-exports the way dyld does. Failures use dyld's
message classes: "Library not loaded", "Incompatible library version",
"Symbol not found".
"""
import os
import struct
from pathlib import Path

MH_MAGIC_64 = 0xFEEDFACF
MH_DYLIB = 6
CPU_ARM64 = 0x0100000C
LC_REQ_DYLD = 0x80000000
LC_ID_DYLIB = 0xD
LC_LOAD_DYLIB = 0xC
LC_LOAD_WEAK_DYLIB = 0x18 | LC_REQ_DYLD
LC_REEXPORT_DYLIB = 0x1F | LC_REQ_DYLD
LC_DYLD_INFO = 0x22
LC_DYLD_INFO_ONLY = 0x22 | LC_REQ_DYLD
LC_DYLD_EXPORTS_TRIE = 0x33 | LC_REQ_DYLD
EXPORT_REEXPORT = 0x08
EXPORT_STUB_AND_RESOLVER = 0x10
MAX_DEPTH = 16


class LoadError(Exception):
    pass


def vstr(v):
    return "%d.%d.%d" % (v >> 16, (v >> 8) & 0xFF, v & 0xFF)


def vparse(s):
    a, b, c = (int(x) for x in s.split("."))
    return (a << 16) | (b << 8) | c


def uleb(b, p, end):
    r = s = 0
    while True:
        if p >= end or s > 63:
            raise LoadError("malformed uleb")
        x = b[p]
        p += 1
        r |= (x & 0x7F) << s
        s += 7
        if not x & 0x80:
            return r, p


class Image:
    def __init__(self, path):
        b = Path(path).read_bytes()
        if len(b) < 32:
            raise LoadError("truncated header")
        magic, cpu, sub, ftype, ncmds, sizeofcmds, flags, _ = struct.unpack_from("<IiiIIIII", b, 0)
        if magic != MH_MAGIC_64 or cpu != CPU_ARM64 or ftype != MH_DYLIB:
            raise LoadError("not an arm64 MH_DYLIB")
        if 32 + sizeofcmds > len(b):
            raise LoadError("load commands past end of file")
        self.install_name = None
        self.current = self.compat = None
        self.deps = []  # (kind, name)
        trie = None
        p = 32
        for _ in range(ncmds):
            cmd, size = struct.unpack_from("<II", b, p)
            if size < 8 or p + size > 32 + sizeofcmds:
                raise LoadError("bad load command size")
            if cmd in (LC_ID_DYLIB, LC_LOAD_DYLIB, LC_LOAD_WEAK_DYLIB, LC_REEXPORT_DYLIB):
                off, _ts, cur, comp = struct.unpack_from("<IIII", b, p + 8)
                if off >= size:
                    raise LoadError("dylib name offset")
                name = b[p + off:p + size].split(b"\0", 1)[0].decode()
                if cmd == LC_ID_DYLIB:
                    self.install_name, self.current, self.compat = name, cur, comp
                else:
                    self.deps.append(({LC_LOAD_DYLIB: "load", LC_LOAD_WEAK_DYLIB: "weak", LC_REEXPORT_DYLIB: "reexport"}[cmd], name))
            elif cmd == LC_DYLD_EXPORTS_TRIE:
                trie = struct.unpack_from("<II", b, p + 8)
            elif cmd in (LC_DYLD_INFO, LC_DYLD_INFO_ONLY):
                off, sz = struct.unpack_from("<II", b, p + 40)
                if sz:
                    trie = (off, sz)
            p += size
        if self.install_name is None:
            raise LoadError("dylib without LC_ID_DYLIB")
        self.exports = {}
        if trie and trie[1]:
            off, sz = trie
            if off + sz > len(b):
                raise LoadError("export trie past end of file")
            self._walk(b, off, off + sz, off, "", 0)

    def _walk(self, b, start, end, node, prefix, depth):
        if depth > 128:
            raise LoadError("export trie too deep")
        tsize, p = uleb(b, node, end)
        if tsize:
            flags, q = uleb(b, p, end)
            if flags & EXPORT_REEXPORT:
                ordinal, q = uleb(b, q, end)
                imp = b[q:end].split(b"\0", 1)[0].decode()
                self.exports[prefix] = ("reexport", ordinal, imp or prefix)
            else:
                addr, q = uleb(b, q, end)
                self.exports[prefix] = ("addr", addr, flags)
        p += tsize
        nchild = b[p]
        p += 1
        for _ in range(nchild):
            e = b.index(b"\0", p)
            edge = b[p:e].decode()
            child, p = uleb(b, e + 1, end)
            self._walk(b, start, end, start + child, prefix + edge, depth + 1)


class Layout:
    def __init__(self, root):
        self.root = Path(root).resolve()
        self.cache = {}

    def path_of(self, install):
        if not install.startswith("/"):
            raise LoadError("non-absolute install name " + install)
        cand = self.root / install.lstrip("/")
        real = Path(os.path.realpath(cand))
        if real != self.root and self.root not in real.parents:
            raise LoadError("path escapes the layout root")
        return real

    def load(self, install):
        if install in self.cache:
            r = self.cache[install]
            if isinstance(r, LoadError):
                raise r
            return r
        try:
            p = self.path_of(install)
            if not p.is_file():
                raise LoadError("Library not loaded: %s (no such file)" % install)
            im = Image(p)
            if im.install_name != install:
                raise LoadError("Library not loaded: %s (install name is %s)" % (install, im.install_name))
        except LoadError as e:
            self.cache[install] = e
            raise
        self.cache[install] = im
        return im

    def find(self, install, sym, depth=0):
        """Symbol lookup in an image and, as dyld does, in the libraries it re-exports."""
        if depth > MAX_DEPTH:
            raise LoadError("re-export depth")
        im = self.load(install)
        e = im.exports.get(sym)
        if e:
            if e[0] == "reexport":
                deps = [n for _, n in im.deps]
                if not 1 <= e[1] <= len(deps):
                    raise LoadError("bad re-export ordinal")
                return self.find(deps[e[1] - 1], e[2], depth + 1)
            return install, e[1]
        for kind, n in im.deps:
            if kind == "reexport":
                r = self.find(n, sym, depth + 1)
                if r:
                    return r
        return None


def bind_app(layout, loads, binds):
    """loads: {install: (compat_demanded, weak)}; binds: [(install, symbol, weak)].
    A weak library or weak import may be missing, as with dyld.
    Returns a list of failure strings (empty = the app would reach main)."""
    fails = []
    for install, (compat, weak) in sorted(loads.items()):
        try:
            im = layout.load(install)
            for kind, dep in im.deps:
                if kind == "reexport":
                    layout.load(dep)
            if im.compat < vparse(compat):
                fails.append("Incompatible library version: %s requires %s, provides %s" % (install, compat, vstr(im.compat)))
        except LoadError as e:
            if not weak:
                fails.append(str(e))
    for install, sym, weak in binds:
        try:
            if layout.find(install, sym) is None and not weak:
                fails.append("Symbol not found: %s Expected in: %s" % (sym, install))
        except LoadError as e:
            if not (weak or loads.get(install, ("", False))[1]):
                fails.append(str(e))
    return fails
