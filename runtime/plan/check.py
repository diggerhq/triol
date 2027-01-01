#!/usr/bin/env python3
"""A12 check: regenerate fixtures, pin their hashes, cross-check against llvm-objdump,
and compare the planner CLI's v=0 JSON with vectors/v0.json.

Usage: python3 -I check.py [--update-hashes-report]   (run from anywhere)
Env: TPLAN (path to the tplan binary; default target/debug/tplan),
     LLVM_OBJDUMP (default llvm-objdump). A missing llvm-objdump is a FAIL unless
     TIROL_PLAN_NO_LLVM=1, which prints the cross-check as SKIPPED.
Exit 0 only if every check passed.
"""

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "target", "fixtures")
TPLAN = os.environ.get("TPLAN", os.path.join(HERE, "target", "debug", "tplan"))
OBJDUMP = os.environ.get("LLVM_OBJDUMP", "llvm-objdump")

failures = []


def check(cond, msg):
    print(("PASS " if cond else "FAIL ") + msg)
    if not cond:
        failures.append(msg)


def store_args(case, manifest):
    args = ["--main", manifest["main"]]
    for e in manifest["cases"][case]:
        args += ["--image", "%s=%s" % (e["install"], os.path.join(OUT, case, e["file"]))]
    return args


def tplan(args):
    p = subprocess.run([TPLAN] + args, capture_output=True, text=True)
    return p.returncode, json.loads(p.stdout)


def llvm_fixups(path, base):
    """(addr, kind, symbol, addend) from llvm-objdump, unslid."""
    out = set()
    for flag, kind in (("--rebase", "rebase"), ("--bind", "bind"), ("--lazy-bind", "bind")):
        p = subprocess.run([OBJDUMP, "--macho", flag, path], capture_output=True, text=True)
        if p.returncode != 0:
            return None, p.stderr.strip()
        for line in p.stdout.splitlines():
            f = line.split()
            if len(f) < 4 or not f[2].startswith("0x"):
                continue
            addr = int(f[2], 16)
            if kind == "rebase":
                out.add((addr, "rebase", "", 0))
            elif flag == "--bind":
                out.add((addr, "bind", f[6], int(f[4])))
            else:
                out.add((addr, "bind", f[4], 0))
    return out, None


def llvm_chained(path):
    p = subprocess.run([OBJDUMP, "--macho", "--dyld-info", path], capture_output=True, text=True)
    if p.returncode != 0:
        return None, p.stderr.strip()
    out = set()
    for line in p.stdout.splitlines():
        f = line.split()
        if len(f) >= 5 and f[2].startswith("0x") and f[4] in ("bind", "rebase"):
            if f[4] == "rebase":
                out.add((int(f[2], 16), "rebase", "", 0))
            else:
                out.add((int(f[2], 16), "bind", f[7], int(f[5], 16)))
    return out, None


def plan_fixups(plan, image):
    out = set()
    for f in plan["fixups"]:
        if f["image"] != image:
            continue
        if f["kind"] == "rebase":
            out.add((int(f["addr"], 16), "rebase", "", 0))
        else:
            out.add((int(f["addr"], 16), "bind", f["symbol"], None))
    return out


def main():
    vec = json.load(open(os.path.join(HERE, "vectors", "v0.json")))
    shutil.rmtree(OUT, ignore_errors=True)
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "fixtures", "gen.py"), OUT], check=True)
    manifest = json.load(open(os.path.join(OUT, "manifest.json")))

    # 1. fixture bytes are exactly the pinned ones
    for case, entries in sorted(manifest["cases"].items()):
        got = {e["install"]: e["sha256"] for e in entries}
        check(got == vec["fixtures"].get(case), "sha256 %s" % case)
    check(sorted(manifest["cases"]) == sorted(vec["fixtures"]), "fixture case set")

    # 2. independent reader: llvm-objdump sees the same fixups the planner plans (slide 0 = unslid)
    have_llvm = shutil.which(OBJDUMP) is not None
    if not have_llvm and os.environ.get("TIROL_PLAN_NO_LLVM") == "1":
        print("SKIPPED llvm-objdump cross-check (TIROL_PLAN_NO_LLVM=1)")
    else:
        check(have_llvm, "llvm-objdump available (%s)" % OBJDUMP)
        if have_llvm:
            ver = subprocess.run([OBJDUMP, "--version"], capture_output=True, text=True).stdout
            m = re.search(r"LLVM version (\S+)", ver)
            print("INFO llvm-objdump %s" % (m.group(1) if m else "?"))
            for case in ("base", "chained", "weak_dylib_absent", "file_only_segment", "flat_namespace"):
                code, p = tplan(store_args(case, manifest) + ["--slide", "/usr/lib/libtplan.dylib=0x200000000"])
                check(code == 0, "%s plans at main slide 0" % case)
                for i, im in enumerate(p.get("images", [])):
                    path = os.path.join(OUT, case, os.path.basename(im["path"]))
                    if case == "chained":
                        ll, err = llvm_chained(path)
                    else:
                        ll, err = llvm_fixups(path, 0)
                    check(ll is not None, "llvm reads %s %s %s" % (case, im["path"], err or ""))
                    if ll is None:
                        continue
                    # compare locations and symbols; lib addresses are printed unslid by llvm
                    slide = int(im["slide"], 16)
                    mine = {(a - slide, k, s) for (a, k, s, _) in plan_fixups(p, i)}
                    theirs = {(a, k, s) for (a, k, s, _) in ll}
                    check(mine == theirs, "llvm fixups == plan fixups: %s %s (%d)" % (case, im["path"], len(mine)))
            # the deliberately bad fixup and file-range cases are rejected by llvm too
            for case in ("bind_out_of_bounds", "rebase_into_text", "file_only_past_eof"):
                ll, err = llvm_fixups(os.path.join(OUT, case, "tplan"), 0)
                check(ll is None, "llvm also rejects %s: %s" % (case, err))

    # 3. planner output against the vector
    for name, c in sorted(vec["cases"].items()):
        args = store_args(c["fixture"], manifest)
        for path, s in sorted(c.get("slides", {}).items()):
            args += ["--slide", "%s=%s" % (path, s)]
        code, p = tplan(args)
        exp = c["expect"]
        ok = code == exp["exit"] and all(p.get(k) == v for k, v in exp.items() if k != "exit")
        check(ok, "vector %s: %s %s" % (name, p.get("status"), p.get("reason", "")))
        if not ok:
            print("     expected %s\n     observed exit=%d %s" % (json.dumps(exp), code, json.dumps(p)[:600]))

    print("A12 check: %s (%d failures)" % ("PASS" if not failures else "FAIL", len(failures)))
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
