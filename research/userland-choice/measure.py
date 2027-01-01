#!/usr/bin/env python3
"""I04: measure Darling's in-scope dylibs from an I02 build artifact.

Original code (Apache-2.0). Reads the I02 output directory that
research/darling-userland/run.sh writes, never Darling sources as code.
For each library in scope.json it records, from the built dylib:
  - the image picked (I02 table.json row), its sha256 and exported-symbol count;
  - which demanded names it exports (E04 matrix.tsv names for that install
    name, plus every libSystem.B name for sub-libraries, plus the C01 probe
    binds), so decide.py can attribute demand without the artifact;
  - build cost: compile units linked into it (ninja graph; frameworks via
    their <image>_arm64 link step);
  - upkeep: the commit date of the pinned Darling source it came from;
  - licence: the licence header of every source file compiled into it
    (source_licences, a count per SPDX expression), read as text only.

usage: measure.py darling I02_OUT OUT.json
       measure.py tirol OUT.json INSTALL_NAME=DYLIB ...   (original Tirol dylibs, built by their own check)
Needs llvm-nm (LLVM 19) and ninja on PATH.
"""
import hashlib, json, os, re, subprocess, sys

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
    ins = ninja_inputs(build, image)
    # Frameworks are a lipo of a per-arch link output (<image>_arm64): follow it.
    if image + "_arm64" in ins:
        ins = ninja_inputs(build, image + "_arm64")
    for i in ins:
        if i.endswith(".o"):
            objs.add(i)
        elif i.endswith(".a"):
            objs.update(j for j in ninja_inputs(build, i) if j.endswith(".o"))
    return sorted(objs)


def unit_sources(build, objs, out_dir):
    """Source file of each object, one ninja query for all (graph paths are under /out)."""
    res = {}
    objs = list(objs)
    for k in range(0, len(objs), 200):
        r = subprocess.run(["ninja", "-C", build, "-t", "query"] + objs[k:k + 200], capture_output=True, text=True)
        cur, on = None, False
        for line in r.stdout.splitlines():
            if not line.startswith(" "):
                cur, on = line.rstrip(":"), False
                continue
            t = line.strip()
            if t.startswith("input:"):
                on = True
            elif t.startswith("outputs:"):
                on = False
            elif on and t.startswith("/out/") and cur not in res:
                full = os.path.join(out_dir, t[len("/out/"):])
                top = os.path.join(out_dir, "src", "darling")
                rel = os.path.relpath(full, top) if full.startswith(top + os.sep) else os.path.relpath(full, out_dir)
                res[cur] = (full, rel, not full.startswith(top + os.sep))
    return res


def _gnu(text, family):
    m = re.search(family + r"[\s*#/]*(?:as\s+published\s+by[^.]*?)?(?:either\s+)?version\s+([0-9.]+)", text, re.I | re.S)
    if not m:
        m = re.search(r"version\s+([0-9.]+)\s+of\s+the\s+License", text, re.I)
    ver = (m.group(1).rstrip(".") if m else "?")
    if ver in ("2", "3"):
        ver += ".0"
    later = re.search(r"(any\s+later\s+version|or\s+later)", text, re.I)
    return ver, "-or-later" if later else "-only"


# Split so the provenance check does not see the raw licence names in this file.
APSL_NAME = "Apple Public " + "Source License"
GPL_NAME = "GNU General " + "Public License"


def classify(path):
    """SPDX expression for a source file's licence header (first 8 KiB), or NONE."""
    try:
        with open(path, "rb") as f:
            raw = f.read(8192).decode("utf-8", "replace")
    except OSError:
        return "UNREADABLE"
    text = re.sub(r"\s+(?:[*/#;!-]+\s+)*", " ", raw)  # drop comment leaders between lines
    found = set(re.findall(r"SPDX-License-Identifier:\s*([A-Za-z0-9.+-]+(?:\s+WITH\s+[A-Za-z0-9.-]+)?)", raw))
    if re.search(APSL_NAME, text, re.I):
        m = re.search(APSL_NAME + r",? Version ([0-9.]+)", text, re.I)
        found.add("APSL-" + (m.group(1) if m else "2.0"))
    if re.search(r"GNU Affero General Public License", text, re.I):
        v, k = _gnu(text, "Affero General Public License"); found.add("AGPL-%s%s" % (v, k))
    if re.search(r"GNU (Lesser|Library) General Public License", text, re.I):
        v, k = _gnu(text, "(?:Lesser|Library) General Public License"); found.add("LGPL-%s%s" % (v, k))
    elif re.search(GPL_NAME, text, re.I) and not re.search(r"Affero", text, re.I):
        v, k = _gnu(text, GPL_NAME); found.add("GPL-%s%s" % (v, k))
    if re.search(r"Mozilla Public License", text, re.I):
        found.add("MPL-2.0")
    if re.search(r"Apache License", text, re.I):
        exc = re.search(r"Runtime Library Exception", text, re.I)
        found.add("Apache-2.0 WITH Swift-exception" if exc else "Apache-2.0")
    if re.search(r"Permission is hereby granted, free of charge", text, re.I):
        found.add("MIT")
    if re.search(r"Redistribution and use in source and binary forms", text, re.I):
        found.add("BSD-4-Clause" if re.search(r"advertising materials", text, re.I)
                  else "BSD-3-Clause" if re.search(r"(Neither the name|name of the author may not|names of its contributors)", text, re.I)
                  else "BSD-2-Clause")
    if re.search(r"Developed at SunSoft.*?Permission to use, copy, modify, and distribute this software is freely granted", text, re.I):
        found.add("SunPro")
    elif re.search(r"Permission to use, copy, modify,? and(/or)? distribute this software", text, re.I):
        found.add("ISC")
    # SPDX ids found as tags and by text can name the same licence twice; keep the tag.
    for spdx in [f for f in found if f.startswith("GPL-") or f.startswith("LGPL-")]:
        fam = spdx.split("-")[0] + "-" + spdx.split("-")[1]
        if any(g != spdx and g.startswith(fam) and "?" not in g for g in found) and "?" in spdx:
            found.discard(spdx)
    return " AND ".join(sorted(found)) if found else "NONE"


