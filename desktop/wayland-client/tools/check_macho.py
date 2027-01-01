"""Check the Mach-O build against vectors/macho-imports.json.

    python3 tools/check_macho.py MACHO_DIR VECTOR [--host-so HOST_LIB] [--write]

For each binary: Mach-O arm64 file type, the dylibs it loads, its undefined
(imported) symbols and its exported symbols must equal the vector. Every
libSystem import must be in tests/stubs/darwin-sdk/libSystem.symbols, and the
wl_* exports of libwayland-client.0.dylib must equal those of the host build of
unmodified upstream libwayland-client (same public ABI). --write records the
vector (review the diff before committing it).
"""
import argparse
import json
import os
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MH_MAGIC_64, CPU_ARM64 = 0xFEEDFACF, 0x0100000C
FILETYPES = {2: "execute", 6: "dylib"}


def nm(args, path):
    out = subprocess.run(["llvm-nm", *args, path], check=True, capture_output=True, text=True).stdout
    return sorted({ln.split()[-1] for ln in out.splitlines() if ln.strip()})


def dylibs(path):
    out = subprocess.run(["llvm-objdump", "--macho", "--dylibs-used", path], check=True,
                         capture_output=True, text=True).stdout
    return [ln.strip().split(" (")[0] for ln in out.splitlines()[1:] if ln.strip()]


def header(path):
    with open(path, "rb") as f:
        magic, cpu, _sub, ftype = struct.unpack("<IIII", f.read(16))
    return magic, cpu, FILETYPES.get(ftype, str(ftype))


def observe(d):
    obs = {}
    for name in ("libwayland-client.0.dylib", "libtirol-window.dylib", "probe"):
        p = os.path.join(d, name)
        magic, cpu, ft = header(p)
        obs[name] = {"mach_o_64": magic == MH_MAGIC_64, "arm64": cpu == CPU_ARM64, "filetype": ft,
                     "dylibs": dylibs(p), "imports": nm(["-u"], p), "exports": nm(["-gU"], p)}
    return obs


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("macho_dir")
    ap.add_argument("vector")
    ap.add_argument("--host-so", default=None)
    ap.add_argument("--write", action="store_true")
    a = ap.parse_args(argv)
    obs = observe(a.macho_dir)
    if a.write:
        with open(a.vector, "w") as f:
            json.dump({"format": "x02-macho-imports", "v": 0,
                       "note": "Recorded from tools/build.sh macho (clang/ld64.lld, L05 stand-in headers). A regression vector, not a Mac observation.",
                       "binaries": obs}, f, indent=1, sort_keys=True)
            f.write("\n")
        print("written", a.vector)
        return 0
    with open(a.vector) as f:
        want = json.load(f)["binaries"]
    errs = []
    for name, w in want.items():
        o = obs[name]
        for k in ("mach_o_64", "arm64", "filetype", "dylibs"):
            if o[k] != w[k]:
                errs.append(f"{name}: {k} {o[k]!r}, expected {w[k]!r}")
        for k in ("imports", "exports"):
            extra, missing = sorted(set(o[k]) - set(w[k])), sorted(set(w[k]) - set(o[k]))
            if extra or missing:
                errs.append(f"{name}: {k} +{extra} -{missing}")
    with open(os.path.join(HERE, "tests/stubs/darwin-sdk/libSystem.symbols")) as f:
        libsys = {ln.strip() for ln in f if ln.strip() and not ln.startswith("#")}
    for name, o in obs.items():
        own = set()
        for other in obs.values():
            own |= set(other["exports"])
        for s in o["imports"]:
            if s not in libsys and s not in own:
                errs.append(f"{name}: import {s} not provided by libSystem stand-in or X02 dylibs")
    wl = obs["libwayland-client.0.dylib"]["exports"]
    if any(not s.startswith("_wl_") for s in wl):
        errs.append(f"libwayland-client: non-wl exports {[s for s in wl if not s.startswith('_wl_')]}")
    host = a.host_so or os.path.join(os.path.dirname(a.macho_dir.rstrip("/")), "host",
                                     "libwayland-client-upstream.so")
    hs = ["_" + s for s in nm(["-D", "--defined-only"], host) if s.startswith("wl_")]
    if sorted(hs) != wl:
        errs.append(f"libwayland-client exports differ from upstream host build: "
                    f"+{sorted(set(wl) - set(hs))} -{sorted(set(hs) - set(wl))}")
    for e in errs:
        print("FAIL", e)
    n = {k: len(v["imports"]) for k, v in obs.items()}
    print("MACHO FAIL" if errs else f"MACHO PASS (imports {n}, {len(wl)} wl exports = upstream)")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
