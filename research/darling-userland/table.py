#!/usr/bin/env python3
"""Build the I02 table from a build.sh run: one row per Mach-O dylib/framework.

Original code (Apache-2.0).
usage: table.py <inventory.json> <darling-src> <submodules.txt> <out-table.json>
Each row records where it came from (build path, sha256 is not stored: rows
are re-derived from a build, see verify.py). License is detected from the
owning source tree's licence file and marked "detected" until I01's SPDX scan.
"""
import json, os, re, sys

LICENSE_FILES = ("LICENSE", "LICENSE.txt", "LICENSE.md", "COPYING", "COPYING.LIB", "APPLE_LICENSE", "License.txt", "LICENSE.TXT")
PATTERNS = [  # order matters: most specific first
    ("APSL-2.0", r"Apple Public Source License"),
    ("LGPL-2.1-or-later", r"GNU (LESSER|LIBRARY) GENERAL PUBLIC LICENSE|GNU LESSER GENERAL PUBLIC LICENSE"),
    ("GPL-3.0-or-later", r"GNU GENERAL PUBLIC LICENSE\s+Version 3"),
    ("GPL-2.0-or-later", r"GNU GENERAL PUBLIC LICENSE\s+Version 2"),
    ("Apache-2.0", r"Apache License,?\s+Version 2\.0"),
    ("MPL-2.0", r"Mozilla Public License"),
    ("MIT", r"Permission is hereby granted, free of charge"),
    ("BSD", r"Redistribution and use in source and binary forms"),
    ("Zlib", r"This software is provided 'as-is'"),
]


def detect(dirpath):
    for fn in LICENSE_FILES:
        p = os.path.join(dirpath, fn)
        if os.path.isfile(p):
            text = open(p, errors="replace").read(200000)
            for spdx, pat in PATTERNS:
                if re.search(pat, text, re.I):
                    return spdx, os.path.relpath(p, os.path.dirname(dirpath))
            return "unknown", fn
    return None


def owner(build_rel, subs):
    # build tree mirrors the source tree: build/src/external/<name>/... -> submodule
    parts = build_rel.split("/")
    if len(parts) > 2 and parts[0] == "src" and parts[1] == "external":
        return "src/external/" + parts[2]
    if len(parts) > 1 and parts[0] == "src":
        return "src/" + parts[1]
    return parts[0]


def main(inv, src, subs_txt, out):
    inv = json.load(open(inv))
    subs = {}
    for line in open(subs_txt):
        f = line.split()
        if len(f) >= 2:
            subs[f[1]] = f[0].lstrip("+-U")
    rows = []
    for img in inv["images"]:
        s = [x for x in img["slices"] if x["arch"] == "arm64"]
        if not s or s[0]["type"] not in ("dylib", "dylinker", "bundle"):
            continue
        s = s[0]
        own = owner(img["path"], subs)
        lic = detect(os.path.join(src, own)) or detect(src) or ("unknown", None)
        rows.append({
            "image": img["path"],
            "install_name": s["id"],
            "type": s["type"],
            "arm64": "builds",
            "source": own,
            "source_rev": subs.get(own, "superproject"),
            "license": lic[0],
            "license_status": "detected",
            "license_file": lic[1],
            "deps": s["deps"],
            "reexports": s["reexports"],
            "loads_on_tirol": "blocked: needs L04 libsystem_kernel and C05 startup",
            "g3_cli": "blocked: needs L04 and C05",
        })
    json.dump({"rows": rows}, open(out, "w"), indent=1)
    print(f"{len(rows)} arm64 dylib rows")


if __name__ == "__main__":
    main(*sys.argv[1:5])