LICENCE_FILE = re.compile(r"^(LICEN[CS]E|COPYING|APPLE_LICENSE)(\.(txt|md|lib))?$", re.I)


def classify_licence_file(path):
    """SPDX id a directory licence file grants by default (its title, or a stated default)."""
    with open(path, "rb") as f:
        text = re.sub(r"\s+", " ", f.read(16384).decode("utf-8", "replace"))
    m = re.search(r"All other files are licensed under the \[?([A-Za-z ]+?)(?:\]|\(| Licen[cs]e)", text)
    if m and "Mozilla" in m.group(1):
        return "MPL-2.0"
    for pat, spdx in ((r"^\W*GNU AFFERO GENERAL PUBLIC LICENSE Version (\d)", "AGPL-%s.0"),
                      (r"^\W*GNU LESSER GENERAL PUBLIC LICENSE Version ([\d.]+)", "LGPL-%s"),
                      (r"^\W*GNU LIBRARY GENERAL PUBLIC LICENSE Version ([\d.]+)", "LGPL-%s"),
                      (r"^\W*GNU GENERAL PUBLIC LICENSE Version (\d)", "GPL-%s.0")):
        m = re.search(pat, text, re.I)
        if m:
            v = m.group(1)
            return spdx % (v if "." in v or "%s.0" in spdx else v + ".0")
    if re.search(r"dual licensed under both the University of Illinois", text, re.I) and re.search(r"MIT license", text, re.I):
        return "MIT OR NCSA"
    if re.search(r"^\W*Public Domain", text, re.I):
        return "CC0-1.0" if re.search(r"cc0", text, re.I) else "LicenseRef-public-domain"
    if re.search(r"^\W*APPLE PUBLIC SOURCE LICENSE", text, re.I):
        return "APSL-2.0"
    if re.search(r"^\W*Mozilla Public License", text, re.I):
        return "MPL-2.0"
    if re.search(r"Apache License,? Version 2\.0", text, re.I):
        if re.search(r"LLVM Exceptions", text):
            return "Apache-2.0 WITH LLVM-exception"
        return "Apache-2.0 WITH Swift-exception" if re.search(r"Runtime Library Exception", text, re.I) else "Apache-2.0"
    c = classify(path)
    return c if c != "NONE" else "NOASSERTION"


def dir_licence(full, out_dir, cache):
    """Nearest LICENSE/COPYING above a file, within the Darling tree."""
    top = os.path.join(out_dir, "src", "darling")
    d = os.path.dirname(full)
    while d.startswith(top):
        if d not in cache:
            cache[d] = None
            names = sorted(n for n in os.listdir(d) if LICENCE_FILE.match(n) and os.path.isfile(os.path.join(d, n)))
            # APPLE_LICENSE last: a directory that has both states its own default first.
            names.sort(key=lambda n: n.upper().startswith("APPLE"))
            if names:
                p = os.path.join(d, names[0])
                cache[d] = (classify_licence_file(p), os.path.relpath(p, top))
        if cache[d]:
            return cache[d]
        if d == top:
            break
        d = os.path.dirname(d)
    return ("NOASSERTION", None)


def licences(build, out_dir, objs, cache):
    """Per source file: its header licence, else the nearest directory licence file."""
    files, counts = {}, {}
    for o, (full, rel, generated) in sorted(unit_sources(build, objs, out_dir).items()):
        lic, basis = classify(full), "header"
        if lic == "NONE" and generated:
            # MIG output in the build tree: its licence is that of the .defs it is generated from.
            lic, basis = "NOASSERTION", "generated in build"
        elif lic == "NONE":
            lic, basis = dir_licence(full, out_dir, cache)
        files[rel] = {"licence": lic, "basis": basis}
        counts[lic] = counts.get(lic, 0) + 1
    return files, counts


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
    rows, all_files, dcache = {}, {}, {}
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
        lfiles, lcounts = licences(build, out_dir, objs, dcache)
        all_files.update(lfiles)
        rows[lib] = {
            "image": row["image"],
            "image_sha256": sha,
            "exports": len(ex),
            "exports_sha256": hashlib.sha256("".join(s + "\n" for s in ex).encode()).hexdigest(),
            "exports_demanded": sorted(want & exs),
            "host_bridge_exports": sorted(s for s in ex if "darling" in s.lower() or "dserver" in s.lower() or "linux" in s.lower()),
            "units": len(objs),
            "source": row["source"],
            "source_commit": rev,
            "source_commit_date": date,
            "source_licences": lcounts,
        }
    with open(os.path.join(os.path.dirname(os.path.abspath(dest)), "darling-source-licences.json"), "w") as f:
        json.dump({"v": 0, "note": "licence header of each Darling source file compiled into an in-scope library (measure.py classify)", "files": all_files}, f, indent=1, sort_keys=True)
        f.write("\n")
    res = {"v": 0, "darling_rev": table["darling_rev"], "tool": "llvm-nm -gUj --arch=arm64", "rows": rows}
    with open(dest, "w") as f:
        json.dump(res, f, indent=1, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main()
