#!/usr/bin/env python3
"""Check the struct stat byte layout that src/stat.rs encodes against the host's libc.

Calls libc stat() into a sentinel-filled 256-byte buffer, then decodes each field at the
offset Tirol uses and compares it with os.stat() for the same file. Prints one line per
field and `layout ok size=<n>` or `layout MISMATCH`. Only meaningful on Darwin arm64;
elsewhere it reports `unsupported host`. Our own probe; no SDK header is read or copied.
"""
import ctypes
import ctypes.util
import os
import platform
import struct
import sys
import tempfile

FIELDS = [  # name, offset, struct fmt, os.stat attribute or None
    ("dev", 0, "<i", "st_dev"),
    ("mode", 4, "<H", "st_mode"),
    ("nlink", 6, "<H", "st_nlink"),
    ("ino", 8, "<Q", "st_ino"),
    ("uid", 16, "<I", "st_uid"),
    ("gid", 20, "<I", "st_gid"),
    ("rdev", 24, "<i", "st_rdev"),
    ("atime_sec", 32, "<q", "st_atime"),
    ("mtime_sec", 48, "<q", "st_mtime"),
    ("ctime_sec", 64, "<q", "st_ctime"),
    ("birthtime_sec", 80, "<q", "st_birthtime"),
    ("size", 96, "<q", "st_size"),
    ("blocks", 104, "<q", "st_blocks"),
    ("blksize", 112, "<i", "st_blksize"),
    ("flags", 116, "<I", "st_flags"),
    ("gen", 120, "<I", "st_gen"),
]


def main():
    if sys.platform != "darwin" or platform.machine() != "arm64":
        print("unsupported host %s %s" % (sys.platform, platform.machine()))
        return 0
    libc = ctypes.CDLL(ctypes.util.find_library("c"), use_errno=True)
    d = tempfile.mkdtemp()
    p = os.path.join(d, "f")
    with open(p, "wb") as f:
        f.write(b"x" * 12345)
    os.chmod(p, 0o640)
    buf = ctypes.create_string_buffer(b"\xa5" * 256, 256)
    if libc.stat(p.encode(), buf) != 0:
        print("stat failed errno=%d" % ctypes.get_errno())
        return 1
    raw = buf.raw
    st = os.stat(p)
    bad = 0
    for name, o, fmt, attr in FIELDS:
        got = struct.unpack_from(fmt, raw, o)[0]
        want = int(getattr(st, attr)) if attr and hasattr(st, attr) else None
        ok = want is None or got == want
        bad += not ok
        print("%-14s off=%3d %s" % (name, o, "ok" if ok else "MISMATCH"))
    written = max(i for i in range(256) if raw[i] != 0xA5) + 1
    size_ok = written <= 144 and raw[144:] == b"\xa5" * 112
    print("tail untouched past 144: %s" % ("yes" if size_ok else "no"))
    os.unlink(p)
    os.rmdir(d)
    print("layout ok size=144" if not bad and size_ok else "layout MISMATCH")
    return 0 if not bad and size_ok else 1


if __name__ == "__main__":
    sys.exit(main())
