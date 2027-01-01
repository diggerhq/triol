#!/usr/bin/env python3
"""L02-1 cross-check. Usage: check.py CORPUS_DIR DUMP_BINARY [--write]

For every image in the corpus, compares the crate's plan (DUMP_BINARY, JSON) with an
independent decoder, llvm-objdump --macho:
  chained images   --dyld-info (every rebase with its target, every bind)
  classic images   --rebase, --bind, --weak-bind, --lazy-bind; rebase targets are
                   compared with the pointer bytes read here from the file
  all images       --exports-trie
Every record must match in both directions. The normalized records are then compared
with vectors/v0.json (sha256 of the image, record counts, a digest of all records and
the full bind and export lists); an image whose bytes differ from the recorded one (a
different clang/lld build) is reported as NOTE and gated on llvm-objdump alone.
Negative controls must be refused with the recorded error class and produce no plan. --write regenerates vectors/v0.json. Exit 0 = pass.
"""
import hashlib
import json
import os
import re
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
VECTOR = os.path.join(HERE, "vectors", "v0.json")
POSITIVES = [
    "libprov.chained", "libprov.classic", "libumbrella.chained", "libumbrella.classic",
    "lib17.chained", "lib17.classic", "user.chained", "user.classic", "plugin.chained",
    "plugin.classic", "user.chained64off", "synth-trie.dylib",
]
SPECIAL = {"self": "this-image", "main": "main-executable", "flat": "flat-namespace", "weak": "weak"}
failures = []


def fail(msg):
    failures.append(msg)
    print("FAIL", msg)


