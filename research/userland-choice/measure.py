#!/usr/bin/env python3
"""I04: measure Darling's in-scope dylibs from an I02 build artifact.

Original code (Apache-2.0). Reads the I02 output directory that
research/darling-userland/run.sh writes, never Darling sources as code.
For each library in scope.json it records, from the built dylib:
  - the image picked (I02 table.json row), its sha256 and exported-symbol count;
  - which demanded names it exports (E04 matrix.tsv names for that install
    name, plus every libSystem.B name for sub-libraries, plus the C01 probe
    binds), so decide.py can attribute demand without the artifact;
  - build cost: compile units linked directly into it (ninja graph) and the
    summed compile seconds from .ninja_log (informational, not verified);
  - upkeep: the commit date of the pinned Darling source it came from.

usage: measure.py darling I02_OUT OUT.json
       measure.py tirol OUT.json INSTALL_NAME=DYLIB ...   (original Tirol dylibs, built by their own check)
Needs llvm-nm (LLVM 19) and ninja on PATH.
"""
import hashlib, json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
LIBSYSTEM = "/usr/lib/libSystem.B.dylib"


def load_json(p):
    with open(p) as f:
        return json.load(f)


def demand_names():
    """Names E04 counts per install name, and the C01 probe's binds."""
    by_lib = {}
    with open(os.path.join(REPO, "research/v2-demand/matrix.tsv")) as f:
        head = f.readline().rstrip("\n").split("\t")
        for line in f:
            row = dict(zip(head, line.rstrip("\n").split("\t")))
            by_lib.setdefault(row["lib"], set()).add(row["symbol"])
    facts = load_json(os.path.join(REPO, "fixtures/native/evidence/facts.json"))
    c01 = {b["symbol"] for b in facts["binds"]}
    return by_lib, c01


def pick_image(rows, lib):
    """The final image for an install name: basename matches, not a first pass."""
    cands = [r for r in rows if r.get("install_name") == lib and "firstpass" not in r["image"]]
    base = os.path.basename(lib)
    exact = [r for r in cands if os.path.basename(r["image"]) == base]
    pool = exact or cands
    return sorted(pool, key=lambda r: r["image"])[0] if pool else None


def exports(path):
    out = subprocess.run(["llvm-nm", "-gUj", "--arch=arm64", path], check=True,
                         capture_output=True, text=True).stdout
    return sorted({l.strip() for l in out.splitlines() if l.strip()})


def ninja_inputs(build, target):
    r = subprocess.run(["ninja", "-C", build, "-t", "query", target], capture_output=True, text=True)
    if r.returncode:
        return []
    ins, on = [], False
    for line in r.stdout.splitlines():
        s = line.strip()
        if s.startswith("input:"):
            on = True
            continue
        if s.startswith("outputs:"):
            on = False
        if on and s and not s.startswith("|"):
            ins.append(s)
    return ins


def units(build, image):
    """Objects linked into the image: direct .o inputs plus .o of direct static archives."""
    objs = set()
    for i in ninja_inputs(build, image):
        if i.endswith(".o"):
            objs.add(i)
        elif i.endswith(".a"):
            objs.update(j for j in ninja_inputs(build, i) if j.endswith(".o"))
    return sorted(objs)


def ninja_seconds(build, objs):
    want, total = set(objs), 0
    log = os.path.join(build, ".ninja_log")
    if not os.path.exists(log):
        return None
    with open(log) as f:
        for line in f:
            p = line.rstrip("\n").split("\t")
            if len(p) == 5 and p[3] in want:
                total += int(p[1]) - int(p[0])
    return round(total / 1000.0, 1)


def commit_date(src_root, source):
    d = os.path.join(src_root, source)
    r = subprocess.run(["git", "-C", d, "log", "-1", "--format=%H %cs"], capture_output=True, text=True)
    return r.stdout.strip().split(" ") if r.returncode == 0 and r.stdout.strip() else [None, None]


def tirol(dest, pairs):
    by_lib, c01 = demand_names()
    want_all = set().union(*by_lib.values()) | c01
    rows = {}
    for p in pairs:
        lib, path = p.split("=", 1)
        with open(path, "rb") as f:
            sha = hashlib.sha256(f.read()).hexdigest()
        ex = exports(path)
        rows[lib] = {"dylib_sha256": sha, "exports": len(ex),
                     "exports_sha256": hashlib.sha256("".join(s + "\n" for s in ex).encode()).hexdigest(),
                     "exports_demanded": sorted(want_all & set(ex))}
    with open(dest, "w") as f:
        json.dump({"v": 0, "tool": "llvm-nm -gUj --arch=arm64", "rows": rows}, f, indent=1, sort_keys=True)
        f.write("\n")


def main():
    if len(sys.argv) >= 3 and sys.argv[1] == "tirol":
        return tirol(sys.argv[2], sys.argv[3:])
    if len(sys.argv) != 4 or sys.argv[1] != "darling":
        sys.exit(__doc__)
    out_dir, dest = sys.argv[2], sys.argv[3]
    build = os.path.join(out_dir, "build")
    src_root = os.path.join(out_dir, "src", "darling")
    scope = load_json(os.path.join(HERE, "scope.json"))
    table = load_json(os.path.join(REPO, "research/darling-userland/table.json"))
    by_lib, c01 = demand_names()
    libsys = by_lib.get(LIBSYSTEM, set())
    rows = {}
    for ent in scope["libraries"]:
        lib = ent["lib"]
        row = pick_image(table["rows"], lib)
        if row is None:
            rows[lib] = {"image": None}
            continue
        path = os.path.join(build, row["image"])
        with open(path, "rb") as f:
            sha = hashlib.sha256(f.read()).hexdigest()
        ex = exports(path)
        exs = set(ex)
        want = by_lib.get(lib, set()) | libsys | c01
        objs = units(build, row["image"])
        rev, date = commit_date(src_root, row["source"])
        rows[lib] = {
            "image": row["image"],
            "image_sha256": sha,
            "exports": len(ex),
            "exports_sha256": hashlib.sha256("".join(s + "\n" for s in ex).encode()).hexdigest(),
            "exports_demanded": sorted(want & exs),
            "host_bridge_exports": sorted(s for s in ex if "darling" in s.lower() or "dserver" in s.lower() or "linux" in s.lower()),
            "units": len(objs),
            "compile_seconds": ninja_seconds(build, objs),
            "source": row["source"],
            "source_commit": rev,
            "source_commit_date": date,
        }
    res = {"v": 0, "darling_rev": table["darling_rev"], "tool": "llvm-nm -gUj --arch=arm64", "rows": rows}
    with open(dest, "w") as f:
        json.dump(res, f, indent=1, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main()
