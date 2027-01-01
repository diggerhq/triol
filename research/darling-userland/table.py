#!/usr/bin/env python3
"""Build the I02 table from a build.sh run: one row per Mach-O dylib/framework.

Original code (Apache-2.0).
usage: table.py <inventory.json> <darling-src> <submodules.txt> <out-table.json>
Each row records where it came from (build path, sha256 is not stored: rows
are re-derived from a build, see verify.py). License is detected from the
owning source tree's licence file and marked "detected" until I01's SPDX scan.
"""
import json, os, re, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "policy", "imports"))
import imports as i01  # noqa: E402  (I01's scanner: SPDX tags and licence-text fingerprints)

RULES = i01.load_rules()


def detect(dirpath):
    """Licence of a source tree from its top-level licence files, via I01's scanner."""
    if not os.path.isdir(dirpath):
        return None
    files = sorted(f for f in os.listdir(dirpath)
                   if os.path.isfile(os.path.join(dirpath, f)) and i01.is_license_file(f, RULES))
    if not files:
        return None
    res = i01.scan_licenses(dirpath, files, RULES)
    ids = sorted({v["license"] for v in res.values() if v["license"] != "NOASSERTION"})
    if not ids:
        return "NOASSERTION", files[0]
    return " AND ".join(ids), ",".join(files)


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
            "license_class": i01.license_class(lic[0], RULES),
            "license_status": "detected (I01 scanner, licence files only; per-file scan at import)",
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
