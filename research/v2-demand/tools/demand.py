#!/usr/bin/env python3
"""E04 demand matrix (original, stdlib only).

Joins E01's per-app inventories into one matrix: every system symbol an app
binds at load (Objective-C class/metaclass/ivar, C, Swift) and every selector
it references, with how many corpus apps need it and which v2 ticket owns it.

Input is E01's data, nothing else:
  inventory/<id>.json     committed E01 summaries (gates, detail_sha256)
  <detail>/<id>.detail.json  E01 symbol-level detail (`inventory.py --out DIR`)
  <detail>/<id>.binds.json   per-image bind names from the same pinned archive
Each detail file must hash to the summary's detail_sha256. The separate LLVM
recount checks the resulting bind sets independently.

Usage:
  demand.py --e01 DIR --detail DIR [--out DIR] [--exclude ID ...] [--check]
    --e01      E01 directory (has corpus.json and inventory/)
    --detail   directory with <id>.detail.json from E01
    --out      write matrix.tsv, ranked/, summary.json here
               (default: this ticket's directory)
    --exclude  drop an app from the corpus (negative control)
    --check    compare with the files in --out instead of writing; DRIFT on
               any difference
"""
import fnmatch
import hashlib
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OWNERS = os.path.join(HERE, "owners.json")

CLASS_PREFIXES = ("_OBJC_CLASS_$_", "_OBJC_METACLASS_$_")
IVAR_PREFIX = "_OBJC_IVAR_$_"


class Fail(Exception):
    def __init__(self, code, msg):
        super().__init__(f"{code}: {msg}")
        self.code = code


def canon(obj):
    # Same canonical form as E01 tools/inventory.py canon().
    return json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()


def kind_of(sym):
    # Same split as E01 tools/inventory.py classify().
    if sym.startswith(CLASS_PREFIXES):
        return "objc_class"
    if sym.startswith(IVAR_PREFIX):
        return "objc_ivar"
    if sym.startswith(("_$s", "_$S", "_$e")):
        return "swift"
    return "c"


def bare(sym):
    """Name used for owner rules: class name for ObjC symbols, else the
    symbol without its leading underscore."""
    for p in CLASS_PREFIXES + (IVAR_PREFIX,):
        if sym.startswith(p):
            return sym[len(p):]
    return sym[1:] if sym.startswith("_") else sym


def braces(pat):
    """Expand one level of {a,b,c} (fnmatch has none)."""
    m = re.search(r"\{([^{}]*)\}", pat)
    if not m:
        return [pat]
    out = []
    for alt in m.group(1).split(","):
        out += braces(pat[:m.start()] + alt + pat[m.end():])
    return out


class Owners:
    def __init__(self, path=OWNERS):
        doc = json.load(open(path))
        self.rules = []
        for r in doc["rules"]:
            self.rules.append((braces(r["lib"]), re.compile(r["name"]) if r.get("name") else None, r["owner"]))
        self.cache = {}

    def __call__(self, lib, sym):
        k = (lib, sym)
        if k not in self.cache:
            name = bare(sym)
            own = "unowned"
            for libs, rx, o in self.rules:
                if any(fnmatch.fnmatchcase(lib, p) for p in libs) and (rx is None or rx.search(name)):
                    own = o
                    break
            self.cache[k] = own
        return self.cache[k]


def app_binds(detail, bind_names):
    """(lib, symbol) pairs one app binds from system libraries (embedded
    dylibs are the app's own code), plus its selector set."""
    binds, sels, undefined = set(), set(), set()
    if set(bind_names) != set(detail["images"]):
        raise Fail("BIND_IMAGES", "binding metadata must cover exactly the inventoried images")
    for rel, im in sorted(detail["images"].items()):
        names = set(bind_names[rel])
        libmap = {d["name"]: d["resolved"] for d in im["dylibs"]}
        for imp in im["imports"]:
            how, target = libmap.get(imp["lib"], ("special", imp["lib"]))
            if how == "embedded":
                continue
            (binds if imp["name"] in names else undefined).add((target, imp["name"]))
        sels.update(im["selectors"])
    return binds, sels, undefined - binds


def load(e01, detail_dir, exclude=()):
    corpus = json.load(open(os.path.join(e01, "corpus.json")))
    apps = []
    for e in corpus["apps"]:
        if e["id"] in exclude:
            continue
        inv_path = os.path.join(e01, "inventory", f"{e['id']}.json")
        det_path = os.path.join(detail_dir, f"{e['id']}.detail.json")
        if not os.path.exists(inv_path):
            raise Fail("NO_INVENTORY", inv_path)
        if not os.path.exists(det_path):
            raise Fail("NO_DETAIL", det_path)
        inv = json.load(open(inv_path))
        det = json.load(open(det_path))
        got = hashlib.sha256(canon(det)).hexdigest()
        if got != inv["detail_sha256"]:
            raise Fail("DETAIL_HASH", f"{e['id']}: detail hashes to {got[:16]}, E01 pinned {inv['detail_sha256'][:16]}")
        with open(os.path.join(detail_dir, f"{e['id']}.binds.json")) as f:
            binds, sels, undefined = app_binds(det, json.load(f))
        apps.append({"id": e["id"], "kind": e["kind"], "gates": inv["eligible_gates"], "binds": binds, "undefined_only": undefined, "selectors": sels})
    missing = [x for x in exclude if x not in {e["id"] for e in corpus["apps"]}]
    if missing:
        raise Fail("UNKNOWN_APP", ",".join(missing))
    return apps


