#!/usr/bin/env python3
"""Check the built libicucore against Apple's export conventions (R04).

  macho.py [DYLIB]        check build/root/usr/lib/libicucore.A.dylib (or DYLIB)
  macho.py --mutants      also show that each rule rejects a broken library

Rules (codes in the output):
  INSTALL_NAME   LC_ID_DYLIB is /usr/lib/libicucore.A.dylib, compatibility 1
  ARCH           arm64 Mach-O dylib for macOS
  DEPENDENCIES   imports only libSystem.B and libc++.1
  VERSIONED      no ICU renaming suffix (_78) on any export
  EXPORTS        exported set equals vectors/exports.json
  REQUIRED       the corpus (research/v2-demand/ranked/R04.tsv) and the uregex,
                 ucal, ucol, udat, u_ entry points are exported
  TRAPS          each Apple-only entry point is movz x16,#i; brk #0x5204
Standard-library Python; uses llvm-objdump and llvm-nm. Original Tirol code.
"""
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ICU = os.path.dirname(HERE)
REPO = os.path.dirname(os.path.dirname(ICU))
sys.path.insert(0, HERE)
import build  # noqa: E402  (constants and tool lookup)

DEFAULT = os.path.join(build.BUILD, "root", build.INSTALL_NAME.lstrip("/"))
ALLOWED_DEPS = {build.LIBSYSTEM, build.LIBCXX}
VERSIONED_RE = re.compile(r"^_u[a-z0-9]*_\w+_(7[0-9]|[6-9][0-9])$|_(7[0-9])$")
FAMILIES = ("_uregex_", "_ucal_", "_ucol_", "_udat_", "_u_str", "_unum_", "_ubrk_", "_unorm2_")


def objdump(*args):
    return subprocess.run([build.tool("llvm-objdump", "TIROL_OBJDUMP"), *args],
                          capture_output=True, text=True, check=True).stdout


def facts(path):
    """Everything the rules look at, read from the binary."""
    hdr = objdump("--macho", "--private-header", path)
    lc = objdump("--macho", "--private-headers", path)
    used = objdump("--macho", "--dylibs-used", path).splitlines()[1:]
    deps = [l.split(" (")[0].strip() for l in used]
    ident = re.search(r"cmd LC_ID_DYLIB.*?name (\S+).*?current version (\S+)\s+"
                      r"compatibility version (\S+)", lc, re.S)
    nmtool = build.tool("llvm-nm", "TIROL_NM")
    out = subprocess.run([nmtool, "-gU", "-P", path], capture_output=True, text=True,
                         check=True).stdout
    exports = sorted(l.split()[0] for l in out.splitlines() if l.strip())
    apple = json.load(open(os.path.join(build.VEC, "apple-only.json")))["symbols"]
    traps = {}
    for n in apple:
        if "_" + n in exports:
            d = objdump("-d", "--no-show-raw-insn", f"--disassemble-symbols=_{n}", path)
            traps[n] = [" ".join(l.split()[1:]) for l in d.splitlines() if re.match(r"\s+[0-9a-f]+:", l)]
    return {"magic": "MH_MAGIC_64" in hdr, "cpu": "ARM64" in hdr, "dylib": "DYLIB" in hdr,
            "platform": re.findall(r"platform (\w+)", lc),
            "id": ident.group(1) if ident else None,
            "current": ident.group(2) if ident else None,
            "compat": ident.group(3) if ident else None,
            "deps": [d for d in deps if ident is None or d != ident.group(1)],
            "exports": exports, "traps": traps, "apple": apple}


def required():
    syms = set()
    tsv = os.path.join(REPO, "research", "v2-demand", "ranked", "R04.tsv")
    if os.path.exists(tsv):
        for line in open(tsv):
            f = line.rstrip("\n").split("\t")
            if len(f) >= 5 and f[3] == build.INSTALL_NAME:
                syms.add(f[4])
    for s in ("_ubrk_safeClone", "_uregex_open", "_uregex_matches", "_uregex_replaceAll", "_ucal_open",
              "_ucal_getNow", "_ucal_getTimeZoneDisplayName", "_ucol_open", "_ucol_strcoll",
              "_ucol_getSortKey", "_udat_open", "_udat_format", "_udat_parse",
              "_udat_toPattern", "_u_getVersion", "_u_getUnicodeVersion", "_u_charName"):
        syms.add(s)
    return syms


