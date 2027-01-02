#!/usr/bin/env python3
"""Write a text-based stub (TAPI tbd v4) for the libSystem symbols the runtimes import.

The list (config/libsystem-imports.txt) is Tirol's record of what L08 needs from
libSystem; the stub only lets ld64.lld bind those names two-level to
/usr/lib/libSystem.B.dylib. No Apple stub or SDK file is used.
"""
import os, sys


def write(listing, out, install):
    names = sorted({l.strip() for l in open(listing) if l.strip() and not l.startswith("#")})
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "w") as f:
        f.write("--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\n")
        f.write(f"install-name: '{install}'\ncurrent-version: 1.0.0\ncompatibility-version: 1.0.0\n")
        f.write("exports:\n  - targets: [ arm64-macos ]\n    symbols: [ ")
        f.write(",\n                ".join(f"'{n}'" for n in names))
        f.write(" ]\n...\n")
    return names


if __name__ == "__main__":
    write(sys.argv[1], sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else "/usr/lib/libSystem.B.dylib")