def build(apps, owners):
    """Return {relative path: text} for every output file."""
    sym_apps = {}
    for a in apps:
        for k in a["binds"]:
            sym_apps.setdefault(k, []).append(a["id"])
    sel_apps = {}
    for a in apps:
        for s in a["selectors"]:
            sel_apps.setdefault(s, []).append(a["id"])

    rows = []
    for (lib, sym), ids in sym_apps.items():
        rows.append((-len(ids), owners(lib, sym), lib, sym, kind_of(sym), ids))
    rows.sort()
    files = {}
    head = "apps\towner\tkind\tlib\tsymbol\tapp_ids\n"
    files["matrix.tsv"] = head + "".join(
        f"{-n}\t{o}\t{k}\t{lib}\t{sym}\t{','.join(ids)}\n" for n, o, lib, sym, k, ids in rows)

    files["undefined-only.tsv"] = "app\tlib\tsymbol\n" + "".join(
        f"{a['id']}\t{lib}\t{sym}\n" for a in apps for lib, sym in sorted(a["undefined_only"]))

    sel_rows = sorted((-len(ids), s) for s, ids in sel_apps.items())
    files["ranked/selectors.tsv"] = "rank\tapps\tselector\n" + "".join(
        f"{i}\t{-n}\t{s}\n" for i, (n, s) in enumerate(sel_rows, 1))

    by_owner = {}
    for n, o, lib, sym, k, ids in rows:
        by_owner.setdefault(o, []).append((n, lib, sym, k))
    for o, rs in by_owner.items():
        files[f"ranked/{o}.tsv"] = "rank\tapps\tkind\tlib\tsymbol\n" + "".join(
            f"{i}\t{-n}\t{k}\t{lib}\t{sym}\n" for i, (n, lib, sym, k) in enumerate(rs, 1))

    owners_summary = {}
    for o, rs in sorted(by_owner.items()):
        need = set()
        for n, lib, sym, k in rs:
            need.update(sym_apps[(lib, sym)])
        owners_summary[o] = {
            "symbols": len(rs),
            "apps_needing": len(need),
            "needed_by_all": sum(1 for r in rs if -r[0] == len(apps)),
            "by_kind": {k: sum(1 for r in rs if r[3] == k) for k in ("objc_class", "objc_ivar", "c", "swift")},
        }
    summary = {
        "v": 0,
        "apps": len(apps),
        "app_ids": [a["id"] for a in apps],
        "gates": {g: sorted(a["id"] for a in apps if g in a["gates"]) for g in sorted({g for a in apps for g in a["gates"]})},
        "symbols": len(rows),
        "bind_cells": sum(len(a["binds"]) for a in apps),
        "undefined_only_cells": sum(len(a["undefined_only"]) for a in apps),
        "selectors": len(sel_rows),
        "per_app": {a["id"]: {"binds": len(a["binds"]), "selectors": len(a["selectors"])} for a in apps},
        "owners": owners_summary,
        "matrix_sha256": hashlib.sha256(files["matrix.tsv"].encode()).hexdigest(),
    }
    files["summary.json"] = json.dumps(summary, indent=1, sort_keys=True) + "\n"
    return files


GENERATED = ("matrix.tsv", "undefined-only.tsv", "summary.json", "ranked")


def existing(out):
    have = {}
    for name in GENERATED:
        p = os.path.join(out, name)
        if os.path.isdir(p):
            for f in sorted(os.listdir(p)):
                have[f"{name}/{f}"] = open(os.path.join(p, f)).read()
        elif os.path.exists(p):
            have[name] = open(p).read()
    return have


def write(files, out):
    for name in GENERATED:
        p = os.path.join(out, name)
        if os.path.isdir(p):
            for f in os.listdir(p):
                if f.endswith((".tsv", ".json")):
                    os.remove(os.path.join(p, f))
    for rel, text in files.items():
        p = os.path.join(out, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)


def main(argv):
    args = argv[1:]
    opts = {"--e01": None, "--detail": None, "--out": HERE}
    exclude = []
    check = False
    i = 0
    while i < len(args):
        a = args[i]
        if a in opts:
            opts[a] = args[i + 1]
            i += 2
        elif a == "--exclude":
            exclude.append(args[i + 1])
            i += 2
        elif a == "--check":
            check = True
            i += 1
        else:
            print(__doc__, file=sys.stderr)
            return 2
    if not opts["--e01"] or not opts["--detail"]:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        apps = load(opts["--e01"], opts["--detail"], exclude)
    except Fail as f:
        print(f"FAIL {f}")
        return 1
    files = build(apps, Owners())
    if check:
        have = existing(opts["--out"])
        bad = sorted(set(files) ^ set(have)) + sorted(k for k in files if k in have and files[k] != have[k])
        for k in bad:
            print(f"DRIFT {k}")
        if bad:
            return 1
        print(f"SAME matrix {len(apps)} apps, {json.loads(files['summary.json'])['symbols']} symbols")
        return 0
    write(files, opts["--out"])
    s = json.loads(files["summary.json"])
    print(f"WROTE {len(files)} files: {s['apps']} apps, {s['symbols']} symbols, {s['selectors']} selectors")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