def rules(f):
    errs = []
    if f["id"] != build.INSTALL_NAME or f["compat"] != "1.0.0":
        errs.append(f"INSTALL_NAME: {f['id']} compat {f['compat']}")
    if not (f["magic"] and f["cpu"] and f["dylib"] and f["platform"] == ["macos"]):
        errs.append(f"ARCH: magic/cpu/dylib/platform {f['magic']} {f['cpu']} {f['dylib']} {f['platform']}")
    extra = [d for d in f["deps"] if d not in ALLOWED_DEPS]
    if extra:
        errs.append(f"DEPENDENCIES: unexpected {extra}")
    bad = [s for s in f["exports"] if VERSIONED_RE.search(s)]
    if bad:
        errs.append(f"VERSIONED: {bad[:5]}")
    want = json.load(open(os.path.join(build.VEC, "exports.json")))["symbols"]
    if f["exports"] != want:
        a, b = set(f["exports"]), set(want)
        errs.append(f"EXPORTS: +{sorted(a - b)[:5]} -{sorted(b - a)[:5]}")
    miss = sorted(required() - set(f["exports"]))
    if miss:
        errs.append(f"REQUIRED: missing {miss[:8]}")
    fam = {p: sum(s.startswith(p) for s in f["exports"]) for p in FAMILIES}
    if not all(fam.values()):
        errs.append(f"REQUIRED: empty families {[p for p, n in fam.items() if not n]}")
    for i, n in enumerate(f["apple"]):
        ins = f["traps"].get(n)
        ok = (ins and len(ins) >= 2 and re.match(rf"mov\s+x16, #({i:#x}|{i})\b", ins[0])
              and re.match(rf"brk\s+#{build.TRAP_BRK:#x}\b", ins[1]))
        if not ok:
            errs.append(f"TRAPS: {n} -> {ins}")
            break
    return errs


def mutants(f):
    """Each broken variant must fail with the named rule."""
    def m(code, symbol=None, **ch):
        g = json.loads(json.dumps(f))
        for k, v in ch.items():
            g[k] = v(g[k])
        got = rules(g)
        return (f"{code} {symbol}" if symbol else code,
                any(e.startswith(code) and (not symbol or symbol in e) for e in got))
    return [
        m("INSTALL_NAME", id=lambda _: "/usr/lib/libicucore.78.dylib"),
        m("ARCH", cpu=lambda _: False),
        m("DEPENDENCIES", deps=lambda d: d + ["/usr/lib/libicudata.78.dylib"]),
        m("VERSIONED", exports=lambda e: sorted(e + ["_uregex_open_78"])),
        m("EXPORTS", exports=lambda e: sorted(e + ["__ZN6icu_7813UnicodeStringC1Ev"])),
        m("REQUIRED", exports=lambda e: [s for s in e if s != "_uregex_findNext"]),
        m("REQUIRED", "_ubrk_safeClone", exports=lambda e: [s for s in e if s != "_ubrk_safeClone"]),
        m("TRAPS", traps=lambda t: {**t, "uatimezone_open": ["ret"]}),
    ]


def main(argv):
    path = next((a for a in argv if not a.startswith("--")), DEFAULT)
    f = facts(path)
    errs = rules(f)
    res = {"ok": not errs, "errors": errs, "dylib": path, "id": f["id"],
           "current": f["current"], "compat": f["compat"], "deps": f["deps"],
           "exports": len(f["exports"]), "traps": len(f["traps"])}
    if "--mutants" in argv:
        ms = mutants(f)
        res["mutants"] = {c: ("rejected" if ok else "ACCEPTED") for c, ok in ms}
        if not all(ok for _, ok in ms):
            res["ok"] = False
    print(json.dumps(res, indent=1))
    return 0 if res["ok"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