def objdump(path, *flags):
    r = subprocess.run(["llvm-objdump", "--macho", *flags, path], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(f"llvm-objdump {flags} {path}: {r.stderr}")
    return r.stdout.splitlines()


def table(lines, header):
    """Rows after the line that starts with `header`, split on whitespace."""
    rows, on = [], False
    for ln in lines:
        if on and ln.strip() and not ln.startswith("segment"):
            rows.append(ln.split())
        if ln.startswith(header):
            on = True
    return rows


def short(name):
    base = name.rsplit("/", 1)[-1]
    return base.split(".", 1)[0]


def plan_records(plan, image):
    dylibs = [short(d["name"]) for d in plan["dylibs"]]

    def lib(o):
        return SPECIAL[o] if isinstance(o, str) else dylibs[o - 1]

    recs = []
    segs = plan["segments"]
    for f in plan["fixups"]:
        va = int(f["vmaddr"], 16)
        if f["kind"] == "rebase":
            t = int(f["target"], 16) | (f["high8"] << 56)
            recs.append(f"rebase {va:x} {t:x}")
        else:
            m = plan["imports"][f["import"]]
            c = f["class"]
            weak = " weak_import" if m["weak_import"] and c == "normal" else ""
            dl = "-" if c == "weak" else lib(m["ordinal"])
            recs.append(f"bind {c} {va:x} {dl} {m['name']} {f['addend']}{weak}")
    for n in plan["strong_overrides"]:
        recs.append(f"strong {n}")
    base = int(plan["base"], 16)
    for e in plan["exports"]:
        flags = []
        if e["weak"]:
            flags.append("weak_def")
        if e["kind"] == "thread_local":
            flags.append("per-thread")
        if "reexport" in e:
            r = e["reexport"]
            src = f"{r['name']} from " if r["name"] else "from "
            recs.append(f"export {e['name']} reexport ({src}{lib(r['ordinal'])})")
            continue
        if e["kind"] == "absolute":
            flags.append("absolute")
            addr = int(e["absolute"], 16)
        elif "stub" in e:
            addr = base + int(e["stub"], 16)
            flags.append(f"resolver={int(e['resolver'], 16):x}")
        else:
            addr = base + int(e["offset"], 16)
        recs.append(f"export {e['name']} {addr:x} [{','.join(flags)}]")
    del segs, image
    return sorted(recs)


def llvm_records(path, chained, data):
    recs = []
    segs = []
    if chained:
        for r in table(objdump(path, "--dyld-info"), "dyld information:"):
            va = int(r[2], 16)
            if r[4] == "rebase":
                recs.append(f"rebase {va:x} {int(r[5], 16):x}")
            else:
                addend = int(r[5], 16)
                addend = addend - (1 << 64) if addend >> 63 else addend
                weak = " weak_import" if "(weak import)" in " ".join(r) else ""
                recs.append(f"bind normal {va:x} {r[6]} {r[7]} {addend}{weak}")
    else:
        segs = segments(data)
        for r in table(objdump(path, "--rebase"), "Rebase table:"):
            va = int(r[2], 16)
            recs.append(f"rebase {va:x} {pointer_at(data, segs, va):x}")
        for r in table(objdump(path, "--bind"), "Bind table:"):
            weak = " weak_import" if len(r) > 7 and r[7] == "(weak_import)" else ""
            recs.append(f"bind normal {int(r[2], 16):x} {r[5]} {r[6]} {int(r[4])}{weak}")
        for r in table(objdump(path, "--lazy-bind"), "Lazy bind table:"):
            recs.append(f"bind lazy {int(r[2], 16):x} {r[3]} {r[4]} 0")
        for r in table(objdump(path, "--weak-bind"), "Weak bind table:"):
            if "strong" in r:
                recs.append(f"strong {r[-1]}")
            else:
                recs.append(f"bind weak {int(r[2], 16):x} - {r[5]} {int(r[4])}")
    for ln in objdump(path, "--exports-trie"):
        m = re.match(r"^\[re-export\] (\S+) \((.*)\)$", ln)
        if m:
            recs.append(f"export {m.group(1)} reexport ({m.group(2)})")
            continue
        m = re.match(r"^0x([0-9A-Fa-f]+)\s+(\S+)(?: \[(.*)\])?$", ln)
        if m:
            flags = []
            for fl in (m.group(3) or "").split(", "):
                if fl.startswith("resolver="):
                    flags.append(f"resolver={int(fl[9:], 16):x}")
                elif fl:
                    flags.append(fl)
            order = lambda f: ["weak_def", "per-thread", "absolute"].index(f) if not f.startswith("resolver") else 9
            flags.sort(key=order)
            recs.append(f"export {m.group(2)} {int(m.group(1), 16):x} [{','.join(flags)}]")
    return sorted(recs)


def segments(b):
    out = []
    ncmds = struct.unpack_from("<I", b, 16)[0]
    at = 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, at)
        if cmd == 0x19:
            out.append(struct.unpack_from("<QQQQ", b, at + 24))
        at += size
    return out


def pointer_at(b, segs, va):
    for vmaddr, vmsize, fileoff, filesize in segs:
        if vmaddr <= va < vmaddr + filesize:
            return struct.unpack_from("<Q", b, fileoff + va - vmaddr)[0]
    raise SystemExit(f"rebase at {va:#x} has no file bytes")


def run_dump(dump, path):
    r = subprocess.run([dump, path], capture_output=True, text=True)
    return r.returncode, json.loads(r.stdout) if r.stdout else None


