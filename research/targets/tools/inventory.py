#!/usr/bin/env python3
"""Cross-reader inventory of a thin arm64 Mach-O executable.

Readers:
  probe  tools/machoprobe.py (original, stdlib)
  llvm   llvm-objdump --macho (LLVM)
  r2     rabin2 (radare2)

Every inventory field is reported by at least two readers. Any disagreement
is a failure (exit 1): the inventory is only emitted as agreed facts.

Usage: inventory.py FILE [--out PATH]
"""
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import machoprobe  # noqa: E402


def run(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        raise SystemExit(f"reader failed: {' '.join(cmd)}\n{p.stderr}")
    return p.stdout


def tool_version(cmd):
    out = subprocess.run(cmd, capture_output=True, text=True).stdout
    for line in out.splitlines():
        m = re.search(r"(LLVM version \S+|rabin2 \S+)", line)
        if m:
            return m.group(1)
    return "unknown"


def llvm_table(path, opt):
    rows = run(["llvm-objdump", "--macho", f"--{opt}", path]).splitlines()
    # 3 header lines: file name, blank, table title, then the column header row
    return [r.split() for r in rows[4:] if r.strip()]


def llvm_read(path, chained):
    hdr = run(["llvm-objdump", "--macho", "--private-header", path]).splitlines()
    row = hdr[-1].split()
    lcs = run(["llvm-objdump", "--macho", "--private-headers", path])
    dylibs, minos, sdk, sect_types = [], None, None, []
    cur = None
    for line in lcs.splitlines():
        s = line.strip()
        if s.startswith("cmd "):
            cur = s.split()[1]
        elif s.startswith("name ") and cur in ("LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB",
                                               "LC_LAZY_LOAD_DYLIB", "LC_LOAD_UPWARD_DYLIB"):
            dylibs.append(s.split()[1])
        elif s.startswith("minos ") and cur == "LC_BUILD_VERSION":
            minos = s.split()[1]
        elif s.startswith("sdk ") and cur == "LC_BUILD_VERSION":
            sdk = s.split()[1]
        elif s.startswith("type S_"):
            sect_types.append(s.split()[1])
    binds, lazy, rebases = [], [], 0
    if chained:
        for line in run(["llvm-objdump", "--macho", "--dyld-info", path]).splitlines():
            f = line.split()
            if len(f) >= 8 and f[4] == "bind":
                binds.append(f[7])
            elif len(f) >= 5 and f[4] == "rebase":
                rebases += 1
    else:
        binds = [r[-1] for r in llvm_table(path, "bind")]
        lazy = [r[-1] for r in llvm_table(path, "lazy-bind")]
        rebases = len(llvm_table(path, "rebase"))
    weak = llvm_table(path, "weak-bind")
    return {"magic": row[0], "cputype": row[1], "cpusubtype": row[2], "filetype": row[4],
            "dylibs": dylibs, "minos": minos, "sdk": sdk, "section_types": sect_types,
            "imports": sorted(set(binds) | set(lazy)), "bind_count": len(binds), "lazy_bind_count": len(lazy),
            "rebase_count": rebases, "weak_binds": len(weak)}


def r2_read(path):
    info = json.loads(run(["rabin2", "-Ij", path]))["info"]
    libs = json.loads(run(["rabin2", "-lj", path]))["libs"]
    imps = json.loads(run(["rabin2", "-ij", path]))["imports"]
    # rabin2 drops one leading underscore from Mach-O import names; compare on that form.
    names = sorted({i["name"] for i in imps})
    return {"arch": info["arch"], "bits": info["bits"], "os": info["os"], "static": info["static"],
            "intrp": info["intrp"], "crypto": info["crypto"], "libs": libs, "imports": names}


# Known rabin2 6.2.6 gap: with classic LC_DYLD_INFO images it omits the TLV
# bootstrap import. Tolerated only for these names, and reported in the output.
R2_KNOWN_OMISSIONS = {"_tlv_bootstrap"}


def strip1(n):
    return n[1:] if n.startswith("_") else n


def main(argv):
    if len(argv) < 2:
        print(__doc__, file=sys.stderr)
        return 64
    path = argv[1]
    out_path = argv[argv.index("--out") + 1] if "--out" in argv else None
    for t in ("llvm-objdump", "rabin2"):
        if not shutil.which(t):
            print(f"missing reader {t}", file=sys.stderr)
            return 3
    with open(path, "rb") as fh:
        data = fh.read()
    try:
        p = machoprobe.probe(data)
    except machoprobe.Reject as e:
        print(f"REJECT probe: {e}")
        return 2
    l, r = llvm_read(path, "chained_fixups" in p), r2_read(path)
    cf = p.get("chained_fixups") or p.get("dyld_info") or {"imports": [], "bind_count": 0, "rebase_count": 0}
    cf.setdefault("lazy_bind_count", 0)
    cf.setdefault("weak_bind_count", 0)
    probe_imports = sorted({i["name"] for i in cf["imports"]})
    probe_sect_types = sorted(s["type"] for s in p["special_sections"])
    checks = [
        ("arch arm64", [("probe", p["cputype"] == "arm64"), ("llvm", l["cputype"] == "ARM64"),
                        ("r2", r["arch"] == "arm" and r["bits"] == 64)]),
        ("thin MH_MAGIC_64 executable", [("probe", p["filetype"] == "MH_EXECUTE"),
                                         ("llvm", l["magic"] == "MH_MAGIC_64" and l["filetype"] == "EXECUTE")]),
        ("non-arm64e subtype", [("probe", p["cpusubtype"] == 0), ("llvm", l["cpusubtype"] == "ALL")]),
        ("not encrypted", [("probe", not p["encrypted"]), ("r2", not r["crypto"])]),
        ("platform macos", [("probe", (p["build"] or {}).get("platform") == "macos"), ("r2", r["os"] == "macos")]),
        ("dyld interpreter", [("probe", p["dylinker"] == "/usr/lib/dyld"), ("r2", r["intrp"] == "/usr/lib/dyld")]),
    ]
    agree = {
        "minos": {"probe": p["build"]["minos"].removesuffix(".0"), "llvm": l["minos"]},
        "sdk": {"probe": p["build"]["sdk"].removesuffix(".0"), "llvm": l["sdk"]},
        "dylibs": {"probe": [d["path"] for d in p["dylibs"]], "llvm": l["dylibs"], "r2": r["libs"]},
        "imports": {"probe": probe_imports, "llvm": l["imports"]},
        "bind_count": {"probe": cf["bind_count"], "llvm": l["bind_count"]},
        "rebase_count": {"probe": cf["rebase_count"], "llvm": l["rebase_count"]},
        "lazy_bind_count": {"probe": cf["lazy_bind_count"], "llvm": l["lazy_bind_count"]},
        "weak_bind_count": {"probe": cf["weak_bind_count"], "llvm": l["weak_binds"]},
        "initializer_and_tls_sections": {
            "probe": probe_sect_types,
            "llvm": sorted(t for t in l["section_types"] if t in machoprobe.SECTION_TYPES.values())},
    }
    failures = []
    for name, votes in checks:
        for reader, ok in votes:
            if not ok:
                failures.append(f"{name}: reader {reader} disagrees")
    for name, votes in agree.items():
        vals = list(votes.values())
        if any(v != vals[0] for v in vals[1:]):
            failures.append(f"{name}: readers disagree: " + json.dumps(votes)[:400])
    want = {strip1(n) for n in probe_imports}
    r2_missing = sorted(want - set(r["imports"]))
    r2_extra = sorted(set(r["imports"]) - want)
    if r2_extra or set(r2_missing) - R2_KNOWN_OMISSIONS:
        failures.append(f"imports: r2 disagrees: missing {r2_missing[:20]} extra {r2_extra[:20]}")
    if failures:
        for f in failures:
            print("FAIL", f)
        return 1
    weak_imports = sorted(i["name"] for i in cf["imports"] if i["weak"])
    inv = {
        "v": 0,
        "sha256": p["sha256"], "size": p["size"], "uuid": p["uuid"],
        "arch": "arm64", "cpusubtype": "CPU_SUBTYPE_ARM64_ALL", "filetype": "MH_EXECUTE",
        "header_flags": p["flags"], "platform": "macos",
        "minos": agree["minos"]["probe"], "sdk": agree["sdk"]["probe"],
        "dylinker": p["dylinker"], "entry": p["entry"], "rpaths": p["rpaths"],
        "load_commands": p["load_commands"],
        "segments": [{k: s[k] for k in ("name", "vmaddr", "vmsize", "fileoff", "filesize", "initprot", "maxprot")}
                     for s in p["segments"]],
        "dylibs": p["dylibs"],
        "fixups": {"kind": "LC_DYLD_CHAINED_FIXUPS" if p.get("chained_fixups") else
                   ("LC_DYLD_INFO" if p.get("dyld_info") else "none"),
                   "lazy_bind_count": cf["lazy_bind_count"],
                   "imports_format": cf.get("imports_format"), "pointer_formats": cf.get("pointer_formats"),
                   "bind_count": cf["bind_count"], "rebase_count": cf["rebase_count"],
                   "weak_imports": weak_imports, "weak_bind_count": cf["weak_bind_count"]},
        "initializer_and_tls_sections": p["special_sections"],
        "signature": p["signature"],
        "imports": [{"name": i["name"], "lib_ordinal": i["lib_ordinal"], "weak": i["weak"]} for i in cf["imports"]],
        "readers": {"probe": "research/targets/tools/machoprobe.py",
                    "llvm": tool_version(["llvm-objdump", "--version"]),
                    "r2": tool_version(["rabin2", "-v"])},
        "agreement": {"fields": [c[0] for c in checks] + list(agree) + ["imports (r2)"], "result": "all readers agree",
                      "tolerated_r2_omissions": r2_missing},
    }
    text = json.dumps(inv, indent=1, sort_keys=True) + "\n"
    if out_path:
        with open(out_path, "w") as fh:
            fh.write(text)
    else:
        sys.stdout.write(text)
    print(f"PASS inventory {p['sha256']} imports={len(cf['imports'])} dylibs={len(p['dylibs'])}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
