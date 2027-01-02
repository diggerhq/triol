#!/usr/bin/env python3
"""L05: binary-level checks on a built libsystem_c.dylib (arm64 Mach-O).

  abi.py DYLIB NM_TXT [--demand MATRIX_TSV] [--json]

NM_TXT is `llvm-nm -g DYLIB` output (address, type, name); undefined
(imported) names are ignored. Checks, each
pass/fail:
  - the image is a 64-bit arm64 MH_DYLIB;
  - __stdinp/__stdoutp/__stderrp hold __sF + 0, +152, +304 (FILE is 152
    bytes, and the three pointers name the first three FILEs);
  - no $UNIX2003 / $INODE64 / $1050 export (none exist on arm64);
  - the xlocale and printf-domain (%@ hook for CoreFoundation) entry points
    are exported;
  - with --demand: which libsystem_c link names the corpus imports
    (research/v2-demand/matrix.tsv, owner L05) are exported.
Original Tirol code, no third-party source.
"""
import json
import struct
import sys

MH_MAGIC_64 = 0xFEEDFACF
CPU_TYPE_ARM64 = 0x0100000C
MH_DYLIB = 6
LC_SEGMENT_64 = 0x19
FILE_SIZE = 152

XLOCALE = ["_newlocale", "_duplocale", "_freelocale", "_uselocale", "_querylocale",
           "_isalpha_l", "_strtol_l", "_strtod_l", "_printf_l",
           "_snprintf_l", "_strftime_l", "_strcoll_l", "_mbrtowc_l", "_localeconv_l"]
PRINTF_DOMAIN = ["_new_printf_domain", "_free_printf_domain", "_copy_printf_domain",
                 "_register_printf_domain_function", "_register_printf_domain_render_std",
                 "_new_printf_comp", "_free_printf_comp", "_xprintf", "_vxprintf",
                 "_asxprintf", "_sxprintf", "_fxprintf", "_dxprintf", "_xprintf_exec"]
BAD_SUFFIX = ("$UNIX2003", "$INODE64", "$1050")


def segments(data):
    magic, cpu, _sub, ftype, ncmds, _size, _flags, _res = struct.unpack_from("<8I", data, 0)
    off, segs = 32, []
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<2I", data, off)
        if cmd == LC_SEGMENT_64:
            name = data[off + 8:off + 24].rstrip(b"\0").decode()
            vmaddr, vmsize, fileoff, filesize = struct.unpack_from("<4Q", data, off + 24)
            segs.append((name, vmaddr, vmsize, fileoff, filesize))
        off += size
    return (magic, cpu, ftype), segs


def read_u64(data, segs, addr):
    for _n, vm, vs, fo, fs in segs:
        if vm <= addr < vm + min(vs, fs):
            return struct.unpack_from("<Q", data, fo + addr - vm)[0]
    raise KeyError(hex(addr))


def parse_nm(path):
    syms = {}
    for line in open(path):
        parts = line.split()
        if len(parts) == 3 and parts[1] not in ("U", "u"):
            syms[parts[2]] = int(parts[0], 16)  # defined; undefined lines have no address
    return syms


def demand(path, exported):
    """Link names the corpus imports that L05 owns."""
    rows = [l.rstrip("\n").split("\t") for l in open(path)]
    head, rows = rows[0], rows[1:]
    col = {h: i for i, h in enumerate(head)}
    want = {}
    for r in rows:
        if r[col["owner"]] != "L05":
            continue
        want[r[col["symbol"]]] = int(r[col["apps"]])
    have = sorted(s for s in want if s in exported)
    miss = sorted(want, key=lambda s: (-want[s], s))
    miss = [s for s in miss if s not in exported]
    return {"demanded": len(want), "exported": len(have),
            "missing": [[s, want[s]] for s in miss]}


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    dylib, nm = args[0], args[1]
    data = open(dylib, "rb").read()
    (magic, cpu, ftype), segs = segments(data)
    syms = parse_nm(nm)
    res = []

    def check(name, ok, detail):
        res.append({"check": name, "result": "pass" if ok else "fail", "detail": detail})

    check("macho.arm64_dylib", (magic, cpu, ftype) == (MH_MAGIC_64, CPU_TYPE_ARM64, MH_DYLIB),
          "magic %#x cpu %#x filetype %d" % (magic, cpu, ftype))
    sf = syms.get("___sF")
    for i, n in enumerate(["___stdinp", "___stdoutp", "___stderrp"]):
        if sf is None or syms.get(n) is None:
            check("stdio." + n, False, "symbol missing")
            continue
        raw = read_u64(data, segs, syms[n])
        target = raw & ((1 << 36) - 1) if raw >> 48 else raw  # plain rebase or chained target
        want = sf + i * FILE_SIZE
        check("stdio." + n, target == want, "points at %#x, __sF+%d*%d = %#x" % (target, i, FILE_SIZE, want))
    bad = sorted(s for s in syms if s.endswith(BAD_SUFFIX))
    check("variants.no_unix2003_inode64", not bad, "none" if not bad else " ".join(bad))
    ext = sorted(s for s in syms if s.endswith("$DARWIN_EXTSN"))
    check("variants.darwin_extsn_present", bool(ext), " ".join(ext))
    for group, names in (("xlocale", XLOCALE), ("printf_domain", PRINTF_DOMAIN)):
        miss = [s for s in names if s not in syms]
        check(group, not miss, "all %d exported" % len(names) if not miss else "missing " + " ".join(miss))
    out = {"dylib_exports": len(syms), "checks": res}
    for a in argv:
        if a.startswith("--demand="):
            out["demand"] = demand(a.split("=", 1)[1], syms)
    if "--json" in argv:
        print(json.dumps(out, indent=1))
    else:
        for r in res:
            print("%s %s: %s" % (r["result"].upper(), r["check"], r["detail"]))
        if "demand" in out:
            d = out["demand"]
            print("DEMAND %d of %d L05-owned corpus link names exported" % (d["exported"], d["demanded"]))
    return 1 if any(r["result"] == "fail" for r in res) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