def main():
    corpus, dump = sys.argv[1], sys.argv[2]
    write = "--write" in sys.argv
    ver = objdump_version()
    print(f"llvm-objdump: {ver}")
    vec = {"v": 0, "note": "", "tool": ver, "images": [], "negatives": []}
    old = json.load(open(VECTOR)) if os.path.exists(VECTOR) and not write else None
    for name in POSITIVES:
        path = os.path.join(corpus, name)
        data = open(path, "rb").read()
        code, plan = run_dump(dump, path)
        if code != 0 or plan is None or "error" in plan:
            fail(f"{name}: decode failed: {plan}")
            continue
        chained = plan["source"] == "chained"
        ours = plan_records(plan, data)
        theirs = llvm_records(path, chained, data)
        only_ours = sorted(set(ours) - set(theirs))
        only_llvm = sorted(set(theirs) - set(ours))
        if ours != theirs:
            fail(f"{name}: {len(only_ours)} records only in plan, {len(only_llvm)} only in llvm-objdump")
            for r in only_ours[:10]:
                print("   plan only:", r)
            for r in only_llvm[:10]:
                print("   llvm only:", r)
        else:
            n = lambda p: sum(1 for r in ours if r.startswith(p))
            print(f"PASS {name}: {plan['source']} {n('rebase')} rebases, {n('bind')} binds, "
                  f"{n('export')} exports match llvm-objdump")
        os.makedirs(os.path.join(corpus, "records"), exist_ok=True)
        with open(os.path.join(corpus, "records", name + ".txt"), "w") as f:
            f.write("\n".join(ours) + "\n")
        vec["images"].append({
            "name": name,
            "sha256": hashlib.sha256(data).hexdigest(),
            "source": plan["source"],
            "pointer_format": plan["pointer_format"],
            "counts": {k: sum(1 for r in ours if r.startswith(k)) for k in ("rebase", "bind", "strong", "export")},
            "records_sha256": hashlib.sha256(("\n".join(ours) + "\n").encode()).hexdigest(),
            "binds_and_exports": [r for r in ours if not r.startswith("rebase")],
        })
    manifest = json.load(open(os.path.join(corpus, "negatives.json")))
    for neg in manifest:
        path = os.path.join(corpus, neg["name"])
        code, out = run_dump(dump, path)
        got = out.get("error") if isinstance(out, dict) else None
        if code == 2 and got == neg["error"] and "fixups" not in out:
            print(f"PASS {neg['name']}: refused as {got} ({neg['mutation']})")
        else:
            fail(f"{neg['name']}: expected {neg['error']}, got exit {code} {got or 'a plan'}")
        vec["negatives"].append({**neg, "sha256": hashlib.sha256(open(path, "rb").read()).hexdigest()})
    vec["note"] = ("L02-1 vector. Images built by fixtures/build.sh (clang + ld64.lld) and tools/corpus.py; "
                   "records are the crate's plan, each matched against llvm-objdump --macho. Rebase records "
                   "are counted and digested, not listed.")
    if write:
        with open(VECTOR, "w") as f:
            json.dump(vec, f, indent=1)
            f.write("\n")
        print(f"WROTE {VECTOR}")
    elif old is not None:
        compare_vector(old, vec)
    if failures:
        print(f"FAIL {len(failures)} problem(s)")
        sys.exit(1)
    print("PASS all images match llvm-objdump; negatives refused" + ("; vector matches" if old is not None else "; no vector compared"))


def compare_vector(old, new):
    if old.get("tool") != new["tool"]:
        print(f"NOTE recorded with {old.get('tool')}, running {new['tool']}")
    want = {i["name"]: i for i in old["images"]}
    for got in new["images"]:
        w = want.get(got["name"])
        if w is None:
            fail(f"vector: {got['name']} not recorded")
        elif w["sha256"] != got["sha256"]:
            print(f"NOTE vector: {got['name']} bytes differ from the recorded image (other toolchain build); "
                  f"checked against llvm-objdump only")
        elif w != got:
            fail(f"vector: {got['name']} same bytes as recorded but the plan differs")
        else:
            print(f"PASS vector: {got['name']} identical to the recorded plan")
    wneg = {n["name"]: n for n in old["negatives"]}
    for got in new["negatives"]:
        w = wneg.get(got["name"])
        if w is None or w["error"] != got["error"]:
            fail(f"vector: negative {got['name']} error class differs from the recorded vector")


def objdump_version():
    r = subprocess.run(["llvm-objdump", "--version"], capture_output=True, text=True)
    m = re.search(r"LLVM version (\S+)", r.stdout)
    return f"LLVM {m.group(1)}" if m else "unknown"


if __name__ == "__main__":
    main()
