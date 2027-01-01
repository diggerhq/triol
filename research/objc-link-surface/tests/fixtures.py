#!/usr/bin/env python3
"""Local link fixtures for N01-3 tests (original; not shipped).

Usage: fixtures.py <results dir> <out dir>

Writes text stubs that stand in for libraries this ticket does not own:
  libSystem.tbd        closure.tsv rows classified libsystem (E04 names),
                       plus dyld_stub_binder, which ld64.lld requires from
                       libSystem for lazy binding (not an app import, so not
                       in E04).
  CoreFoundation.tbd   every printable name each sibling part of the pool
  CFNetwork.tbd        defines (symbols.tsv state D), so the Foundation
  CoreAutoLayout.tbd   objects link across the same dylib boundaries the
                       parts ship with instead of as one flat archive.
These are test fakes: they say a name will exist, not that it works.
"""
import os, sys

PARTS = {
    "darling-corefoundation": "CoreFoundation",
    "darling-cfnetwork": "CFNetwork",
    "darling-coreautolayout": "CoreAutoLayout",
}


def tbd(install, names):
    out = ["--- !tapi-tbd", "tbd-version: 4", "targets: [ arm64-macos ]",
           "install-name: '%s'" % install, "exports:", "  - targets: [ arm64-macos ]", "    symbols:"]
    out += ["      - '%s'" % n.replace("'", "''") for n in sorted(names)]
    return "\n".join(out + ["..."]) + "\n"


def rows(path):
    with open(path) as f:
        head = f.readline().rstrip("\n").split("\t")
        return [dict(zip(head, l.rstrip("\n").split("\t"))) for l in f if l.strip()]


def main():
    res, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    libsys = [r["symbol"] for r in rows(os.path.join(res, "closure.tsv")) if r["category"] == "libsystem"]
    open(os.path.join(out, "libSystem.tbd"), "w").write(
        tbd("/usr/lib/libSystem.B.dylib", libsys + ["dyld_stub_binder"]))
    defs = {p: set() for p in PARTS}
    for r in rows(os.path.join(res, "symbols.tsv")):
        if r["state"] == "D" and r["part"] in defs and r["symbol"].isprintable():
            defs[r["part"]].add(r["symbol"])
    for p, fw in PARTS.items():
        open(os.path.join(out, fw + ".tbd"), "w").write(
            tbd("/System/Library/Frameworks/%s.framework/Versions/A/%s" % (fw, fw), defs[p]))
    print("fixtures:", len(libsys) + 1, "libSystem names;",
          ", ".join("%s %d" % (PARTS[p], len(v)) for p, v in defs.items()))


if __name__ == "__main__":
    main()
